use crate::hid_enum::{hid_exchange, HidDeviceInfo};
use crate::TelemetryReading;
use rb_core::{DeviceKind, HardwareDb, PowerState, TransportKind};
use std::collections::{HashMap, HashSet};

fn map_bars_or_pct(raw: u8) -> Option<u8> {
    match raw {
        0 => None,
        1..=4 => Some(raw * 25),
        5..=100 => Some(raw),
        _ => None,
    }
}

pub fn parse_steelseries_reply(buf: &[u8]) -> Option<(u8, bool)> {
    // Nova / Arctis 0xB0 or 0x18 replies carry level in byte [2] or [3], charging in next byte.
    if buf.len() >= 4 && (buf[1] == 0xB0 || buf[0] == 0xB0) {
        let base = if buf[0] == 0xB0 { 2 } else { 3 };
        let pct = map_bars_or_pct(*buf.get(base)?)?;
        let charging = *buf.get(base + 1).unwrap_or(&0) != 0;
        return Some((pct, charging));
    }
    if buf.len() >= 4 && (buf[1] == 0x18 || buf[0] == 0x18) {
        let base = if buf[0] == 0x18 { 2 } else { 3 };
        let pct = map_bars_or_pct(*buf.get(base)?)?;
        let charging = *buf.get(base + 1).unwrap_or(&0) != 0;
        return Some((pct, charging));
    }
    None
}

pub fn parse_corsair_reply(buf: &[u8]) -> Option<(u8, bool)> {
    // Legacy Void / HS70: [0x64, ..., pct, status] or Slipstream [0x02, 0x09, ...]
    if buf.len() >= 4 && (buf[0] == 0x64 || buf[1] == 0x64) {
        let base = if buf[0] == 0x64 { 2 } else { 3 };
        let pct = *buf.get(base)?;
        if (1..=100).contains(&pct) {
            let charging = (*buf.get(base + 1).unwrap_or(&0) & 0x01) != 0;
            return Some((pct, charging));
        }
    }
    if buf.len() >= 6 && buf[0] == 0x02 && buf[1] == 0x09 {
        let pct = buf[4];
        if (1..=100).contains(&pct) {
            let charging = buf[5] != 0;
            return Some((pct, charging));
        }
    }
    None
}

pub fn parse_hyperx_reply(buf: &[u8]) -> Option<(u8, bool)> {
    // Cloud II / Alpha / Stinger 2 replies on 0x21 or 0x06
    if buf.len() >= 8 && buf[0] == 0x21 && buf[2] == 0x05 {
        let pct = buf[7];
        if (1..=100).contains(&pct) {
            return Some((pct, buf.get(5).copied().unwrap_or(0) != 0));
        }
    }
    if buf.len() >= 6 && buf[0] == 0x06 && buf[3] == 0x02 {
        let pct = buf[4];
        if (1..=100).contains(&pct) {
            return Some((pct, buf[5] != 0));
        }
    }
    None
}

/// Multi-brand wireless gaming headset backend (HeadsetControl protocols):
/// - SteelSeries (`VID 0x1038`)
/// - Corsair (`VID 0x1B1C`)
/// - HyperX (`VID 0x0951` / `0x03F0`)
pub fn poll(
    hid_devs: &[HidDeviceInfo],
    hw_db: &HardwareDb,
    _cached_pct: &HashMap<String, u8>,
) -> Vec<TelemetryReading> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for d in hid_devs {
        if d.usage_page < 0xFF00 || d.output_len < 8 || d.input_len < 8 {
            continue;
        }
        let is_ss = d.vid == 0x1038;
        let is_corsair = d.vid == 0x1B1C;
        let is_hyperx = matches!(d.vid, 0x0951 | 0x03F0);
        if !is_ss && !is_corsair && !is_hyperx {
            continue;
        }
        if seen.contains(&(d.vid, d.pid)) {
            continue;
        }

        let out_len = d.output_len as usize;
        let in_len = d.input_len as usize;
        let mut parsed: Option<(u8, bool)> = None;

        if is_ss {
            for cmd in [[0x00u8, 0xB0], [0x06, 0x18]] {
                let mut req = vec![0u8; out_len];
                req[0] = cmd[0];
                req[1] = cmd[1];
                if let Some(resp) = hid_exchange(&d.path, &req, in_len, 50) {
                    if let Some(r) = parse_steelseries_reply(&resp) {
                        parsed = Some(r);
                        break;
                    }
                }
            }
        } else if is_corsair {
            for cmd in [vec![0x00u8, 0xC9, 0x64], vec![0x00u8, 0x02, 0x09, 0x0F]] {
                let mut req = vec![0u8; out_len];
                let n = cmd.len().min(out_len);
                req[..n].copy_from_slice(&cmd[..n]);
                if let Some(resp) = hid_exchange(&d.path, &req, in_len, 50) {
                    if let Some(r) = parse_corsair_reply(&resp) {
                        parsed = Some(r);
                        break;
                    }
                }
            }
        } else if is_hyperx {
            for cmd in [
                vec![0x00u8, 0x21, 0xFF, 0x05],
                vec![0x00u8, 0x06, 0xFF, 0xBB, 0x02],
            ] {
                let mut req = vec![0u8; out_len];
                let n = cmd.len().min(out_len);
                req[..n].copy_from_slice(&cmd[..n]);
                if let Some(resp) = hid_exchange(&d.path, &req, in_len, 50) {
                    if let Some(r) = parse_hyperx_reply(&resp) {
                        parsed = Some(r);
                        break;
                    }
                }
            }
        }

        let Some((pct, charging)) = parsed else {
            continue;
        };
        seen.insert((d.vid, d.pid));
        let id = format!("usb:{:04x}:{:04x}", d.vid, d.pid);
        let hw_name = d.best_hw_name();
        let (name, kind, transport) = hw_db.resolve(
            d.vid,
            d.pid,
            hw_name.as_deref(),
            DeviceKind::Headset,
            TransportKind::Wireless24G,
        );

        out.push(TelemetryReading {
            id,
            detected_name: name,
            kind,
            transport,
            battery_pct: Some(pct),
            state: if charging {
                PowerState::Charging
            } else {
                PowerState::Active
            },
            vid: Some(d.vid),
            pid: Some(d.pid),
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_steelseries_corsair_hyperx_replies() {
        assert_eq!(parse_steelseries_reply(&[0x00, 0xB0, 0x00, 3, 1]), Some((75, true)));
        assert_eq!(parse_corsair_reply(&[0x64, 0x00, 82, 0]), Some((82, false)));
        assert_eq!(parse_hyperx_reply(&[0x06, 0xFF, 0xBB, 0x02, 64, 1]), Some((64, true)));
    }
}
