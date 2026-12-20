//! Live read-only execution of the Flydigi V2 GET_INFO battery query.
//!
//! Only the Vader 5 Pro vendor collection (37D7:2401, FFA0:0001, 33/33/0,
//! unnumbered reports) is opened. The only reports written are the two
//! documented GET_INFO forms; no ACQUIRE, SET_STATUS, rumble, lighting or mode
//! commands are ever sent. A device whose controller is off/asleep stays silent,
//! which is an error (keep the last reading) and never a 0 % value.

use std::time::{Duration, Instant};

use vov_core::protocols::{flydigi_v2, Reading};

use crate::hid;

/// How long each documented GET_INFO form waits for a valid reply.
const VARIANT_WINDOW_MS: u64 = 450;
/// Upper bound on read attempts inside one variant window.
const MAX_READS: usize = 8;

pub fn query(info: &hid::DeviceInfo) -> Result<Reading, String> {
    if !flydigi_v2::is_candidate(
        info.vid,
        info.pid,
        info.usage_page,
        info.usage,
        info.input_len,
        info.output_len,
        info.feature_len,
        &info.input_report_ids,
        &info.output_report_ids,
        &info.product,
    ) {
        return Err(
            "E_FLYDIGI_V2: collection is not a Vader 5 Pro FFA0:0001 33/33/0 unnumbered report channel"
                .to_string(),
        );
    }
    let device = hid::open(&info.path)?;
    let mut last = "no reply".to_string();
    for variant in 0..flydigi_v2::QUERY_VARIANTS {
        if variant > 0 {
            std::thread::sleep(Duration::from_millis(20));
        }
        let request = flydigi_v2::build_query(variant);
        let sent = device
            .write_report(&request)
            .or_else(|_| device.set_output_report(&request));
        if let Err(error) = sent {
            last = error;
            continue;
        }
        let deadline = Instant::now() + Duration::from_millis(VARIANT_WINDOW_MS);
        for _ in 0..MAX_READS {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let step = left.as_millis().clamp(12, 120) as u32;
            match device.read_report(flydigi_v2::REPORT_LEN as usize, step) {
                Ok(answer) => match flydigi_v2::parse(&answer) {
                    Ok(reading) => return Ok(reading),
                    Err(error @ vov_core::protocols::Error::NoReading(_)) => {
                        // A complete GET_INFO frame with level 0 means the
                        // controller has no telemetry right now; keep the
                        // error so the last known reading is retained.
                        return Err(format!("E_FLYDIGI_V2: {}", error.text()));
                    }
                    Err(error) => last = format!("E_FLYDIGI_V2: {}", error.text()),
                },
                Err(error) => {
                    last = error;
                    break;
                }
            }
        }
    }
    Err(format!(
        "E_FLYDIGI_V2: no valid GET_INFO reply from the Vader 5 Pro (controller off or asleep?): {last}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::DeviceInfo;

    fn info(product: &str, page: u16, input: u16, output: u16, feature: u16) -> DeviceInfo {
        DeviceInfo {
            path: "hid#vid_37d7&pid_2401&mi_02#receiver-a".to_string(),
            key: "group-a".to_string(),
            vid: flydigi_v2::VID,
            pid: flydigi_v2::PID_VADER5PRO,
            product: product.to_string(),
            usage_page: page,
            usage: flydigi_v2::USAGE,
            input_len: input,
            output_len: output,
            feature_len: feature,
            input_report_ids: vec![0],
            output_report_ids: vec![0],
        }
    }

    #[test]
    fn guard_refuses_wrong_collection_before_opening() {
        let bad = [
            info("Flydigi Vader 4 Pro", 0xFFA0, 33, 33, 0),
            info("Flydigi Vader 5 Pro", 0xFFEE, 33, 33, 0),
            info("Flydigi Vader 5 Pro", 0xFFA0, 32, 33, 0),
            info("Flydigi Vader 5 Pro", 0xFFA0, 33, 32, 0),
            info("Flydigi Vader 5 Pro", 0xFFA0, 33, 33, 33),
            info("", 0xFFA0, 33, 33, 0),
        ];
        for case in &bad {
            let error = query(case).unwrap_err();
            assert!(
                error.starts_with("E_FLYDIGI_V2:"),
                "unexpected error for {case:?}: {error}"
            );
            assert!(
                !error.contains("E_HID"),
                "guard must reject before opening the path: {error}"
            );
        }
    }
}
