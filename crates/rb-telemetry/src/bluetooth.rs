use crate::gamepad::list_present_device_ids;
use crate::TelemetryReading;
use rb_core::{
    hw_db::{infer_kind_from_name, normalize_hw_name},
    HardwareDb, PowerState, TransportKind,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
    CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_ENUMERATOR, CM_LOCATE_DEVNODE_PHANTOM, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_ContainerId, DEVPKEY_Device_FriendlyName, DEVPROPKEY, DEVPROPTYPE,
};

// {104EA319-6EE2-4701-BD47-8DDBF425BBE5}, 2 — DEVPKEY_Bluetooth_Battery (BYTE 0..=100)
const DEVPKEY_BLUETOOTH_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
    pid: 2,
};

// {83DA6326-97A6-4088-9453-A1923F573B29}, 15 — DEVPKEY_Device_IsConnected (BOOLEAN)
const DEVPKEY_DEVICE_IS_CONNECTED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29),
    pid: 15,
};

fn read_bool(devinst: u32, key: &DEVPROPKEY) -> Option<bool> {
    unsafe {
        let mut pt = DEVPROPTYPE::default();
        let mut len = 1u32;
        let mut val = 0u8;
        if CM_Get_DevNode_PropertyW(
            devinst,
            key,
            &mut pt,
            Some(&mut val as *mut u8),
            &mut len,
            0,
        ) == CR_SUCCESS
        {
            Some(val != 0)
        } else {
            None
        }
    }
}

fn read_str(devinst: u32, key: &DEVPROPKEY) -> Option<String> {
    unsafe {
        let mut pt = DEVPROPTYPE::default();
        let mut len = 0u32;
        let _ = CM_Get_DevNode_PropertyW(devinst, key, &mut pt, None, &mut len, 0);
        if len < 4 || len > 1024 {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        if CM_Get_DevNode_PropertyW(devinst, key, &mut pt, Some(buf.as_mut_ptr()), &mut len, 0)
            != CR_SUCCESS
        {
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

fn read_u8(devinst: u32, key: &DEVPROPKEY) -> Option<u8> {
    unsafe {
        let mut pt = DEVPROPTYPE::default();
        let mut len = 1u32;
        let mut val = 0u8;
        if CM_Get_DevNode_PropertyW(
            devinst,
            key,
            &mut pt,
            Some(&mut val as *mut u8),
            &mut len,
            0,
        ) == CR_SUCCESS
            && val <= 100
        {
            Some(val)
        } else {
            None
        }
    }
}

fn read_guid(devinst: u32, key: &DEVPROPKEY) -> Option<[u8; 16]> {
    unsafe {
        let mut pt = DEVPROPTYPE::default();
        let mut len = 16u32;
        let mut buf = [0u8; 16];
        if CM_Get_DevNode_PropertyW(devinst, key, &mut pt, Some(buf.as_mut_ptr()), &mut len, 0)
            == CR_SUCCESS
        {
            Some(buf)
        } else {
            None
        }
    }
}

fn extract_bt_mac(instance_id: &str) -> Option<String> {
    let upper = instance_id.to_uppercase();
    if let Some(idx) = upper.find("DEV_") {
        let mac: String = upper[idx + 4..]
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect();
        if mac.len() == 12 {
            return Some(mac.to_lowercase());
        }
    }
    None
}

fn list_enumerator_device_ids(enumerator: PCWSTR) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let mut size = 0u32;
        if CM_Get_Device_ID_List_SizeW(&mut size, enumerator, CM_GETIDLIST_FILTER_ENUMERATOR)
            != CR_SUCCESS
            || size == 0
        {
            return out;
        }
        let mut buf = vec![0u16; size as usize];
        if CM_Get_Device_ID_ListW(enumerator, &mut buf, CM_GETIDLIST_FILTER_ENUMERATOR)
            != CR_SUCCESS
        {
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

/// Scans Bluetooth Classic (`BTHENUM`) and Bluetooth LE (`BTHLE`) devices — including paired
/// disconnected phantom nodes — across their full PnP `ContainerId`.
pub fn poll(_hw_db: &HardwareDb, _cached_pct: &HashMap<String, u8>) -> Vec<TelemetryReading> {
    let present_set: HashSet<String> = list_present_device_ids()
        .into_iter()
        .map(|s| s.to_uppercase())
        .collect();

    let mut all_bt_ids: Vec<String> = Vec::new();
    all_bt_ids.extend(list_enumerator_device_ids(w!("BTHENUM")));
    all_bt_ids.extend(list_enumerator_device_ids(w!("BTHLE")));
    all_bt_ids.extend(list_enumerator_device_ids(w!("BTHHFENUM")));

    let mut container_battery: HashMap<[u8; 16], u8> = HashMap::new();
    let mut container_present: HashSet<[u8; 16]> = HashSet::new();
    let mut bt_nodes: BTreeMap<
        String,
        (String, TransportKind, Option<[u8; 16]>, bool, Option<bool>),
    > = BTreeMap::new();

    for dev_id in &all_bt_ids {
        let upper = dev_id.to_uppercase();
        if !upper.starts_with("BTHENUM\\")
            && !upper.starts_with("BTHLE\\")
            && !upper.starts_with("BTHHFENUM\\")
        {
            continue;
        }
        let is_present = present_set.contains(&upper);
        let wide: Vec<u16> = dev_id.encode_utf16().chain(std::iter::once(0)).collect();
        let mut devinst = 0u32;
        unsafe {
            if CM_Locate_DevNodeW(
                &mut devinst,
                PCWSTR(wide.as_ptr()),
                CM_LOCATE_DEVNODE_PHANTOM,
            ) != CR_SUCCESS
            {
                continue;
            }
        }
        let cid = read_guid(devinst, &DEVPKEY_Device_ContainerId);
        if let Some(c) = cid {
            if is_present {
                container_present.insert(c);
            }
            if let Some(b) = read_u8(devinst, &DEVPKEY_BLUETOOTH_BATTERY) {
                // Prefer live present battery values over phantom cached ones.
                if is_present || !container_battery.contains_key(&c) {
                    container_battery.insert(c, b);
                }
            }
        }

        if upper.starts_with("BTHENUM\\DEV_") || upper.starts_with("BTHLE\\DEV_") {
            let Some(mac) = extract_bt_mac(&upper) else { continue };
            let name = read_str(devinst, &DEVPKEY_Device_FriendlyName)
                .map(|n| normalize_hw_name(&n))
                .unwrap_or_else(|| format!("Bluetooth {}", &mac[8..].to_uppercase()));
            let tr = if upper.starts_with("BTHLE\\") {
                TransportKind::BluetoothLE
            } else {
                TransportKind::Bluetooth
            };
            let is_conn_prop = read_bool(devinst, &DEVPKEY_DEVICE_IS_CONNECTED);
            bt_nodes.insert(mac, (name, tr, cid, is_present, is_conn_prop));
        }
    }

    let mut out = Vec::new();
    for (mac, (name, transport, cid, node_present, is_conn_prop)) in bt_nodes {
        let id = format!("bt:{mac}");
        let live_batt = cid.and_then(|c| container_battery.get(&c).copied());
        let pct = live_batt;
        let is_connected = match is_conn_prop {
            Some(v) => v,
            None => node_present || cid.is_some_and(|c| container_present.contains(&c)),
        };
        let state = if is_connected {
            PowerState::Active
        } else {
            PowerState::Disconnected
        };
        let kind = infer_kind_from_name(&name);
        out.push(TelemetryReading {
            id,
            detected_name: name,
            kind,
            transport,
            battery_pct: pct,
            state,
            vid: None,
            pid: None,
        });
    }
    out
}
