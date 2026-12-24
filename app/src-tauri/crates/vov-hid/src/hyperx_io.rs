//! Live execution of the single-query HyperX subset (GEN1 / GEN2 / HASTE2 / ALPHA2).

use std::time::{Duration, Instant};

use vov_core::protocols::hyperx::{self as hx};
use vov_core::protocols::Reading;

use crate::hid;

/// Send one fixed query and wait for the first reply that `parse` accepts.
/// The interrupt write path is tried first, then the feature path; once one
/// path has answered, the same path is preferred for the follow-up query.
fn exchange<T, F>(
    device: &hid::Device,
    frame: &[u8],
    read_len: usize,
    parse: F,
    preferred: u8,
) -> Result<(T, u8), String>
where
    F: Fn(&[u8]) -> Result<T, vov_core::protocols::Error>,
{
    let mut last_error = "E_HYPERX: no reply".to_string();
    for method in [preferred, 1 - preferred.min(1)] {
        let sent = if method == 0 {
            device.set_output_report(frame)
        } else {
            device.write_report(frame)
        };
        if let Err(error) = sent {
            last_error = error;
            continue;
        }
        let deadline = Instant::now() + Duration::from_millis(650);
        while Instant::now() < deadline {
            let step = deadline.saturating_duration_since(Instant::now()).as_millis().clamp(20, 140) as u32;
            match device.read_report(read_len, step) {
                Ok(reply) => match parse(&reply) {
                    Ok(value) => return Ok((value, method)),
                    Err(error) => last_error = format!("E_HYPERX: {}", error.text()),
                },
                Err(error) => {
                    last_error = error;
                }
            }
        }
    }
    Err(last_error)
}

pub fn query(row: &hx::Row, info: &hid::DeviceInfo) -> Result<Reading, String> {
    if info.output_len < 52 {
        return Err("E_HYPERX: collection has no 52+ byte output report".to_string());
    }
    let device = hid::open(&info.path)?;
    let frame = hx::request(row.variant, info.output_len as usize);
    let read_len = (info.input_len as usize).max(64);
    let (mut reading, method) = exchange(
        &device,
        &frame,
        read_len,
        |reply| hx::parse(row.variant, reply),
        1,
    )?;
    if row.variant == hx::Variant::Gen2 {
        let charging = hx::charging_request(info.output_len as usize);
        match exchange(
            &device,
            &charging,
            read_len,
            hx::parse_charging,
            method,
        ) {
            Ok((value, _)) => {
                reading.charging = Some(value);
                reading.note.push_str(if value {
                    "; charging state reported on power"
                } else {
                    "; charging state reported off power"
                });
            }
            Err(error) => {
                reading.note.push_str(&format!("; charging query did not answer: {error}"));
            }
        }
    }
    Ok(reading)
}

/// True when this collection can be queried by the HyperX simple subset.
pub fn supports(info: &hid::DeviceInfo) -> bool {
    info.output_len >= 52
        && hx::ROWS.iter().any(|row| hx::row_matches(row, info.vid, info.pid, info.usage_page, info.usage))
}
