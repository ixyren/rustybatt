use rb_core::ThemePalette;
use rb_icons::render_tray_hicon;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, WM_USER};

pub const WM_TRAY_CALLBACK: u32 = WM_USER + 110;
const TRAY_ICON_ID: u32 = 1;

pub struct TrayFallback {
    hwnd: HWND,
    added: bool,
    current_hicon: Option<HICON>,
}

impl TrayFallback {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            added: false,
            current_hicon: None,
        }
    }

    pub fn update(&mut self, lowest_pct: Option<u8>, tooltip: &str, theme: &ThemePalette) {
        let Some(hicon) = render_tray_hicon(lowest_pct, theme) else {
            return;
        };
        let mut tip_buf = [0u16; 128];
        for (i, c) in tooltip.encode_utf16().take(127).enumerate() {
            tip_buf[i] = c;
        }
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: hicon,
            szTip: tip_buf,
            ..Default::default()
        };
        unsafe {
            let cmd = if self.added { NIM_MODIFY } else { NIM_ADD };
            if Shell_NotifyIconW(cmd, &nid).as_bool() {
                self.added = true;
            }
            if let Some(old) = self.current_hicon.replace(hicon) {
                let _ = DestroyIcon(old);
            }
        }
    }
}

impl Drop for TrayFallback {
    fn drop(&mut self) {
        if self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_ICON_ID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
        if let Some(old) = self.current_hicon.take() {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
    }
}
