use crate::hid_enum::{hid_exchange, HidDeviceInfo};
use crate::TelemetryReading;
use rb_core::{
    hw_db::{infer_kind_from_name, normalize_hw_name},
    DeviceKind, HardwareDb, PowerState, TransportKind,
};
use std::collections::{HashMap, HashSet};

/// Maps a standard single-cell Li-Po battery voltage (mV) to an approximate percentage.
pub fn voltage_mv_to_pct(mv: u16) -> u8 {
    if mv <= 3500 {
        return 0;
    }
    if mv >= 4180 {
        return 100;
    }
    let table: &[(u16, u8)] = &[
        (3500, 0),
        (3600, 5),
        (3680, 12),
        (3720, 20),
        (3760, 32),
        (3800, 45),
        (3850, 58),
        (3900, 68),
        (3960, 78),
        (4020, 86),
        (4100, 94),
        (4180, 100),
    ];
    for w in table.windows(2) {
        let (v0, p0) = w[0];
        let (v1, p1) = w[1];
        if mv >= v0 && mv <= v1 {
            let t = (mv - v0) as f32 / (v1 - v0) as f32;
            return (p0 as f32 + t * (p1 - p0) as f32).round().clamp(0.0, 100.0) as u8;
        }
    }
    50
}

fn hidpp_get_feature_idx(path: &str, dev_idx: u8, feat_hi: u8, feat_lo: u8) -> Option<u8> {
    let req = [0x10, dev_idx, 0x00, 0x01, feat_hi, feat_lo, 0x00];
    let resp = hid_exchange(path, &req, 7, 45)?;
    // HID++ 2.0 error frame starts with 0x8F or 0xFF
    if resp.len() >= 5 && resp[2] != 0x8F && resp[2] != 0xFF && resp[4] != 0 {
        Some(resp[4])
    } else {
        None
    }
}

fn hidpp_get_device_name(path: &str, dev_idx: u8, use_long: bool) -> Option<String> {
    let feat_idx = hidpp_get_feature_idx(path, dev_idx, 0x00, 0x05)?;
    let len_req = [0x10, dev_idx, feat_idx, 0x00, 0x00, 0x00, 0x00];
    let len_resp = hid_exchange(path, &len_req, if use_long { 20 } else { 7 }, 45)?;
    let name_len = (*len_resp.get(4)? as usize).clamp(0, 64);
    if name_len == 0 {
        return None;
    }

    let chunk_max = if use_long { 16 } else { 3 };
    let mut name_bytes = Vec::with_capacity(name_len);
    let mut offset = 0usize;
    while offset < name_len {
        let mut req = [0u8; 7];
        req[0] = 0x10;
        req[1] = dev_idx;
        req[2] = feat_idx;
        req[3] = 0x10; // getDeviceName(charIndex)
        req[4] = offset as u8;
        let resp = hid_exchange(path, &req, if use_long { 20 } else { 7 }, 45)?;
        let avail = resp.len().saturating_sub(4).min(chunk_max);
        if avail == 0 {
            break;
        }
        for &b in &resp[4..4 + avail] {
            if b == 0 || name_bytes.len() >= name_len {
                break;
            }
            name_bytes.push(b);
        }
        offset += avail;
    }

    let s = String::from_utf8_lossy(&name_bytes).trim().to_string();
    if s.is_empty() { None } else { Some(normalize_hw_name(&s)) }
}

fn hidpp_query_battery(path: &str, dev_idx: u8, use_long: bool) -> Option<(u8, bool)> {
    // 1) UnifiedBattery (0x1004)
    if let Some(feat_idx) = hidpp_get_feature_idx(path, dev_idx, 0x10, 0x04) {
        let q = [0x10, dev_idx, feat_idx, 0x11, 0x00, 0x00, 0x00];
        if let Some(st) = hid_exchange(path, &q, if use_long { 20 } else { 7 }, 45) {
            let level = st.get(4).copied().unwrap_or(0);
            if (1..=100).contains(&level) {
                let status = st.get(6).copied().unwrap_or(0);
                let charging = matches!(status, 1 | 2 | 3);
                return Some((level, charging));
            }
        }
    }

    // 2) BatteryStatus (0x1000)
    if let Some(feat_idx) = hidpp_get_feature_idx(path, dev_idx, 0x10, 0x00) {
        let q = [0x10, dev_idx, feat_idx, 0x01, 0x00, 0x00, 0x00];
        if let Some(st) = hid_exchange(path, &q, if use_long { 20 } else { 7 }, 45) {
            let level = st.get(4).copied().unwrap_or(0);
            if (1..=100).contains(&level) {
                let status = st.get(6).copied().unwrap_or(0);
                let charging = matches!(status, 1 | 2 | 3);
                return Some((level, charging));
            }
        }
    }

    // 3) BatteryVoltage (0x1001)
    if let Some(feat_idx) = hidpp_get_feature_idx(path, dev_idx, 0x10, 0x01) {
        let q = [0x10, dev_idx, feat_idx, 0x01, 0x00, 0x00, 0x00];
        if let Some(st) = hid_exchange(path, &q, if use_long { 20 } else { 7 }, 45) {
            if st.len() >= 6 {
                let mv = u16::from_be_bytes([st[4], st[5]]);
                if (3000..=4500).contains(&mv) {
                    let flags = st.get(6).copied().unwrap_or(0);
                    let charging = (flags & 0x80) != 0;
                    return Some((voltage_mv_to_pct(mv), charging));
                }
            }
        }
    }

    None
}

/// Logitech HID++ 2.0 backend (Solaar-grade: Lightspeed / Unifying / Bolt / Bluetooth / USB).
/// Reads real device name via `0x0005` and battery via `0x1004` / `0x1000` / `0x1001`.
pub fn poll(
    hid_devs: &[HidDeviceInfo],
    hw_db: &HardwareDb,
    _cached_pct: &HashMap<String, u8>,
) -> Vec<TelemetryReading> {
    let mut out = Vec::new();
    let mut seen_pair = HashSet::new();

    for d in hid_devs {
        if d.vid != 0x046D || d.usage_page != 0xFF00 || d.input_len < 7 {
            continue;
        }
        if !seen_pair.insert((d.vid, d.pid)) {
            continue;
        }
        let use_long = d.input_len >= 20;
        let mut found_any = false;

        // Probe multi-device receiver slots 1..=6 (fast bailout if slot 1 doesn't speak HID++)
        for dev_idx in 1..=6u8 {
            if dev_idx == 2 && !found_any {
                break;
            }
            if let Some((pct, charging)) = hidpp_query_battery(&d.path, dev_idx, use_long) {
                found_any = true;
                let id = format!("usb:{:04x}:{:04x}:{dev_idx}", d.vid, d.pid);
                let real_name = hidpp_get_device_name(&d.path, dev_idx, use_long)
                    .or_else(|| d.best_hw_name());
                let (name, mut kind, transport) = hw_db.resolve(
                    d.vid,
                    d.pid,
                    real_name.as_deref(),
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
        }

        // Direct USB / Bluetooth HID++ index 0xFF
        if !found_any {
            if let Some((pct, charging)) = hidpp_query_battery(&d.path, 0xFF, use_long) {
                let id = format!("usb:{:04x}:{:04x}", d.vid, d.pid);
                let real_name = hidpp_get_device_name(&d.path, 0xFF, use_long)
                    .or_else(|| d.best_hw_name());
                let (name, mut kind, transport) = hw_db.resolve(
                    d.vid,
                    d.pid,
                    real_name.as_deref(),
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
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voltage_mv_curve_is_monotonic() {
        assert_eq!(voltage_mv_to_pct(3400), 0);
        assert_eq!(voltage_mv_to_pct(3720), 20);
        assert_eq!(voltage_mv_to_pct(3900), 68);
        assert_eq!(voltage_mv_to_pct(4200), 100);
    }
}
