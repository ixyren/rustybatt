use crate::hid_enum::{hid_read_once, HidDeviceInfo};
use crate::TelemetryReading;
use rb_core::{DeviceKind, HardwareDb, PowerState, TransportKind};
use std::collections::{HashMap, HashSet};

/// Parses DualSense / DualSense Edge battery state from USB (`0x01`) or Bluetooth (`0x31`) report.
pub fn parse_dualsense_report(buf: &[u8]) -> Option<(u8, PowerState, TransportKind)> {
    let (status, tr) = match buf.first().copied()? {
        0x01 if buf.len() > 53 => (buf[53], TransportKind::WiredUsb),
        0x31 if buf.len() > 54 => (buf[54], TransportKind::Bluetooth),
        _ => return None,
    };
    let level_nib = status & 0x0F;
    let state_nib = (status >> 4) & 0x0F;
    let pct = ((level_nib as u16 * 10) + 5).min(100) as u8;
    let state = match state_nib {
        0x1 => PowerState::Charging,
        0x2 => PowerState::Active,
        0x0 => PowerState::Active,
        _ => PowerState::Active,
    };
    Some((if state_nib == 0x2 { 100 } else { pct }, state, tr))
}

/// Parses DualShock 4 battery state from USB (`0x01`) or Bluetooth (`0x11`) report.
pub fn parse_ds4_report(buf: &[u8]) -> Option<(u8, PowerState, TransportKind)> {
    let (status, tr) = match buf.first().copied()? {
        0x01 if buf.len() > 30 => (buf[30], TransportKind::WiredUsb),
        0x11 if buf.len() > 32 => (buf[32], TransportKind::Bluetooth),
        _ => return None,
    };
    let cable = (status & 0x10) != 0;
    let level_nib = status & 0x0F;
    let pct = ((level_nib as u16 * 10) + 5).min(100) as u8;
    let state = if cable {
        PowerState::Charging
    } else {
        PowerState::Active
    };
    Some((pct, state, tr))
}

/// Sony DualSense / DualSense Edge / DualShock 4 battery backend (`VID 0x054C`).
pub fn poll(
    hid_devs: &[HidDeviceInfo],
    hw_db: &HardwareDb,
    _cached_pct: &HashMap<String, u8>,
) -> Vec<TelemetryReading> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for d in hid_devs {
        if d.vid != 0x054C || d.usage_page != 0x0001 || d.usage != 0x0005 {
            continue;
        }
        let is_dualsense = matches!(d.pid, 0x0CE6 | 0x0DF2);
        let is_ds4 = matches!(d.pid, 0x05C4 | 0x09CC);
        if !is_dualsense && !is_ds4 {
            continue;
        }
        if !seen.insert((d.vid, d.pid)) {
            continue;
        }

        let read_len = (d.input_len as usize).max(64);
        let Some(buf) = hid_read_once(&d.path, read_len, 80) else {
            continue;
        };
        let parsed = if is_dualsense {
            parse_dualsense_report(&buf)
        } else {
            parse_ds4_report(&buf)
        };
        let Some((pct, state, transport)) = parsed else {
            continue;
        };

        let id = format!("usb:{:04x}:{:04x}", d.vid, d.pid);
        let hw_name = d.best_hw_name();
        let (name, kind, _) = hw_db.resolve(
            d.vid,
            d.pid,
            hw_name.as_deref(),
            DeviceKind::Gamepad,
            transport,
        );

        out.push(TelemetryReading {
            id,
            detected_name: name,
            kind,
            transport,
            battery_pct: Some(pct),
            state,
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
    fn parses_dualsense_and_ds4_reports() {
        let mut ds_bt = [0u8; 64];
        ds_bt[0] = 0x31;
        ds_bt[54] = 0x16; // charging, level 6 -> 65%
        assert_eq!(
            parse_dualsense_report(&ds_bt),
            Some((65, PowerState::Charging, TransportKind::Bluetooth))
        );

        let mut ds_usb = [0u8; 64];
        ds_usb[0] = 0x01;
        ds_usb[53] = 0x20; // full
        assert_eq!(
            parse_dualsense_report(&ds_usb),
            Some((100, PowerState::Active, TransportKind::WiredUsb))
        );

        let mut ds4_bt = [0u8; 64];
        ds4_bt[0] = 0x11;
        ds4_bt[32] = 0x04; // discharging, level 4 -> 45%
        assert_eq!(
            parse_ds4_report(&ds4_bt),
            Some((45, PowerState::Active, TransportKind::Bluetooth))
        );
    }
}
