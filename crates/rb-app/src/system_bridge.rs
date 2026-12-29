use std::path::PathBuf;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_USER};

pub const AUMID: &str = "RustyBatt.WirelessBattery";
pub const WM_QUIT_CLEAN: u32 = WM_USER + 205;

pub fn ensure_aumid_registered(ico_path: Option<&PathBuf>) {
    unsafe {
        let subkey = format!(r"Software\Classes\AppUserModelId\{AUMID}");
        let sub_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            set_reg_sz(hkey, "DisplayName", "RustyBatt");
            if let Some(p) = ico_path {
                set_reg_sz(hkey, "IconUri", &p.to_string_lossy());
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

fn set_reg_sz(hkey: HKEY, name: &str, value: &str) {
    let nw: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let vw: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = unsafe {
        std::slice::from_raw_parts(vw.as_ptr() as *const u8, vw.len() * 2)
    };
    unsafe {
        let _ = RegSetValueExW(hkey, PCWSTR(nw.as_ptr()), 0, REG_SZ, Some(bytes));
    }
}

pub fn is_autostart_enabled() -> bool {
    use windows::Win32::System::Registry::{RegOpenKeyExW, RegQueryValueExW, KEY_READ};
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut size = 0u32;
        let ok = RegQueryValueExW(hkey, w!("RustyBatt"), None, None, None, Some(&mut size)).is_ok();
        let _ = RegCloseKey(hkey);
        ok
    }
}

pub fn set_autostart(enabled: bool) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            if enabled {
                if let Ok(exe) = std::env::current_exe() {
                    let cmd = format!("\"{}\"", exe.to_string_lossy());
                    set_reg_sz(hkey, "RustyBatt", &cmd);
                }
            } else {
                let _ = RegDeleteValueW(hkey, w!("RustyBatt"));
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

/// Sends a silent WinRT toast (`SetSuppressPopup(true)` + `<audio silent="true"/>`) so Windows
/// shows NOTHING while RustyFiles's `UserNotificationListener` detects and logs it in its Centre.
pub fn send_silent_rustyfiles_notification(device_name: &str, pct: u8, title_prefix: &str) {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let xml = format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{}</text><text>{} · {}%</text></binding></visual><audio silent="true"/></toast>"#,
        esc(title_prefix),
        esc(device_name),
        pct
    );

    let _ = (|| -> windows_core::Result<()> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        toast.SetSuppressPopup(true)?;
        let notifier =
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?;
        notifier.Show(&toast)?;
        Ok(())
    })();
}

pub fn run_uninstall() {
    // 1. Politely stop any running RustyBatt instance first so files are released cleanly.
    unsafe {
        if let Ok(existing) = FindWindowW(w!("RustyBattOwnerClass"), None) {
            if !existing.0.is_null() {
                let _ = PostMessageW(existing, WM_QUIT_CLEAN, WPARAM(0), LPARAM(0));
                for _ in 0..30 {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    match FindWindowW(w!("RustyBattOwnerClass"), None) {
                        Ok(h) if !h.0.is_null() => continue,
                        _ => break,
                    }
                }
            }
        }
    }

    // 2. Remove registry entries written by RustyBatt / RustyBatt-Setup.
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(hkey, w!("RustyBatt"));
            let _ = RegCloseKey(hkey);
        }

        let _ = RegDeleteTreeW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RustyBatt"),
        );
        let aumid_key = format!(r"Software\Classes\AppUserModelId\{AUMID}");
        let aw: Vec<u16> = aumid_key.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(aw.as_ptr()));
    }

    // 3. Only remove the standalone Start Menu shortcut & %LOCALAPPDATA%\RustyBatt folder when
    //    we were installed by RustyBatt-Setup. When installed by RustyFiles Add-ons, RustyFiles
    //    manages its own shortcut and version folder directly (no cmd.exe spawned!).
    let standalone_install_dir = std::env::var("LOCALAPPDATA")
        .ok()
        .map(|l| PathBuf::from(l).join("RustyBatt"));
    let running_from_standalone = standalone_install_dir.as_ref().is_some_and(|dir| {
        std::env::current_exe()
            .ok()
            .is_some_and(|exe| exe.starts_with(dir))
    });

    if running_from_standalone {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let lnk = PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("RustyBatt.lnk");
            let _ = std::fs::remove_file(lnk);
        }

        if let Some(install_dir) = standalone_install_dir {
            let cmd = format!(
                "ping 127.0.0.1 -n 2 >nul & rmdir /s /q \"{}\"",
                install_dir.to_string_lossy()
            );
            let _ = std::process::Command::new("cmd.exe")
                .args(["/C", &cmd])
                .spawn();
        }
    }
}
