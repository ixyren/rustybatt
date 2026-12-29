use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowRect, IsWindowVisible,
};

/// Returns `true` if a fullscreen game/video window is covering the monitor containing `dock_rect`.
/// Ignores desktop/shell classes (`Progman`, `WorkerW`, RustyFiles desktop cover `GPUI::Window`).
pub fn is_foreground_fullscreen_on_monitor(dock_rect: RECT) -> bool {
    unsafe {
        let fg: HWND = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() {
            return false;
        }
        let mut cls_buf = [0u16; 128];
        let n = GetClassNameW(fg, &mut cls_buf);
        if n > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..n as usize]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "RustyBattDockIslandClass"
                    | "RustyBattFlyoutClass"
                    | "RustyBattToastClass"
            ) {
                return false;
            }
        }

        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr).is_err() {
            return false;
        }

        let hmon = MonitorFromRect(&dock_rect, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }
        let mr = mi.rcMonitor;

        // Must cover entire monitor bounds (borderless fullscreen or exclusive fullscreen)
        let covers = wr.left <= mr.left + 1
            && wr.top <= mr.top + 1
            && wr.right >= mr.right - 1
            && wr.bottom >= mr.bottom - 1;
        if !covers {
            return false;
        }

        // Ignore RustyFiles desktop cover window (typically height == monitor - 1)
        let is_exact_cover = (wr.bottom - wr.top) == (mr.bottom - mr.top - 1);
        !is_exact_cover
    }
}
