use crate::hid_enum::{hid_exchange, HidDeviceInfo};
use crate::TelemetryReading;
use rb_core::{hw_db::infer_kind_from_name, DeviceKind, HardwareDb, PowerState, TransportKind};
use std::collections::{HashMap, HashSet};

pub fn parse_asus_rog_reply(buf: &[u8]) -> Option<(u8, bool)> {
    // ASUS ROG wireless mice/keyboards reply `[report_id, 0x12, 0x07, charging, pct, ...]`
    if buf.len() >= 5 && buf[1] == 0x12 && buf[2] == 0x07 {
        let charging = buf[3] != 0;
        let pct = buf[4];
        if (1..=100).contains(&pct) {
            return Some((pct, charging));
        }
    }
    None
}

/// ASUS ROG 2.4 GHz wireless mouse/keyboard backend (`VID 0x0B05`).
pub fn poll(
    hid_devs: &[HidDeviceInfo],
    hw_db: &HardwareDb,
    _cached_pct: &HashMap<String, u8>,
) -> Vec<TelemetryReading> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for d in hid_devs {
        if d.vid != 0x0B05 || d.usage_page < 0xFF00 || d.input_len < 64 || d.output_len < 64 {
            continue;
        }
        if seen.contains(&(d.vid, d.pid)) {
            continue;
        }
        let mut req = vec![0u8; d.output_len as usize];
        req[1] = 0x12;
        req[2] = 0x07;
        let Some(resp) = hid_exchange(&d.path, &req, d.input_len as usize, 50) else {
            continue;
        };
        let Some((pct, charging)) = parse_asus_rog_reply(&resp) else {
            continue;
        };
        seen.insert((d.vid, d.pid));
        let id = format!("usb:{:04x}:{:04x}", d.vid, d.pid);
        let hw_name = d.best_hw_name();
        let (name, mut kind, transport) = hw_db.resolve(
            d.vid,
            d.pid,
            hw_name.as_deref(),
            DeviceKind::Mouse,
            TransportKind::Wireless24G,
        );
        let inferred = infer_kind_from_name(&name);
        if inferred != DeviceKind::Generic {
            kind = inferred;
        }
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
    fn parses_asus_rog_battery_reply() {
        let mut r = [0u8; 64];
        r[1] = 0x12;
        r[2] = 0x07;
        r[3] = 0; // discharging
        r[4] = 88;
        assert_eq!(parse_asus_rog_reply(&r), Some((88, false)));
    }
}
