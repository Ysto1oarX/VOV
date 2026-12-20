//! Flydigi V2 controller battery protocol: Vader 5 Pro / 黑武士 5 Pro (37D7:2401).
//!
//! Read-only GET_INFO only; this module never sends ACQUIRE / SET_STATUS / mode
//! or lighting commands. The vendor collection is FFA0:0001 with one unnumbered
//! 32-byte Input and Output report. Windows counts the Report-ID 0 slot, so both
//! descriptor lengths are 33 bytes.
//!
//! Request (report-id 0, padded to 33 bytes):
//!   `00 5A A5 01 02 03 00..`  (X-Battery v1.5.28 hardware-tested form)
//!   `00 5A A5 01 02 00 00..`  (SDL_hidapi_flydigi.c form, fallback)
//! Reply (Windows ReadFile includes the leading zero report-id slot):
//!   `00 5A A5 01 01 00 82 01 .. .. .. .. .. .. .. .. .. .. .. .. .. .. .. ..`
//!   `.. .. .. .. .. .. .. .. .. <sum>`
//!   byte 5 must be 0x82 (device id 130 = Vader 5 Pro); byte 12 is
//!   `status << 4 | level`: status 0 = on battery, 1 = charging, 2 = full;
//!   level 0..=10 is a 10 % step (0A = full was observed on hardware). Byte 32
//!   is the low byte of the sum of bytes 3..=31. Level 0 means no reading,
//!   never 0 %.
//!
//! Scale evidence: the current official GPA6 web app exposes `batteryLevel` as
//! 0..=10 and renders it as level * 10 %; hardware captures report 0x0A at full.
//! SDL's older Flydigi driver multiplied the same nibble by 20 for all non-APEX6
//! pads; we follow the vendor's current 10 %-step meaning instead.

use super::{Error, Reading};

pub const ID: &str = "flydigi-v2";
pub const VID: u16 = 0x37D7;
pub const PID_VADER5PRO: u16 = 0x2401;
pub const PAGE: u16 = 0xFFA0;
pub const USAGE: u16 = 0x0001;
/// Windows descriptor length = 32-byte unnumbered payload + Report-ID 0 slot.
pub const REPORT_LEN: u16 = 33;
pub const PAYLOAD_LEN: usize = 32;
pub const DEVICE_ID_VADER5PRO: u8 = 0x82; // decimal 130
pub const NAME_ZH: &str = "飞智 黑武士 5 Pro";
pub const NAME_EN: &str = "Flydigi Vader 5 Pro";
/// Number of documented GET_INFO request encodings tried in order.
pub const QUERY_VARIANTS: usize = 2;

/// Strict admission gate for the Vader 5 Pro vendor collection.
///
/// 37D7:2401 is shared by more than one Flydigi generation, and the 10 % step
/// scale is only proven for the product named `Flydigi Vader 5 Pro`. Requiring
/// the product string, the exact report lengths, Feature length 0 and only the
/// unnumbered report id keeps the query off sibling collections and other
/// models of the same receiver family.
pub fn is_candidate(
    vid: u16,
    pid: u16,
    usage_page: u16,
    usage: u16,
    input_len: u16,
    output_len: u16,
    feature_len: u16,
    input_report_ids: &[u8],
    output_report_ids: &[u8],
    product: &str,
) -> bool {
    let lower = product.to_ascii_lowercase();
    let named_model = lower.contains("vader 5")
        || lower.contains("vader5")
        || product.contains("黑武士5")
        || product.contains("黑武士 5");
    vid == VID
        && pid == PID_VADER5PRO
        && usage_page == PAGE
        && usage == USAGE
        && input_len == REPORT_LEN
        && output_len == REPORT_LEN
        && feature_len == 0
        && input_report_ids.iter().all(|id| *id == 0)
        && output_report_ids.iter().all(|id| *id == 0)
        && named_model
}

/// Build GET_INFO for this unnumbered collection.
/// Variant 0 is the hardware-tested `.. 01 02 03` form; variant 1 is the SDL
/// fallback `.. 01 02 00`. Both are padded to the 33-byte Windows output report.
pub fn build_query(variant: usize) -> [u8; REPORT_LEN as usize] {
    let mut frame = [0u8; REPORT_LEN as usize];
    frame[1] = 0x5A;
    frame[2] = 0xA5;
    frame[3] = 0x01; // GET_INFO
    frame[4] = 0x02;
    frame[5] = if variant == 0 { 0x03 } else { 0x00 };
    frame
}

/// Parse a Vader 5 Pro GET_INFO reply.
/// Accepts the 33-byte Windows buffer (leading Report-ID 0 slot, as ReadFile
/// returns it) or the bare 32-byte payload beginning at 0x5A.
pub fn parse(reply: &[u8]) -> Result<Reading, Error> {
    let body: &[u8] = if reply.len() == REPORT_LEN as usize && reply[0] == 0 {
        &reply[1..]
    } else if reply.len() == PAYLOAD_LEN && reply[0] == 0x5A {
        reply
    } else {
        return Err(Error::short(reply.len(), REPORT_LEN as usize));
    };
    if body[0] != 0x5A || body[1] != 0xA5 || body[2] != 0x01 {
        return Err(Error::unexpected("not a Flydigi V2 GET_INFO reply"));
    }
    // Packet count/index and device id from the observed single-packet reply.
    if body[3] != 0x01 || body[4] != 0x00 || body[5] != DEVICE_ID_VADER5PRO {
        return Err(Error::unexpected(
            "not a Flydigi Vader 5 Pro GET_INFO reply (model id must be 130)",
        ));
    }
    if body[6] > 2 {
        return Err(Error::unexpected("Flydigi V2 reply has an unknown connection mode"));
    }
    let sum = body[2..31]
        .iter()
        .fold(0u8, |acc, byte| acc.wrapping_add(*byte));
    if sum != body[31] {
        return Err(Error::unexpected("Flydigi V2 reply checksum mismatch"));
    }
    let raw = body[11];
    let status = raw >> 4;
    let tier = raw & 0x0F;
    if status > 2 || tier > 10 {
        return Err(Error::no_reading(format!(
            "Flydigi V2 battery byte 0x{raw:02X} is outside status 0..=2 / level 0..=10"
        )));
    }
    if status == 2 {
        return Ok(Reading::new(
            100,
            Some(true),
            "Flydigi V2 GET_INFO: status 2 (full) -> 100%".to_string(),
        ));
    }
    if tier == 0 {
        return Err(Error::no_reading(
            "Flydigi V2 GET_INFO level 0 means no telemetry (never 0%)",
        ));
    }
    let percent = tier * 10;
    let charging = Some(status == 1);
    Ok(Reading::new(
        percent,
        charging,
        format!(
            "Flydigi V2 GET_INFO: raw 0x{raw:02X} (status {status}, level {tier}/10) -> about {percent}% (10% steps)"
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(raw: u8) -> Vec<u8> {
        let mut buf = vec![0u8; REPORT_LEN as usize];
        buf[1..8].copy_from_slice(&[0x5A, 0xA5, 0x01, 0x01, 0x00, 0x82, 0x01]);
        buf[12] = raw;
        buf[32] = buf[3..32]
            .iter()
            .fold(0u8, |acc, byte| acc.wrapping_add(*byte));
        buf
    }

    #[test]
    fn query_is_report_id_zero_get_info_and_two_documented_forms() {
        let first = build_query(0);
        assert_eq!(&first[..6], &[0x00, 0x5A, 0xA5, 0x01, 0x02, 0x03]);
        assert!(first[6..].iter().all(|byte| *byte == 0));
        let fallback = build_query(1);
        assert_eq!(&fallback[..6], &[0x00, 0x5A, 0xA5, 0x01, 0x02, 0x00]);
        assert_eq!(first.len(), 33);
        assert_eq!(QUERY_VARIANTS, 2);
    }

    #[test]
    fn decodes_ten_percent_steps_and_charge_state() {
        let reading = parse(&frame(0x04)).unwrap();
        assert_eq!(reading.battery, 40);
        assert_eq!(reading.charging, Some(false));
        let full = parse(&frame(0x0A)).unwrap();
        assert_eq!(full.battery, 100);
        assert_eq!(full.charging, Some(false));
        let charging = parse(&frame(0x13)).unwrap();
        assert_eq!(charging.battery, 30);
        assert_eq!(charging.charging, Some(true));
        let full_sentinel = parse(&frame(0x20)).unwrap();
        assert_eq!(full_sentinel.battery, 100);
        assert_eq!(full_sentinel.charging, Some(true));
    }

    #[test]
    fn accepts_bare_32_byte_payload_with_the_same_checksum() {
        let windows = frame(0x06);
        let bare = windows[1..].to_vec();
        assert_eq!(bare.len(), 32);
        let reading = parse(&bare).unwrap();
        assert_eq!(reading.battery, 60);
    }

    #[test]
    fn rejects_zero_level_bad_checksum_wrong_model_and_unknown_fields() {
        assert!(parse(&frame(0x00)).is_err(), "level 0 must never become 0%");
        assert!(parse(&frame(0x0B)).is_err(), "above level 10");
        assert!(parse(&frame(0x30)).is_err(), "unknown status");
        let mut corrupt = frame(0x05);
        corrupt[12] = 0x04;
        assert!(parse(&corrupt).is_err(), "stale checksum must be refused");
        let mut apex6 = frame(0x05);
        apex6[6] = 0x95;
        apex6[32] = apex6[3..32]
            .iter()
            .fold(0u8, |acc, byte| acc.wrapping_add(*byte));
        assert!(parse(&apex6).is_err(), "APEX 6 device id must not decode here");
        for cut in [0usize, 10, 31, 32, 34] {
            let mut other = frame(0x05);
            other.resize(cut, 0);
            assert!(parse(&other).is_err(), "length {cut} must be refused");
        }
        let echo = build_query(0);
        assert!(parse(&echo).is_err());
        assert!(parse(&[0u8; 33]).is_err());
    }

    #[test]
    fn admission_requires_the_vader5_pro_name_and_exact_report_shape() {
        let ok = (0x37D7, 0x2401, 0xFFA0, 1, 33, 33, 0, vec![0u8], vec![0u8], "Flydigi Vader 5 Pro");
        assert!(is_candidate(
            ok.0, ok.1, ok.2, ok.3, ok.4, ok.5, ok.6, &ok.7, &ok.8, ok.9
        ));
        assert!(is_candidate(
            0x37D7, 0x2401, 0xFFA0, 1, 33, 33, 0, &[0], &[0], "飞智 黑武士5 Pro"
        ));
        assert!(is_candidate(
            0x37D7, 0x2401, 0xFFA0, 1, 33, 33, 0, &[], &[], "Flydigi Vader 5 Pro"
        ), "OS caps unavailable: empty id list is not a numbered report");
        let bad = [
            (0x37D7, 0x2502, 0xFFA0, 1, 33, 33, 0, vec![0u8], vec![0u8], "Flydigi Vader 5 Pro"),
            (0x37D7, 0x2401, 0xFFA1, 1, 33, 33, 0, vec![0u8], vec![0u8], "Flydigi Vader 5 Pro"),
            (0x37D7, 0x2401, 0xFFA0, 2, 33, 33, 0, vec![0u8], vec![0u8], "Flydigi Vader 5 Pro"),
            (0x37D7, 0x2401, 0xFFA0, 1, 32, 33, 0, vec![0u8], vec![0u8], "Flydigi Vader 5 Pro"),
            (0x37D7, 0x2401, 0xFFA0, 1, 33, 32, 0, vec![0u8], vec![0u8], "Flydigi Vader 5 Pro"),
            (0x37D7, 0x2401, 0xFFA0, 1, 33, 33, 33, vec![0u8], vec![0u8], "Flydigi Vader 5 Pro"),
            (0x37D7, 0x2401, 0xFFA0, 1, 33, 33, 0, vec![3u8], vec![0u8], "Flydigi Vader 5 Pro"),
            (0x37D7, 0x2401, 0xFFA0, 1, 33, 33, 0, vec![0u8], vec![0u8], "Flydigi Vader 4 Pro"),
            (0x37D7, 0x2401, 0xFFA0, 1, 33, 33, 0, vec![0u8], vec![0u8], ""),
        ];
        for (vid, pid, page, usage, input, output, feature, in_ids, out_ids, product) in bad {
            assert!(!is_candidate(vid, pid, page, usage, input, output, feature, &in_ids, &out_ids, product), "{product}");
        }
    }
}
