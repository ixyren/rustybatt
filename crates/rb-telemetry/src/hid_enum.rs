use rb_core::hw_db::is_ignored_wired_vid_pid;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature, HidD_GetHidGuid,
    HidD_GetManufacturerString, HidD_GetPreparsedData, HidD_GetProductString, HidD_SetFeature,
    HidD_SetNumInputBuffers, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};

#[derive(Debug, Clone)]
pub struct HidDeviceInfo {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
    pub product: Option<String>,
    pub manufacturer: Option<String>,
}

impl HidDeviceInfo {
    /// Returns the cleanest real hardware descriptor available (preferring non-generic product,
    /// or combining manufacturer + product when product is generic).
    pub fn best_hw_name(&self) -> Option<String> {
        let prod = self
            .product
            .as_deref()
            .map(rb_core::hw_db::normalize_hw_name)
            .filter(|s| !s.is_empty());
        if let Some(ref p) = prod {
            if !rb_core::hw_db::is_generic_name(p) {
                return Some(p.clone());
            }
        }
        let mfg = self
            .manufacturer
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !rb_core::hw_db::is_generic_name(s));
        match (mfg, prod) {
            (Some(m), Some(p)) if !p.to_lowercase().contains(&m.to_lowercase()) => {
                let m_clean = rb_core::hw_db::normalize_hw_name(m);
                if !rb_core::hw_db::is_generic_name(&m_clean) {
                    Some(format!("{m_clean} {p}"))
                } else {
                    Some(p)
                }
            }
            (Some(m), _) => {
                let m_clean = rb_core::hw_db::normalize_hw_name(m);
                if !m_clean.is_empty() && !rb_core::hw_db::is_generic_name(&m_clean) {
                    Some(m_clean)
                } else {
                    None
                }
            }
            (None, Some(p)) => Some(p),
            (None, None) => None,
        }
    }
}

pub fn enumerate_hid_devices() -> Vec<HidDeviceInfo> {
    let mut out = Vec::new();
    unsafe {
        let hid_guid = HidD_GetHidGuid();
        let dev_info = match SetupDiGetClassDevsW(
            Some(&hid_guid),
            None,
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) {
            Ok(h) if !h.is_invalid() => h,
            _ => return out,
        };

        let mut index = 0u32;
        loop {
            let mut iface_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(dev_info, None, &hid_guid, index, &mut iface_data)
                .is_err()
            {
                break;
            }
            index += 1;

            let mut required_size = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                None,
                0,
                Some(&mut required_size),
                None,
            );
            if required_size == 0 || required_size > 4096 {
                continue;
            }

            let mut buf = vec![0u8; required_size as usize];
            let detail_ptr = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail_ptr).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;

            if SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                Some(detail_ptr),
                required_size,
                None,
                None,
            )
            .is_err()
            {
                continue;
            }

            let path_ptr = &(*detail_ptr).DevicePath as *const u16;
            let mut len = 0usize;
            while *path_ptr.add(len) != 0 {
                len += 1;
            }
            let path = OsString::from_wide(std::slice::from_raw_parts(path_ptr, len))
                .to_string_lossy()
                .to_string();

            let Some((vid, pid)) = parse_vid_pid_from_path(&path) else {
                continue;
            };
            if is_ignored_wired_vid_pid(vid, pid) {
                continue;
            }

            let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            let handle = match CreateFileW(
                PCWSTR(wide.as_ptr()),
                0, // metadata-only open first! never blocks or stalls
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            ) {
                Ok(h) if h != INVALID_HANDLE_VALUE => h,
                _ => continue,
            };

            let mut attrs = HIDD_ATTRIBUTES {
                Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
                ..Default::default()
            };
            let _ = HidD_GetAttributes(handle, &mut attrs);

            let mut preparsed = PHIDP_PREPARSED_DATA::default();
            let (mut usage_page, mut usage, mut input_len, mut output_len, mut feature_len) =
                (0u16, 0u16, 0u16, 0u16, 0u16);
            if HidD_GetPreparsedData(handle, &mut preparsed).as_bool() {
                let mut caps = HIDP_CAPS::default();
                if HidP_GetCaps(preparsed, &mut caps).is_ok() {
                    usage_page = caps.UsagePage;
                    usage = caps.Usage;
                    input_len = caps.InputReportByteLength;
                    output_len = caps.OutputReportByteLength;
                    feature_len = caps.FeatureReportByteLength;
                }
                let _ = HidD_FreePreparsedData(preparsed);
            }

            let mut prod_buf = [0u16; 128];
            let product = if HidD_GetProductString(
                handle,
                prod_buf.as_mut_ptr() as *mut _,
                (prod_buf.len() * 2) as u32,
            )
            .as_bool()
            {
                let nul = prod_buf.iter().position(|&c| c == 0).unwrap_or(prod_buf.len());
                let s = String::from_utf16_lossy(&prod_buf[..nul]).trim().to_string();
                if s.is_empty() { None } else { Some(s) }
            } else {
                None
            };

            let mut mfg_buf = [0u16; 128];
            let manufacturer = if HidD_GetManufacturerString(
                handle,
                mfg_buf.as_mut_ptr() as *mut _,
                (mfg_buf.len() * 2) as u32,
            )
            .as_bool()
            {
                let nul = mfg_buf.iter().position(|&c| c == 0).unwrap_or(mfg_buf.len());
                let s = String::from_utf16_lossy(&mfg_buf[..nul]).trim().to_string();
                if s.is_empty() { None } else { Some(s) }
            } else {
                None
            };

            let _ = CloseHandle(handle);

            out.push(HidDeviceInfo {
                path,
                vid: if attrs.VendorID != 0 { attrs.VendorID } else { vid },
                pid: if attrs.ProductID != 0 { attrs.ProductID } else { pid },
                usage_page,
                usage,
                input_len,
                output_len,
                feature_len,
                product,
                manufacturer,
            });
        }

        let _ = SetupDiDestroyDeviceInfoList(dev_info);
    }
    out
}

pub fn parse_vid_pid_from_path(s: &str) -> Option<(u16, u16)> {
    let lower = s.to_lowercase();
    let v_idx = lower.find("vid_")?;
    let p_idx = lower.find("pid_")?;
    let vid = u16::from_str_radix(lower.get(v_idx + 4..v_idx + 8)?, 16).ok()?;
    let pid = u16::from_str_radix(lower.get(p_idx + 4..p_idx + 8)?, 16).ok()?;
    Some((vid, pid))
}

/// Opens a HID interface for non-blocking overlapped R/W with strict timeout.
pub fn hid_exchange(path: &str, request: &[u8], resp_len: usize, timeout_ms: u32) -> Option<Vec<u8>> {
    const GENERIC_READ_ACCESS: u32 = 0x8000_0000;
    const GENERIC_WRITE_ACCESS: u32 = 0x4000_0000;

    unsafe {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let handle: HANDLE = CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ_ACCESS | GENERIC_WRITE_ACCESS,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            None,
        )
        .ok()?;
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }

        let _ = HidD_SetNumInputBuffers(handle, 32);

        // Post the overlapped ReadFile BEFORE WriteFile so fast 1000 Hz USB dongle replies
        // arriving during WriteFile are never missed.
        let ev_r = match CreateEventW(None, true, false, None) {
            Ok(e) => e,
            Err(_) => {
                let _ = CloseHandle(handle);
                return None;
            }
        };
        let mut ov_r = OVERLAPPED {
            hEvent: ev_r,
            ..Default::default()
        };
        let mut buf = vec![0u8; resp_len];
        let mut read = 0u32;
        let rr = ReadFile(handle, Some(&mut buf), Some(&mut read), Some(&mut ov_r));

        let ev_w = match CreateEventW(None, true, false, None) {
            Ok(e) => e,
            Err(_) => {
                let _ = CancelIo(handle);
                let _ = CloseHandle(ev_r);
                let _ = CloseHandle(handle);
                return None;
            }
        };
        let mut ov_w = OVERLAPPED {
            hEvent: ev_w,
            ..Default::default()
        };
        let mut written = 0u32;
        let wr = WriteFile(handle, Some(request), Some(&mut written), Some(&mut ov_w));
        if wr.is_err() {
            if WaitForSingleObject(ev_w, timeout_ms) != WAIT_OBJECT_0 {
                let _ = CancelIo(handle);
                let _ = CloseHandle(ev_w);
                let _ = CloseHandle(ev_r);
                let _ = CloseHandle(handle);
                return None;
            }
            if GetOverlappedResult(handle, &ov_w, &mut written, false).is_err() {
                let _ = CancelIo(handle);
                let _ = CloseHandle(ev_w);
                let _ = CloseHandle(ev_r);
                let _ = CloseHandle(handle);
                return None;
            }
        }
        let _ = CloseHandle(ev_w);

        let ok = if rr.is_ok() {
            true
        } else if WaitForSingleObject(ev_r, timeout_ms) == WAIT_OBJECT_0 {
            GetOverlappedResult(handle, &ov_r, &mut read, false).is_ok()
        } else {
            let _ = CancelIo(handle);
            false
        };
        let _ = CloseHandle(ev_r);
        let _ = CloseHandle(handle);

        if ok && read > 0 {
            buf.truncate(read as usize);
            Some(buf)
        } else {
            None
        }
    }
}

/// Reads a single non-blocking overlapped HID Input Report (used by DualSense / DualShock 4).
pub fn hid_read_once(path: &str, resp_len: usize, timeout_ms: u32) -> Option<Vec<u8>> {
    const GENERIC_READ_ACCESS: u32 = 0x8000_0000;
    unsafe {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let handle: HANDLE = CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ_ACCESS,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            None,
        )
        .ok()?;
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let _ = HidD_SetNumInputBuffers(handle, 16);
        let ev_r = match CreateEventW(None, true, false, None) {
            Ok(e) => e,
            Err(_) => {
                let _ = CloseHandle(handle);
                return None;
            }
        };
        let mut ov_r = OVERLAPPED {
            hEvent: ev_r,
            ..Default::default()
        };
        let mut buf = vec![0u8; resp_len];
        let mut read = 0u32;
        let rr = ReadFile(handle, Some(&mut buf), Some(&mut read), Some(&mut ov_r));
        let ok = if rr.is_ok() {
            true
        } else if WaitForSingleObject(ev_r, timeout_ms) == WAIT_OBJECT_0 {
            GetOverlappedResult(handle, &ov_r, &mut read, false).is_ok()
        } else {
            let _ = CancelIo(handle);
            false
        };
        let _ = CloseHandle(ev_r);
        let _ = CloseHandle(handle);
        if ok && read > 0 {
            buf.truncate(read as usize);
            Some(buf)
        } else {
            None
        }
    }
}

/// Sends a HID Feature Report, sleeps briefly, and reads back the Feature Report reply (used by Razer).
pub fn hid_feature_exchange(path: &str, request: &[u8], wait_ms: u64) -> Option<Vec<u8>> {
    const GENERIC_READ_ACCESS: u32 = 0x8000_0000;
    const GENERIC_WRITE_ACCESS: u32 = 0x4000_0000;
    unsafe {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let handle: HANDLE = CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ_ACCESS | GENERIC_WRITE_ACCESS,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()?;
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let buf = request.to_vec();
        let ok_set = HidD_SetFeature(handle, buf.as_ptr() as *const _, buf.len() as u32).as_bool();
        if !ok_set {
            let _ = CloseHandle(handle);
            return None;
        }
        if wait_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(wait_ms));
        }
        let mut resp = vec![0u8; request.len()];
        resp[0] = request[0];
        let ok_get =
            HidD_GetFeature(handle, resp.as_mut_ptr() as *mut _, resp.len() as u32).as_bool();
        let _ = CloseHandle(handle);
        if ok_get { Some(resp) } else { None }
    }
}
