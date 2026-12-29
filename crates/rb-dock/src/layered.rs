use rb_icons::{BackdropImage, Canvas};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromPoint, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, SRCCOPY,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

struct CachedSurface {
    mem_dc: HDC,
    hbm: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Drop for CachedSurface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.old_obj);
            let _ = DeleteObject(self.hbm);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

thread_local! {
    static SURFACES: RefCell<HashMap<isize, CachedSurface>> = RefCell::new(HashMap::new());
}

/// Atomically updates position, size, and per-pixel premultiplied alpha bitmap of a layered window.
/// Reuses a cached per-HWND DIB section and converts RGBA -> BGRA directly into DIB memory (zero heap allocation).
pub fn present_layered_window(hwnd: HWND, x: i32, y: i32, canvas: &Canvas, global_alpha: f32) {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;
    if w <= 0 || h <= 0 {
        return;
    }

    let key = hwnd.0 as isize;
    let ga = global_alpha.clamp(0.0, 1.0);
    let ga_256 = (ga * 256.0).round() as u32;
    let src = canvas.pixmap.data();

    SURFACES.with(|cell| {
        let mut map = cell.borrow_mut();
        let needs_recreate = match map.get(&key) {
            Some(s) => s.w != w || s.h != h,
            None => true,
        };

        if needs_recreate {
            map.remove(&key);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            unsafe {
                let screen_dc = GetDC(None);
                let mem_dc = CreateCompatibleDC(screen_dc);
                let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
                let Ok(hbm) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                else {
                    let _ = DeleteDC(mem_dc);
                    ReleaseDC(None, screen_dc);
                    return;
                };
                ReleaseDC(None, screen_dc);
                if bits.is_null() {
                    let _ = DeleteObject(hbm);
                    let _ = DeleteDC(mem_dc);
                    return;
                }
                let old_obj = SelectObject(mem_dc, hbm);
                map.insert(
                    key,
                    CachedSurface {
                        mem_dc,
                        hbm,
                        old_obj,
                        bits: bits as *mut u8,
                        w,
                        h,
                    },
                );
            }
        }

        let Some(surf) = map.get(&key) else {
            return;
        };

        unsafe {
            let dst = std::slice::from_raw_parts_mut(surf.bits, src.len());
            if ga_256 >= 256 {
                for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = s[3];
                }
            } else {
                for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                    d[0] = ((s[2] as u32 * ga_256) >> 8) as u8;
                    d[1] = ((s[1] as u32 * ga_256) >> 8) as u8;
                    d[2] = ((s[0] as u32 * ga_256) >> 8) as u8;
                    d[3] = ((s[3] as u32 * ga_256) >> 8) as u8;
                }
            }

            let screen_dc = GetDC(None);
            let pt_dst = POINT { x, y };
            let sz = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };

            let _ = UpdateLayeredWindow(
                hwnd,
                screen_dc,
                Some(&pt_dst),
                Some(&sz),
                surf.mem_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );

            ReleaseDC(None, screen_dc);
        }
    });
}

/// Captures the live desktop pixels in screen rect `(x, y, w, h)` and precomputes a
/// frosted Gaussian-like backdrop image for optical HyperGlass refraction.
pub fn capture_screen_rect(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    frost: f32,
) -> Option<BackdropImage> {
    if w <= 2 || h <= 2 {
        return None;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbm) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return None;
        };
        if bits.is_null() {
            let _ = DeleteObject(hbm);
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return None;
        }
        let old_obj = SelectObject(mem_dc, hbm);
        let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, SRCCOPY).is_ok();
        let mut rgba = Vec::new();
        if ok {
            let src = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
            rgba = vec![0u8; src.len()];
            for (d, s) in rgba.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = 255;
            }
        }
        SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);

        if ok {
            Some(BackdropImage::from_rgba(x, y, w as u32, h as u32, rgba, frost))
        } else {
            None
        }
    }
}

pub fn get_window_dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { (dpi as f32 / 96.0).clamp(1.0, 2.5) }
}

/// Returns `(rcMonitor, rcWork)` for the monitor containing `(x, y)` (or primary monitor).
pub fn get_monitor_work_rect(x: i32, y: i32) -> (RECT, RECT) {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            (mi.rcMonitor, mi.rcWork)
        } else {
            let def = RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            };
            (def, def)
        }
    }
}
