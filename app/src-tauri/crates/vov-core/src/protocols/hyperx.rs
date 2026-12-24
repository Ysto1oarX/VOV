//! HyperX (HP) gaming headsets and mice — single-query family subset.
//!
//! Fact source: docs/research/protocol-expand-2026-12-15.json, FAM_HYPERX
//! (公开协议资料) and the 公开协议资料 / 公开协议资料 documentation. Four read-only
//! variants with fixed output reports (GEN2 adds one charging query):
//!
//! * GEN1 (Cloud II 03F0:0696 / 03F0:018B, page 0xFF90 usage 0x0303):
//!   output 06 FF BB 02 ... ; reply 06 FF BB 02 <..> <..> <..> <level> at byte 7.
//! * GEN2 (Cloud III Wireless / Cloud II Core Wireless, 0xFF13:0001):
//!   battery output 66 89 ... -> reply 66 89/0D .. .. <level at byte 4>
//!   (not both bytes 2..3 zero, level <= 100); charging output 66 8A ...
//!   -> reply 66 8A/0C <state at byte 2> (0 off cable, 1 charging, 2 full).
//! * HASTE2 (Pulsefire Haste 2, 0xFF00:any): output 50 02 ...;
//!   reply 51 02 <level> <state> ... with state 1/2 = charging/full, else discharging.
//! * ALPHA2 (Cloud Alpha 2, 0xFF13:0xFF00): output 50 02 ...;
//!   reply 51 02 <level> ... byte 6 bit 7 = charging.
//!
//! No checksums; only status queries are ever sent (read-only).

use super::{Error, Reading};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Gen1,
    Gen2,
    Haste2,
    Alpha2,
}

pub const CMD_BATTERY: u8 = 0x89;
pub const CMD_CHARGING: u8 = 0x8A;
pub const RESP_BATTERY: u8 = 0x0D;
pub const RESP_CHARGING: u8 = 0x0C;

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub vid: u16,
    pub pid: u16,
    pub page: u16,
    pub usage: u16,
    pub kind: &'static str,
    pub name: &'static str,
    pub variant: Variant,
}

pub const ROWS: &[Row] = &[
    Row { vid: 0x03F0, pid: 0x0696, page: 0xFF90, usage: 0x0303, kind: "headset", name: "HyperX Cloud II", variant: Variant::Gen1 },
    Row { vid: 0x03F0, pid: 0x018B, page: 0xFF90, usage: 0x0303, kind: "headset", name: "HyperX Cloud II", variant: Variant::Gen1 },
    Row { vid: 0x03F0, pid: 0x05B7, page: 0xFF13, usage: 0x0001, kind: "headset", name: "HyperX Cloud III Wireless", variant: Variant::Gen2 },
    Row { vid: 0x03F0, pid: 0x0C9D, page: 0xFF13, usage: 0x0001, kind: "headset", name: "HyperX Cloud III Wireless", variant: Variant::Gen2 },
    Row { vid: 0x03F0, pid: 0x0FCC, page: 0xFF13, usage: 0x0001, kind: "headset", name: "HyperX Cloud III Wireless", variant: Variant::Gen2 },
    Row { vid: 0x03F0, pid: 0x0995, page: 0xFF13, usage: 0x0001, kind: "headset", name: "HyperX Cloud II Core Wireless", variant: Variant::Gen2 },
    Row { vid: 0x03F0, pid: 0x0795, page: 0xFF13, usage: 0x0001, kind: "headset", name: "HyperX Cloud II Core Wireless", variant: Variant::Gen2 },
    Row { vid: 0x03F0, pid: 0x069F, page: 0xFF13, usage: 0x0001, kind: "headset", name: "HyperX Cloud II Core Wireless", variant: Variant::Gen2 },
    Row { vid: 0x03F0, pid: 0x0D97, page: 0xFF00, usage: 0x0000, kind: "mouse", name: "HyperX Pulsefire Haste 2", variant: Variant::Haste2 },
    Row { vid: 0x03F0, pid: 0x0F98, page: 0xFF00, usage: 0x0000, kind: "mouse", name: "HyperX Pulsefire Haste 2", variant: Variant::Haste2 },
    Row { vid: 0x03F0, pid: 0x08BE, page: 0xFF13, usage: 0xFF00, kind: "headset", name: "HyperX Cloud Alpha 2", variant: Variant::Alpha2 },
];

/// Exact VID:PID + collection match. A zero usage in the table is a wildcard
/// (公开协议资料 uses 0x0000 for the Haste 2 vendor collection).
pub fn row_matches(row: &Row, vid: u16, pid: u16, page: u16, usage: u16) -> bool {
    row.vid == vid && row.pid == pid && row.page == page && (row.usage == 0 || row.usage == usage)
}

/// Build the fixed output report padded to the collection's own report length
/// (the table rule: output_len if <=128, else 64).
pub fn request(variant: Variant, output_len: usize) -> Vec<u8> {
    request_with_cmd(variant, output_len, CMD_BATTERY)
}

/// Charging query for the GEN2 wireless family. Other variants have no
/// second command in this reader.
pub fn charging_request(output_len: usize) -> Vec<u8> {
    request_with_cmd(Variant::Gen2, output_len, CMD_CHARGING)
}

fn request_with_cmd(variant: Variant, output_len: usize, cmd: u8) -> Vec<u8> {
    let len = if output_len <= 128 { output_len } else { 64 }.max(52);
    let mut frame = vec![0u8; len];
    match variant {
        Variant::Gen1 => {
            frame[0] = 0x06;
            frame[1] = 0xFF;
            frame[2] = 0xBB;
            frame[3] = 0x02;
        }
        Variant::Gen2 => {
            frame[0] = 0x66;
            frame[1] = cmd;
        }
        Variant::Haste2 | Variant::Alpha2 => {
            frame[0] = 0x50;
            frame[1] = 0x02;
        }
    }
    frame
}

pub fn parse(variant: Variant, buf: &[u8]) -> Result<Reading, Error> {
    match variant {
        Variant::Gen1 => {
            if buf.len() < 8 {
                return Err(Error::short(buf.len(), 8));
            }
            if buf[0] != 0x06 || buf[1] != 0xFF || buf[2] != 0xBB {
                return Err(Error::unexpected(format!("not a HyperX GEN1 frame ({:02X} {:02X} {:02X})", buf[0], buf[1], buf[2])));
            }
            if buf[3] != 0x02 {
                return Err(Error::no_reading(format!("HyperX GEN1 reply type 0x{:02X} is not the level frame", buf[3])));
            }
            if buf[7] > 100 {
                return Err(Error::OutOfRange(buf[7] as i64));
            }
            let mv = ((buf[5] as u16) << 8) | (buf[6] as u16);
            Ok(Reading::new(buf[7], None, format!("HyperX GEN1 battery frame: level {}% at byte 7, {} mV BE (charge unknown)", buf[7], mv)))
        }
        Variant::Gen2 => {
            if buf.len() < 5 {
                return Err(Error::short(buf.len(), 5));
            }
            if buf[0] != 0x66 || (buf[1] != CMD_BATTERY && buf[1] != RESP_BATTERY) {
                return Err(Error::unexpected(format!("not a HyperX GEN2 frame ({:02X} {:02X})", buf[0], buf[1])));
            }
            if buf[2] == 0 && buf[3] == 0 {
                return Err(Error::no_reading("HyperX GEN2 reply has no battery data (0 / 0)".to_string()));
            }
            if buf[4] > 100 {
                return Err(Error::OutOfRange(buf[4] as i64));
            }
            Ok(Reading::new(buf[4], None, format!("HyperX GEN2 battery frame: level {}% at byte 4 (charge unknown)", buf[4])))
        }
        Variant::Haste2 => {
            if buf.len() < 4 {
                return Err(Error::short(buf.len(), 4));
            }
            if buf[0] != 0x51 || buf[1] != 0x02 {
                return Err(Error::unexpected(format!("not a HyperX HASTE2 frame ({:02X} {:02X})", buf[0], buf[1])));
            }
            if buf[2] > 100 {
                return Err(Error::OutOfRange(buf[2] as i64));
            }
            let charging = match buf[3] {
                1 | 2 => Some(true),
                _ => Some(false),
            };
            Ok(Reading::new(buf[2], charging, format!("HyperX HASTE2 frame: level {}% at byte 2, state 0x{:02X} at byte 3", buf[2], buf[3])))
        }
        Variant::Alpha2 => {
            if buf.len() < 7 {
                return Err(Error::short(buf.len(), 7));
            }
            if buf[0] != 0x51 || buf[1] != 0x02 {
                return Err(Error::unexpected(format!("not a HyperX ALPHA2 frame ({:02X} {:02X})", buf[0], buf[1])));
            }
            if buf[2] > 100 {
                return Err(Error::OutOfRange(buf[2] as i64));
            }
            // 公开协议资料 / 公开协议资料 read the state from byte 3 (1/2 = on power);
            // 公开协议资料' [6]&0x80 conflicts with them and is not used here.
            let charging = Some(matches!(buf[3], 1 | 2));
            Ok(Reading::new(buf[2], charging, format!("HyperX ALPHA2 frame: level {}% at byte 2, state 0x{:02X} at byte 3", buf[2], buf[3])))
        }
    }
}

/// Decode the GEN2 charging reply: state 0 = off cable, 1 = charging,
/// 2 = fully charged. Any other state is not a claim either way.
pub fn parse_charging(buf: &[u8]) -> Result<bool, Error> {
    if buf.len() < 3 {
        return Err(Error::short(buf.len(), 3));
    }
    if buf[0] != 0x66 || (buf[1] != CMD_CHARGING && buf[1] != RESP_CHARGING) {
        return Err(Error::unexpected(format!(
            "not a HyperX GEN2 charging frame ({:02X} {:02X})",
            buf[0], buf[1]
        )));
    }
    match buf[2] {
        0 => Ok(false),
        1 | 2 => Ok(true),
        state => Err(Error::no_reading(format!(
            "HyperX GEN2 charging state 0x{state:02X} is not recognised"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_have_the_documented_prefix_and_length_rule() {
        assert_eq!(&request(Variant::Gen1, 52)[..4], &[0x06, 0xFF, 0xBB, 0x02]);
        assert_eq!(&request(Variant::Gen2, 62)[..2], &[0x66, 0x89]);
        assert_eq!(&charging_request(62)[..2], &[0x66, 0x8A]);
        assert_eq!(&request(Variant::Haste2, 64)[..2], &[0x50, 0x02]);
        assert_eq!(&request(Variant::Alpha2, 64)[..2], &[0x50, 0x02]);
        assert_eq!(request(Variant::Gen2, 62).len(), 62);
        assert_eq!(request(Variant::Gen2, 200).len(), 64);
        assert!(request(Variant::Gen1, 52)[4..].iter().all(|b| *b == 0));
        assert_eq!(charging_request(62).len(), 62);
        assert!(charging_request(62)[2..].iter().all(|b| *b == 0));
    }

    #[test]
    fn gen1_and_gen2_replies_decode_the_level_offsets() {
        let mut buf = vec![0u8; 52];
        buf[0] = 0x06; buf[1] = 0xFF; buf[2] = 0xBB; buf[3] = 0x02; buf[7] = 63;
        assert_eq!(parse(Variant::Gen1, &buf).unwrap().battery, 63);
        assert!(parse(Variant::Gen1, &buf).unwrap().note.contains("mV"));
        buf[3] = 0x03;
        assert!(parse(Variant::Gen1, &buf).is_err());
        let mut g2 = vec![0u8; 62];
        g2[0] = 0x66; g2[1] = 0x89; g2[2] = 1; g2[4] = 77;
        assert_eq!(parse(Variant::Gen2, &g2).unwrap().battery, 77);
        g2[1] = 0x0D;
        assert_eq!(parse(Variant::Gen2, &g2).unwrap().battery, 77);
        g2[1] = 0x89;
        g2[2] = 0; g2[3] = 0;
        assert!(parse(Variant::Gen2, &g2).is_err());
        g2[2] = 1; g2[4] = 101;
        assert!(parse(Variant::Gen2, &g2).is_err());
    }

    #[test]
    fn haste2_and_alpha2_decode_level_and_charge() {
        let mut h = vec![0u8; 64];
        h[0] = 0x51; h[1] = 0x02; h[2] = 88; h[3] = 1;
        let r = parse(Variant::Haste2, &h).unwrap();
        assert_eq!(r.battery, 88);
        assert_eq!(r.charging, Some(true));
        h[3] = 0;
        assert_eq!(parse(Variant::Haste2, &h).unwrap().charging, Some(false));
        let mut a = vec![0u8; 64];
        a[0] = 0x51; a[1] = 0x02; a[2] = 45; a[3] = 1;
        let r = parse(Variant::Alpha2, &a).unwrap();
        assert_eq!(r.battery, 45);
        assert_eq!(r.charging, Some(true));
        a[3] = 0;
        assert_eq!(parse(Variant::Alpha2, &a).unwrap().charging, Some(false));
        a[3] = 1; a[6] = 0x80;
        assert_eq!(parse(Variant::Alpha2, &a).unwrap().charging, Some(true));
        a[3] = 0;
        assert_eq!(parse(Variant::Alpha2, &a).unwrap().charging, Some(false), "byte 6 bit 7 is not the charging state");
        assert!(parse(Variant::Alpha2, &a[..6]).is_err());
    }

    #[test]
    fn rows_cover_exactly_the_nine_simple_subset_devices() {
        assert_eq!(ROWS.len(), 11);
        assert_eq!(ROWS.iter().filter(|r| r.variant == Variant::Gen2).count(), 6);
        assert_eq!(ROWS.iter().filter(|r| r.variant == Variant::Haste2).count(), 2);
        assert!(ROWS.iter().any(|r| r.pid == 0x0FCC && r.name == "HyperX Cloud III Wireless"));
        assert!(ROWS.iter().any(|r| r.pid == 0x069F && r.name == "HyperX Cloud II Core Wireless"));
        let haste2 = ROWS.iter().find(|r| r.pid == 0x0D97).expect("Haste 2 row");
        assert!(row_matches(haste2, 0x03F0, 0x0D97, 0xFF00, 0x0001));
        assert!(!row_matches(&ROWS[0], 0x03F0, 0x018B, 0xFF00, 0x0303));
    }

    #[test]
    fn gen2_charging_state_decodes_zero_one_two_and_rejects_stray_frames() {
        let mut buf = vec![0u8; 64];
        buf[0] = 0x66;
        buf[1] = 0x8A;
        buf[2] = 0;
        assert_eq!(parse_charging(&buf), Ok(false));
        buf[2] = 1;
        assert_eq!(parse_charging(&buf), Ok(true));
        buf[2] = 2;
        assert_eq!(parse_charging(&buf), Ok(true));
        buf[1] = 0x0C;
        assert_eq!(parse_charging(&buf), Ok(true));
        buf[2] = 3;
        assert!(parse_charging(&buf).is_err());
        buf[1] = 0x8D;
        assert!(parse_charging(&buf).is_err());
        assert!(parse_charging(&buf[..2]).is_err());
    }
}
