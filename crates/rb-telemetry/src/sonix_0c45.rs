use crate::hid_enum::{hid_exchange, HidDeviceInfo};
use crate::wake_monitor;
use crate::TelemetryReading;
use rb_core::{DeviceKind, HardwareDb, PowerState, TransportKind};
use std::collections::{HashMap, HashSet};

/// SONiX / Royuan / EVision 2.4 GHz keyboard backend.
/// Non-blocking probe on `FF60:0061` with persistent sleep retention when stock 2.4G firmware returns `lv=00`.
pub fn poll(
    hid_devs: &[HidDeviceInfo],
    hw_db: &HardwareDb,
    _cached_pct: &HashMap<String, u8>,
    now_ms: u64,
) -> Vec<TelemetryReading> {
    let mut out = Vec::new();
    let mut by_pair: HashMap<(u16, u16), Vec<&HidDeviceInfo>> = HashMap::new();

    for d in hid_devs {
        if d.vid == 0x0C45 && d.usage_page == 0xFF60 && d.usage == 0x0061 {
            by_pair.entry((d.vid, d.pid)).or_default().push(d);
        }
    }

    let mut handled = HashSet::new();
    for ((vid, pid), cols) in by_pair {
        if !handled.insert((vid, pid)) {
            continue;
        }
        let id = format!("usb:{vid:04x}:{pid:04x}");
        let raw_hint = cols.iter().find_map(|c| c.best_hw_name());

        let (name, kind, transport) = hw_db.resolve(
            vid,
            pid,
            raw_hint.as_deref(),
            DeviceKind::Keyboard,
            TransportKind::Wireless24G,
        );

        let mut live_pct: Option<u8> = None;
        let mut charging = false;

        for c in &cols {
            if live_pct.is_some() {
                break;
            }
            if c.input_len == 65 && c.output_len == 65 {
                let mut req_0402 = [0u8; 65];
                req_0402[1] = 0x04;
                req_0402[2] = 0x02;
                let mut req_aa10 = [0u8; 65];
                req_aa10[1] = 0xAA;
                req_aa10[2] = 0x10;
                let mut req_f7 = [0u8; 65];
                req_f7[1] = 0xF7;
                for (req, parser) in [
                    (&req_0402, parse_sonix_0402 as fn(&[u8]) -> Option<(u8, bool)>),
                    (&req_aa10, parse_sonix_aa10),
                    (&req_f7, parse_sonix_f7),
                ] {
                    if let Some(resp) = hid_exchange(&c.path, req, 65, 50) {
                        if let Some((pct, ch)) = parser(&resp) {
                            live_pct = Some(pct);
                            charging = ch;
                            break;
                        }
                    }
                }
            } else if c.input_len == 33 && c.output_len == 33 {
                let mut req_2001 = [0u8; 33];
                req_2001[1] = 0x20;
                req_2001[2] = 0x01;
                let mut req_0402 = [0u8; 33];
                req_0402[1] = 0x04;
                req_0402[2] = 0x02;
                for (req, parser) in [
                    (&req_2001, parse_sonix_2001 as fn(&[u8]) -> Option<(u8, bool)>),
                    (&req_0402, parse_sonix_0402),
                ] {
                    if let Some(resp) = hid_exchange(&c.path, req, 33, 50) {
                        if let Some((pct, ch)) = parser(&resp) {
                            live_pct = Some(pct);
                            charging = ch;
                            break;
                        }
                    }
                }
            }
        }

        let kbd_idle_ms = now_ms.saturating_sub(wake_monitor::last_kbd_input_ms());
        let state = if charging {
            PowerState::Charging
        } else if live_pct.is_some() || !wake_monitor::kbd_has_typed() || kbd_idle_ms < 240_000 {
            PowerState::Active
        } else {
            PowerState::Sleeping
        };

        out.push(TelemetryReading {
            id: id.clone(),
            detected_name: name,
            kind,
            transport,
            battery_pct: live_pct,
            state,
            vid: Some(vid),
            pid: Some(pid),
        });
    }

    out
}

fn map_sonix_level(lv: u8, ch: bool) -> Option<(u8, bool)> {
    match lv {
        0 => None,
        1..=4 => Some((lv * 25, ch)),
        5..=100 => Some((lv, ch)),
        _ => None,
    }
}

pub fn parse_sonix_aa10(buf: &[u8]) -> Option<(u8, bool)> {
    // Real `0C45:FDFD` AA 10 layout: [report_id, 0x0F, 0x01, 0x01, 0x11 (hdr/len), wm, level, charging]
    if buf.len() >= 8 && buf[1] == 0x0F && buf[2] == 0x01 {
        let lv = buf[6];
        let ch = buf[7] != 0;
        return map_sonix_level(lv, ch);
    }
    None
}

pub fn parse_sonix_2001(buf: &[u8]) -> Option<(u8, bool)> {
    if buf.len() >= 8 && buf[1] == 0x20 && buf[2] == 0x01 {
        let lv = buf[4];
        let ch = buf[5] != 0;
        return map_sonix_level(lv, ch);
    }
    None
}

pub fn parse_sonix_0402(buf: &[u8]) -> Option<(u8, bool)> {
    // Royuan / SONiX `04 02` battery query echoes [report_id, 0x04, 0x02, ..., level, charging]
    if buf.len() >= 8 && buf[1] == 0x04 && buf[2] == 0x02 {
        let lv = buf[6];
        let ch = buf[7] != 0;
        return map_sonix_level(lv, ch);
    }
    None
}

pub fn parse_sonix_f7(buf: &[u8]) -> Option<(u8, bool)> {
    // Royuan / AJAZZ `F7` status query echoes [report_id, 0xF7, ..., level, charging]
    if buf.len() >= 8 && buf[1] == 0xF7 {
        let lv = buf[5];
        let ch = buf[6] != 0;
        return map_sonix_level(lv, ch);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sonix_zero_level_returns_none_to_trigger_sleep_retention() {
        // Regression test: buf[4] == 0x11 (17) is header/length, NOT 17% battery!
        let real_empty = [0x00, 0x0F, 0x01, 0x01, 0x11, 0x00, 0x00, 0x00];
        assert_eq!(parse_sonix_aa10(&real_empty), None);
        let four_bars = [0x00, 0x0F, 0x01, 0x01, 0x11, 0x01, 0x04, 0x00];
        assert_eq!(parse_sonix_aa10(&four_bars), Some((100, false)));
        let direct_pct = [0x00, 0x0F, 0x01, 0x01, 0x11, 0x01, 0x55, 0x01];
        assert_eq!(parse_sonix_aa10(&direct_pct), Some((85, true)));
    }
}
