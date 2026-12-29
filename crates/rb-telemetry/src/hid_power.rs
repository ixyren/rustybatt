use crate::hid_enum::HidDeviceInfo;
use crate::TelemetryReading;
use rb_core::{DeviceKind, HardwareDb, PowerState, TransportKind};
use std::collections::{HashMap, HashSet};
use windows::core::PCWSTR;
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetFeature, HidD_GetPreparsedData, HidP_Feature,
    HidP_GetValueCaps, HIDP_VALUE_CAPS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};

/// Generic HID Power Device (`0x84`/`0x85`) & Battery Strength (`0x06:0x20`) fallback backend.
pub fn poll(
    hid_devs: &[HidDeviceInfo],
    hw_db: &HardwareDb,
    _cached_pct: &HashMap<String, u8>,
) -> Vec<TelemetryReading> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for d in hid_devs {
        if d.usage_page != 0x0084 && d.usage_page != 0x0085 && d.usage_page != 0x0006 {
            continue;
        }
        if !seen.insert((d.vid, d.pid)) {
            continue;
        }

        let wide: Vec<u16> = d.path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut pct: Option<u8> = None;

        unsafe {
            let Ok(handle) = CreateFileW(
                PCWSTR(wide.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            ) else {
                continue;
            };
            if handle == INVALID_HANDLE_VALUE {
                continue;
            }
            let mut preparsed = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(handle, &mut preparsed).as_bool() {
                let mut count = 16u16;
                let mut caps = vec![HIDP_VALUE_CAPS::default(); count as usize];
                if HidP_GetValueCaps(HidP_Feature, caps.as_mut_ptr(), &mut count, preparsed).is_ok() {
                    for cap in &caps[..count as usize] {
                        if cap.UsagePage == 0x0006 || cap.UsagePage == 0x0085 {
                            let mut feat = vec![0u8; (d.feature_len as usize).max(4)];
                            feat[0] = cap.ReportID;
                            if HidD_GetFeature(handle, feat.as_mut_ptr() as *mut _, feat.len() as u32)
                                .as_bool()
                            {
                                let v = feat.get(1).copied().unwrap_or(0);
                                if (1..=100).contains(&v) {
                                    pct = Some(v);
                                    break;
                                }
                            }
                        }
                    }
                }
                let _ = HidD_FreePreparsedData(preparsed);
            }
            let _ = CloseHandle(handle);
        }

        if let Some(p) = pct {
            let id = format!("usb:{:04x}:{:04x}", d.vid, d.pid);
            let hw_name = d.best_hw_name();
            let (name, mut kind, transport) = hw_db.resolve(
                d.vid,
                d.pid,
                hw_name.as_deref(),
                DeviceKind::Generic,
                TransportKind::Wireless24G,
            );
            if kind == DeviceKind::Generic {
                kind = rb_core::hw_db::infer_kind_from_name(&name);
            }
            out.push(TelemetryReading {
                id: id.clone(),
                detected_name: name,
                kind,
                transport,
                battery_pct: Some(p),
                state: PowerState::Active,
                vid: Some(d.vid),
                pid: Some(d.pid),
            });
        }
    }

    out
}
