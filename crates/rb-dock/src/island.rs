use crate::glass_engine::{
    is_gpu_compositor_available, present_window, window_ex_style_for_compositor, GlassRenderSpec,
    GlassSurfaceKind,
};
use crate::rustyfiles_sync::{compute_dock_island_rect, DockGeometry};
use rb_core::{DockSlot, ThemePalette, TrayStyle, WirelessDevice};
use rb_icons::render_dock_island;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetWindowRect, LoadCursorW, PostMessageW, RegisterClassW,
    SetWindowDisplayAffinity, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST,
    IDC_HAND, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SW_HIDE,
    SW_SHOWNOACTIVATE, WINDOW_DISPLAY_AFFINITY, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WM_USER,
    WNDCLASSW, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

pub const WM_ISLAND_LEFT_CLICK: u32 = WM_USER + 101;
pub const WM_ISLAND_RIGHT_CLICK: u32 = WM_USER + 102;
pub const WM_ISLAND_HOVER_CHANGED: u32 = WM_USER + 103;

static OWNER_HWND: AtomicIsize = AtomicIsize::new(0);
static ISLAND_HOVERED: AtomicBool = AtomicBool::new(false);
static TRACK_ACTIVE: AtomicU32 = AtomicU32::new(0);

pub struct DockIsland {
    pub hwnd: HWND,
    pub last_rect: RECT,
    visible: bool,
    excluded_from_capture: bool,
}

impl DockIsland {
    pub fn create(owner_hwnd: HWND) -> anyhow::Result<Self> {
        OWNER_HWND.store(owner_hwnd.0 as isize, Ordering::Relaxed);
        unsafe {
            let hinst = GetModuleHandleW(None)?;
            let class_name = w!("RustyBattDockIslandClass");
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(island_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_HAND)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | window_ex_style_for_compositor(),
                class_name,
                PCWSTR::null(),
                WS_POPUP | WS_CLIPSIBLINGS,
                0,
                0,
                120,
                48,
                None,
                None,
                hinst,
                None,
            )?;

            Ok(Self {
                hwnd,
                last_rect: RECT::default(),
                visible: false,
                excluded_from_capture: false,
            })
        }
    }

    pub fn is_hovered(&self) -> bool {
        ISLAND_HOVERED.load(Ordering::Relaxed)
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn ensure_above_dock(&self) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    pub fn set_visible(&mut self, show: bool) {
        if self.visible == show {
            return;
        }
        self.visible = show;
        unsafe {
            let _ = ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        if show {
            self.ensure_above_dock();
        }
    }

    pub fn set_exclude_from_capture(&mut self, exclude: bool) {
        if self.excluded_from_capture == exclude {
            return;
        }
        self.excluded_from_capture = exclude;
        unsafe {
            let affinity = if exclude {
                WINDOW_DISPLAY_AFFINITY(0x11) // WDA_EXCLUDEFROMCAPTURE
            } else {
                WINDOW_DISPLAY_AFFINITY(0)
            };
            let _ = SetWindowDisplayAffinity(self.hwnd, affinity);
        }
    }

    pub fn update_visual(
        &mut self,
        devices: &[&WirelessDevice],
        style: TrayStyle,
        slot: DockSlot,
        theme: &ThemePalette,
        geom: &DockGeometry,
        dpi_scale: f32,
        flyout_open: bool,
    ) {
        let band_h = (geom.band_rect.bottom - geom.band_rect.top).clamp(30, 64) as u32;
        // On RustyFiles's full-width DockBackdropGlass bar, sit seamlessly directly on top
        // of RustyFiles's own real HyperGlass bar instead of drawing a second double-rimmed pill!
        let embedded_on_bar = geom.has_full_backdrop_bar;
        let gpu_glass = !embedded_on_bar && theme.is_glass && is_gpu_compositor_available();
        let transparent_host = embedded_on_bar || gpu_glass;
        self.set_exclude_from_capture(gpu_glass);

        let canvas_h = if embedded_on_bar {
            band_h
        } else {
            (band_h.saturating_sub(6)).max(30)
        };
        let canvas = render_dock_island(
            devices,
            style,
            theme,
            canvas_h,
            dpi_scale,
            flyout_open,
            self.is_hovered(),
            transparent_host,
        );
        let w = canvas.width() as i32;
        let h = canvas.height() as i32;
        let (x, y) = compute_dock_island_rect(geom, slot, w, h);

        let glass_spec = if gpu_glass {
            let radius = (h as f32 * 0.5).min(theme.glass.dock_corner_radius * dpi_scale);
            Some(GlassRenderSpec {
                card_rect: (0.0, 0.0, w as f32, h as f32),
                corner_radius_px: radius,
                dpi_scale,
                tint_rgb: [
                    theme.window.r as f32 / 255.0,
                    theme.window.g as f32 / 255.0,
                    theme.window.b as f32 / 255.0,
                ],
                params: theme.glass,
                kind: GlassSurfaceKind::DockIsland,
                embedded_in_dock_bar: geom.is_rustyfiles,
            })
        } else {
            None
        };

        present_window(self.hwnd, x, y, &canvas, 1.0, glass_spec.as_ref());
        self.last_rect = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        if self.visible {
            self.ensure_above_dock();
        }
    }

    pub fn current_rect(&self) -> RECT {
        let mut r = RECT::default();
        unsafe {
            if GetWindowRect(self.hwnd, &mut r).is_ok() && r.right > r.left {
                return r;
            }
        }
        self.last_rect
    }
}

unsafe extern "system" fn island_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_LBUTTONUP => {
            let owner = OWNER_HWND.load(Ordering::Relaxed);
            if owner != 0 {
                let _ = PostMessageW(HWND(owner as *mut _), WM_ISLAND_LEFT_CLICK, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let owner = OWNER_HWND.load(Ordering::Relaxed);
            if owner != 0 {
                let _ = PostMessageW(HWND(owner as *mut _), WM_ISLAND_RIGHT_CLICK, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !ISLAND_HOVERED.swap(true, Ordering::Relaxed) {
                let owner = OWNER_HWND.load(Ordering::Relaxed);
                if owner != 0 {
                    let _ = PostMessageW(
                        HWND(owner as *mut _),
                        WM_ISLAND_HOVER_CHANGED,
                        WPARAM(1),
                        LPARAM(0),
                    );
                }
            }
            if TRACK_ACTIVE.swap(1, Ordering::Relaxed) == 0 {
                use windows::Win32::UI::Input::KeyboardAndMouse::{
                    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
                };
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            TRACK_ACTIVE.store(0, Ordering::Relaxed);
            if ISLAND_HOVERED.swap(false, Ordering::Relaxed) {
                let owner = OWNER_HWND.load(Ordering::Relaxed);
                if owner != 0 {
                    let _ = PostMessageW(
                        HWND(owner as *mut _),
                        WM_ISLAND_HOVER_CHANGED,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
