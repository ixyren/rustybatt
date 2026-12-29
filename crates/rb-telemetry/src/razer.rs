use crate::hid_enum::{hid_feature_exchange, HidDeviceInfo};
use crate::TelemetryReading;
use rb_core::{hw_db::infer_kind_from_name, DeviceKind, HardwareDb, PowerState, TransportKind};
use std::collections::{HashMap, HashSet};

/// Builds a 91-byte Razer HID feature report (Report ID `0x00` + 90-byte payload).
/// XOR checksum over payload bytes `2..88` is placed at payload byte `88` (index `89`).
pub fn build_razer_packet(tx_id: u8, cmd_class: u8, cmd_id: u8, data_size: u8) -> [u8; 91] {
    let mut pkt = [0u8; 91];
    pkt[0] = 0x00; // Report ID
    pkt[1] = 0x00; // status: new command
    pkt[2] = tx_id;
    pkt[6] = data_size;
    pkt[7] = cmd_class;
    pkt[8] = cmd_id;
    let mut crc = 0u8;
    for &b in &pkt[3..89] {
        crc ^= b;
    }
    pkt[89] = crc;
    pkt
}

pub fn parse_razer_battery_reply(buf: &[u8]) -> Option<u8> {
    // 91-byte reply: Report ID [0], status [1] == 0x02 (successful), args[1] = [10] raw 0..=255
    if buf.len() >= 11 && buf[1] == 0x02 && buf[7] == 0x07 && buf[8] == 0x80 {
        let raw = buf[10];
        if raw == 0 {
            return None;
        }
        return Some(((raw as f32 / 255.0) * 100.0).round().clamp(1.0, 100.0) as u8);
    }
    None
}

pub fn parse_razer_charging_reply(buf: &[u8]) -> Option<bool> {
    if buf.len() >= 11 && buf[1] == 0x02 && buf[7] == 0x07 && buf[8] == 0x84 {
        return Some(buf[10] != 0);
    }
    None
}

/// Razer 90-byte HID Feature Report battery backend (`VID 0x1532` wireless mice/keyboards/headsets).
pub fn poll(
    hid_devs: &[HidDeviceInfo],
    hw_db: &HardwareDb,
    _cached_pct: &HashMap<String, u8>,
) -> Vec<TelemetryReading> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for d in hid_devs {
        if d.vid != 0x1532 || d.feature_len < 90 {
            continue;
        }
        if !seen.insert((d.vid, d.pid)) {
            continue;
        }

        let tx_id = 0x1F;
        let batt_req = build_razer_packet(tx_id, 0x07, 0x80, 0x02);
        let pct = hid_feature_exchange(&d.path, &batt_req, 20)
            .and_then(|resp| parse_razer_battery_reply(&resp));

        let Some(pct) = pct else {
            continue;
        };

        let ch_req = build_razer_packet(tx_id, 0x07, 0x84, 0x02);
        let charging = hid_feature_exchange(&d.path, &ch_req, 15)
            .and_then(|resp| parse_razer_charging_reply(&resp))
            .unwrap_or(false);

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
    fn razer_packet_checksum_and_reply() {
        let p = build_razer_packet(0x1F, 0x07, 0x80, 0x02);
        // OpenRazer CRC: XOR of payload bytes 2..88 (skipping status [1] and transaction_id [2])
        assert_eq!(p[89], 0x02 ^ 0x07 ^ 0x80);

        let mut resp = [0u8; 91];
        resp[1] = 0x02;
        resp[7] = 0x07;
        resp[8] = 0x80;
        resp[10] = 191; // ~75%
        assert_eq!(parse_razer_battery_reply(&resp), Some(75));

        resp[8] = 0x84;
        resp[10] = 1;
        assert_eq!(parse_razer_charging_reply(&resp), Some(true));
    }
}
