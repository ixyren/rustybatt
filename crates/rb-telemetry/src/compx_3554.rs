use crate::hid_enum::{hid_exchange, HidDeviceInfo};
use crate::wake_monitor;
use crate::TelemetryReading;
use rb_core::{DeviceKind, HardwareDb, PowerState, TransportKind};
use std::collections::{HashMap, HashSet};

/// CompX / Nordic 2.4 GHz wireless mouse backend (VXE R1 / NordicMouse, ATK, Pulsar, Zaopin).
/// Uses vendor HID UsagePage `0xFF02`, Usage `0x0002`, 17-byte Report ID `0x08`.
/// Checksum confirmed on real `3554:F58A` hardware: `0x55 - sum(bytes[0..16])`
/// (`0x4A` for cmd `0x03`, `0x49` for cmd `0x04`).
pub fn build_query_packet() -> [u8; 17] {
    build_cmd_packet(0x04)
}

pub fn build_link_packet() -> [u8; 17] {
    build_cmd_packet(0x03)
}

fn build_cmd_packet(cmd: u8) -> [u8; 17] {
    let mut pkt = [0u8; 17];
    pkt[0] = 0x08;
    pkt[1] = cmd;
    let sum: u8 = pkt[..16].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    pkt[16] = 0x55u8.wrapping_sub(sum);
    pkt
}

pub fn parse_battery_response(buf: &[u8]) -> Option<(u8, bool, bool)> {
    if buf.len() < 10 || buf[0] != 0x08 || buf[1] != 0x04 {
        return None;
    }
    let link_connected = buf[5] != 0;
    let pct = buf[6];
    let charging = buf[7] != 0;
    if pct == 0 || pct > 100 {
        return Some((0, charging, false));
    }
    Some((pct, charging, link_connected))
}

pub fn poll(
    hid_devs: &[HidDeviceInfo],
    hw_db: &HardwareDb,
    _cached_pct: &HashMap<String, u8>,
    now_ms: u64,
) -> Vec<TelemetryReading> {
    let mut raw_readings: Vec<(TelemetryReading, bool)> = Vec::new();
    let mut live_wired_vids: HashSet<u16> = HashSet::new();
    let mut seen_pair = HashSet::new();

    for d in hid_devs {
        let is_compx = matches!(d.vid, 0x3554 | 0x373B);
        if !is_compx || d.usage_page != 0xFF02 || d.usage != 0x0002 || d.input_len < 16 {
            continue;
        }
        if !seen_pair.insert((d.vid, d.pid)) {
            continue;
        }

        let id = format!("usb:{:04x}:{:04x}", d.vid, d.pid);
        let prod_low = d.product.as_deref().unwrap_or("").to_lowercase();
        let inferred_transport = if prod_low.contains("dongle") || prod_low.contains("receiver") {
            TransportKind::Wireless24G
        } else {
            TransportKind::WiredUsb
        };
        let hw_name = d.best_hw_name();
        let (name, kind, _db_tr) = hw_db.resolve(
            d.vid,
            d.pid,
            hw_name.as_deref(),
            DeviceKind::Mouse,
            inferred_transport,
        );

        let idle_ms = now_ms.saturating_sub(wake_monitor::last_mouse_input_ms());
        let mut parsed: Option<(u8, bool, bool)> = None;
        let req = build_query_packet();
        let timeouts: &[u32] = if inferred_transport == TransportKind::Wireless24G
            && (!wake_monitor::mouse_has_moved() || idle_ms >= 15_000)
        {
            &[75u32]
        } else {
            &[75u32, 95u32]
        };
        for &timeout_ms in timeouts {
            if let Some(buf) = hid_exchange(&d.path, &req, d.input_len as usize, timeout_ms) {
                if let Some((pct, ch, conn)) = parse_battery_response(&buf) {
                    if pct > 0 {
                        parsed = Some((pct, ch, conn));
                        break;
                    }
                    parsed = Some((0, ch, false));
                }
            }
        }
        let has_live_pct = matches!(parsed, Some((pct, _, _)) if pct > 0);
        if inferred_transport == TransportKind::WiredUsb && has_live_pct {
            live_wired_vids.insert(d.vid);
        }

        let (battery_pct, state) = match parsed {
            Some((pct, charging, connected)) if pct > 0 => {
                let st = if charging || inferred_transport == TransportKind::WiredUsb {
                    PowerState::Charging
                } else if !connected && idle_ms > 180_000 {
                    PowerState::Sleeping
                } else {
                    PowerState::Active
                };
                (Some(pct), st)
            }
            _ => {
                let st = if wake_monitor::mouse_has_moved() && idle_ms < 15_000 {
                    PowerState::Active
                } else {
                    PowerState::Sleeping
                };
                (None, st)
            }
        };

        raw_readings.push((
            TelemetryReading {
                id,
                detected_name: name,
                kind,
                transport: inferred_transport,
                battery_pct,
                state,
                vid: Some(d.vid),
                pid: Some(d.pid),
            },
            has_live_pct,
        ));
    }

    // Suppress duplicate idle 2.4 GHz dongle on the same VID when the wired mouse itself is reporting live.
    raw_readings
        .into_iter()
        .filter(|(r, has_live)| {
            !(r.transport == TransportKind::Wireless24G
                && !has_live
                && r.vid.is_some_and(|v| live_wired_vids.contains(&v)))
        })
        .map(|(r, _)| r)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compx_query_checksum_and_parse() {
        let q = build_query_packet();
        assert_eq!(q[0], 0x08);
        assert_eq!(q[1], 0x04);
        assert_eq!(q[16], 0x49);
        assert_eq!(build_link_packet()[16], 0x4A);

        let mut resp = [0u8; 17];
        resp[0] = 0x08;
        resp[1] = 0x04;
        resp[5] = 0x02; // awake/linked
        resp[6] = 84;   // 84%
        resp[7] = 0x01; // charging
        assert_eq!(parse_battery_response(&resp), Some((84, true, true)));
    }
}
