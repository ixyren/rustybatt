use crate::hid_enum::{hid_exchange, parse_vid_pid_from_path, HidDeviceInfo};
use crate::TelemetryReading;
use rb_core::{DeviceKind, HardwareDb, HardwareHint, PowerState, TransportKind};
use std::collections::{HashMap, HashSet};
use windows::core::GUID;
use windows::Devices::Power::BatteryReport;
use windows::Gaming::Input::RawGameController;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
    CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CONFIGRET,
    CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_Class, DEVPROPKEY, DEVPROPTYPE,
};
use windows::Win32::UI::Input::XboxController::{
    XInputGetBatteryInformation, BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL_EMPTY, BATTERY_LEVEL_FULL,
    BATTERY_LEVEL_LOW, BATTERY_LEVEL_MEDIUM, BATTERY_TYPE_DISCONNECTED, BATTERY_TYPE_WIRED,
    XINPUT_BATTERY_INFORMATION,
};

fn read_devnode_string(devinst: u32, key: &DEVPROPKEY) -> Option<String> {
    unsafe {
        let mut prop_type = DEVPROPTYPE::default();
        let mut len = 0u32;
        let _ = CM_Get_DevNode_PropertyW(devinst, key, &mut prop_type, None, &mut len, 0);
        if len < 4 || len > 2048 {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let cr: CONFIGRET = CM_Get_DevNode_PropertyW(
            devinst,
            key,
            &mut prop_type,
            Some(buf.as_mut_ptr()),
            &mut len,
            0,
        );
        if cr != CR_SUCCESS {
            return None;
        }
        let u16s: Vec<u16> = buf
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let nul = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
        let s = String::from_utf16_lossy(&u16s[..nul]).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}

pub fn list_present_device_ids() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let mut size = 0u32;
        if CM_Get_Device_ID_List_SizeW(&mut size, None, CM_GETIDLIST_FILTER_PRESENT) != CR_SUCCESS
            || size == 0
        {
            return out;
        }
        let mut buf = vec![0u16; size as usize];
        if CM_Get_Device_ID_ListW(None, &mut buf, CM_GETIDLIST_FILTER_PRESENT) != CR_SUCCESS {
            return out;
        }
        for slice in buf.split(|&c| c == 0) {
            if slice.is_empty() {
                continue;
            }
            out.push(String::from_utf16_lossy(slice));
        }
    }
    out
}

/// Scans present `XboxComposite`, `XnaComposite`, and GameSir/Xbox USB nodes for model hints.
pub fn collect_pnp_gamepad_hints() -> Vec<HardwareHint> {
    let mut hints = Vec::new();
    for id in list_present_device_ids() {
        let upper = id.to_uppercase();
        if !upper.starts_with("USB\\VID_") {
            continue;
        }
        if upper.contains("&MI_") || upper.contains("&IG_") {
            continue;
        }
        let Some((vid, pid)) = parse_vid_pid_from_path(&upper) else {
            continue;
        };
        if !matches!(vid, 0x3537 | 0x045E | 0x054C | 0x2DC8 | 0x37D7 | 0x057E) {
            continue;
        }
        let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
        let mut devinst = 0u32;
        unsafe {
            if CM_Locate_DevNodeW(
                &mut devinst,
                windows::core::PCWSTR(wide.as_ptr()),
                CM_LOCATE_DEVNODE_NORMAL,
            ) != CR_SUCCESS
            {
                continue;
            }
        }
        if let Some(bus_desc) = read_devnode_string(devinst, &DEVPKEY_Device_BusReportedDeviceDesc) {
            hints.push(HardwareHint { vid, pid, bus_desc });
        }
    }
    hints
}

fn battery_report_to_pct_and_state(report: &BatteryReport) -> (Option<u8>, PowerState) {
    let pct = match (
        report.RemainingCapacityInMilliwattHours(),
        report.FullChargeCapacityInMilliwattHours(),
    ) {
        (Ok(rem_ref), Ok(full_ref)) => {
            if let (Ok(rem), Ok(full)) = (rem_ref.Value(), full_ref.Value()) {
                if full > 0 {
                    Some(((rem as f32 / full as f32) * 100.0).round().clamp(0.0, 100.0) as u8)
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    };

    let state = match report.Status() {
        Ok(s) => {
            // Windows.System.Power.BatteryStatus: 0=NotPresent, 1=Discharging, 2=Idle, 3=Charging
            match s.0 {
                3 => PowerState::Charging,
                2 => PowerState::Sleeping,
                1 => PowerState::Active,
                _ => PowerState::Sleeping,
            }
        }
        Err(_) => PowerState::Active,
    };
    (pct, state)
}

/// Parses a GameSir Connect `0x12` vendor HID input report (64-byte or 65-byte padded).
/// Layout: report_id `0x12`, byte 35 = charge state (`0`=Active, `2`=Full/Active, other=Charging),
/// byte 36 = battery percentage (`0..=100`).
pub fn parse_gamesir_0x12_report(buf: &[u8]) -> Option<(u8, PowerState)> {
    let offset = if buf.first().copied() == Some(0x12) {
        0
    } else if buf.len() >= 38 && buf[0] == 0x00 && buf[1] == 0x12 {
        1
    } else {
        return None;
    };
    if buf.len() < offset + 37 {
        return None;
    }
    let charge_byte = buf[offset + 35];
    let pct = buf[offset + 36];
    if pct > 100 || (pct == 0 && charge_byte == 0) {
        return None;
    }
    let state = match charge_byte {
        0 | 2 => PowerState::Active,
        _ => PowerState::Charging,
    };
    Some((pct, state))
}

fn probe_gamesir_connect(hid_devs: &[HidDeviceInfo], vid: u16, pid: u16) -> Option<(u8, PowerState)> {
    if vid != 0x3537 {
        return None;
    }
    let dev = hid_devs.iter().find(|d| {
        d.vid == 0x3537
            && d.pid == pid
            && d.usage_page == 0xFFF0
            && d.input_len >= 64
            && d.output_len >= 64
    })?;
    let out_len = dev.output_len as usize;
    let mut req = vec![0u8; out_len];
    if out_len >= 65 {
        req[1] = 0x0F;
        req[2] = 0xF2;
    } else {
        req[0] = 0x0F;
        req[1] = 0xF2;
    }
    for _ in 0..2 {
        if let Some(resp) = hid_exchange(&dev.path, &req, dev.input_len as usize, 120) {
            if let Some(parsed) = parse_gamesir_0x12_report(&resp) {
                return Some(parsed);
            }
        }
    }
    None
}

fn xinput_fallback_pct() -> Option<(Option<u8>, bool)> {
    for idx in 0..4u32 {
        let mut info = XINPUT_BATTERY_INFORMATION::default();
        let res = unsafe { XInputGetBatteryInformation(idx, BATTERY_DEVTYPE_GAMEPAD, &mut info) };
        if res == 0 && info.BatteryType != BATTERY_TYPE_DISCONNECTED {
            // Many 2.4 GHz XInput dongles falsely report BATTERY_TYPE_WIRED when wireless!
            // Treat as connected & Active with unknown battery instead of faking 100% Charging.
            if info.BatteryType == BATTERY_TYPE_WIRED {
                return Some((None, false));
            }
            let pct = match info.BatteryLevel {
                BATTERY_LEVEL_EMPTY => 5,
                BATTERY_LEVEL_LOW => 20,
                BATTERY_LEVEL_MEDIUM => 55,
                BATTERY_LEVEL_FULL => 95,
                _ => return Some((None, false)),
            };
            return Some((Some(pct), false));
        }
    }
    None
}

pub fn poll(
    hid_devs: &[HidDeviceInfo],
    hw_db: &HardwareDb,
    _cached_pct: &HashMap<String, u8>,
) -> Vec<TelemetryReading> {
    let mut out = Vec::new();
    let mut seen_pair: HashSet<(u16, u16)> = HashSet::new();

    // 1) WinRT RawGameController (handles XboxComposite / GameSir / Xbox controllers)
    if let Ok(list) = RawGameController::RawGameControllers() {
        let count = list.Size().unwrap_or(0);
        for i in 0..count {
            let Ok(ctrl) = list.GetAt(i) else { continue };
            let vid = ctrl.HardwareVendorId().unwrap_or(0);
            let pid = ctrl.HardwareProductId().unwrap_or(0);
            if vid == 0 {
                continue;
            }
            seen_pair.insert((vid, pid));
            let display = ctrl.DisplayName().ok().map(|s| s.to_string());
            let (name, kind, transport) = hw_db.resolve(
                vid,
                pid,
                display.as_deref(),
                DeviceKind::Gamepad,
                TransportKind::XboxWireless,
            );
            let id = format!("usb:{vid:04x}:{pid:04x}");
            let (mut pct, mut st) = if let Some((gp, gs)) = probe_gamesir_connect(hid_devs, vid, pid) {
                (Some(gp), gs)
            } else {
                match ctrl.TryGetBatteryReport() {
                    Ok(rep) => battery_report_to_pct_and_state(&rep),
                    Err(_) => (None, PowerState::Active),
                }
            };
            if pct.is_none() {
                if let Some((xp, wired)) = xinput_fallback_pct() {
                    pct = xp;
                    if wired {
                        st = PowerState::Charging;
                    }
                }
            }
            out.push(TelemetryReading {
                id,
                detected_name: name,
                kind,
                transport,
                battery_pct: pct,
                state: st,
                vid: Some(vid),
                pid: Some(pid),
            });
        }
    }

    // 2) PnP XboxComposite / XnaComposite receiver detection (only when actually active/connected)
    let xinput_info = xinput_fallback_pct();
    for dev_id in list_present_device_ids() {
        let upper = dev_id.to_uppercase();
        if !upper.starts_with("USB\\VID_") || upper.contains("&MI_") || upper.contains("&IG_") {
            continue;
        }
        let Some((vid, pid)) = parse_vid_pid_from_path(&upper) else {
            continue;
        };
        if seen_pair.contains(&(vid, pid)) {
            continue;
        }
        let wide: Vec<u16> = dev_id.encode_utf16().chain(std::iter::once(0)).collect();
        let mut devinst = 0u32;
        unsafe {
            if CM_Locate_DevNodeW(
                &mut devinst,
                windows::core::PCWSTR(wide.as_ptr()),
                CM_LOCATE_DEVNODE_NORMAL,
            ) != CR_SUCCESS
            {
                continue;
            }
        }
        let class = read_devnode_string(devinst, &DEVPKEY_Device_Class).unwrap_or_default();
        let is_xbox_pad = class.eq_ignore_ascii_case("XboxComposite")
            || class.eq_ignore_ascii_case("XnaComposite")
            || matches!(vid, 0x3537);
        if !is_xbox_pad {
            continue;
        }
        seen_pair.insert((vid, pid));
        let bus_desc = read_devnode_string(devinst, &DEVPKEY_Device_BusReportedDeviceDesc);
        let (name, kind, transport) = hw_db.resolve(
            vid,
            pid,
            bus_desc.as_deref(),
            DeviceKind::Gamepad,
            TransportKind::XboxWireless,
        );
        let id = format!("usb:{vid:04x}:{pid:04x}");
        let (pct, st) = if let Some((gp, gs)) = probe_gamesir_connect(hid_devs, vid, pid) {
            (Some(gp), gs)
        } else if let Some((xp, wired)) = xinput_info {
            (
                xp,
                if wired { PowerState::Charging } else { PowerState::Active },
            )
        } else {
            // Only an idle USB receiver dongle is plugged in; don't show a phantom sleeping controller.
            continue;
        };
        out.push(TelemetryReading {
            id,
            detected_name: name,
            kind,
            transport,
            battery_pct: pct,
            state: st,
            vid: Some(vid),
            pid: Some(pid),
        });
    }

    let _ = GUID::zeroed();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gamesir_0x12_charge_states() {
        let mut r = [0u8; 64];
        r[0] = 0x12;
        r[35] = 0; // discharging
        r[36] = 68;
        assert_eq!(parse_gamesir_0x12_report(&r), Some((68, PowerState::Active)));

        r[35] = 1; // charging
        r[36] = 42;
        assert_eq!(parse_gamesir_0x12_report(&r), Some((42, PowerState::Charging)));

        r[35] = 2; // full
        r[36] = 100;
        assert_eq!(parse_gamesir_0x12_report(&r), Some((100, PowerState::Active)));

        let mut padded = [0u8; 65];
        padded[1] = 0x12;
        padded[36] = 0;
        padded[37] = 55;
        assert_eq!(parse_gamesir_0x12_report(&padded), Some((55, PowerState::Active)));
    }
}
