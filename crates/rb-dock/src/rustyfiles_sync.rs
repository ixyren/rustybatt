use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetTopWindow, GetWindow, GetWindowLongW, GetWindowRect,
    IsWindowVisible, GWL_EXSTYLE, GW_HWNDNEXT, WS_EX_TOPMOST,
};

#[derive(Debug, Clone, Copy)]
pub struct DockGeometry {
    pub is_rustyfiles: bool,
    pub is_thin: bool,
    pub has_full_backdrop_bar: bool,
    pub band_rect: RECT,
    pub left_gap: Option<RECT>,
    pub right_gap: Option<RECT>,
    pub fallback_anchor_right_x: i32,
}

fn get_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

/// Detects RustyFiles's `rustyfiles.DockGap` and dock backdrop windows on the primary monitor.
/// Falls back cleanly to Explorer's `Shell_TrayWnd` if RustyFiles is not running.
pub fn find_rustyfiles_dock_geometry() -> Option<DockGeometry> {
    struct ScanState {
        gaps: Vec<RECT>,
        backdrops: Vec<RECT>,
        shell_tray: Option<RECT>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let st = &mut *(lparam.0 as *mut ScanState);
        let cls = get_class(hwnd);
        if cls == "rustyfiles.DockGap" && IsWindowVisible(hwnd).as_bool() {
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok() && r.right > r.left && r.bottom > r.top {
                st.gaps.push(r);
            }
        } else if (cls == "rustyfiles.DockBackdropGlass"
            || cls == "rustyfiles.DockBackdropLayered")
            && IsWindowVisible(hwnd).as_bool()
        {
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok() && r.right > r.left && r.bottom > r.top {
                st.backdrops.push(r);
            }
        } else if cls == "Shell_TrayWnd" {
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok() && r.right > r.left && r.bottom > r.top {
                st.shell_tray = Some(r);
            }
        }
        BOOL(1)
    }

    let mut st = ScanState {
        gaps: Vec::new(),
        backdrops: Vec::new(),
        shell_tray: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut st as *mut _ as isize));
    }

    // Prefer primary monitor band (left <= 0 && right >= 1000 && top >= 0)
    let primary_band = st
        .backdrops
        .iter()
        .copied()
        .find(|r| r.left <= 0 && r.right >= 800 && r.top >= 0)
        .or(st.shell_tray);

    if let Some(band) = primary_band {
        let is_rf_backdrop = st.backdrops.contains(&band);
        let (_, mon_work) = crate::layered::get_monitor_work_rect(band.left + 16, band.top + 16);
        let has_full_backdrop_bar = is_rf_backdrop
            && (band.right - band.left) >= (mon_work.right - mon_work.left) - 32;
        let mut band_gaps: Vec<RECT> = st
            .gaps
            .into_iter()
            .filter(|g| {
                g.left >= band.left - 8
                    && g.right <= band.right + 8
                    && (g.top - band.top).abs() <= 24
            })
            .collect();
        band_gaps.sort_by_key(|g| g.left);

        if !band_gaps.is_empty() {
            let left_gap = band_gaps.first().copied();
            let right_gap = if band_gaps.len() >= 2 {
                band_gaps.last().copied()
            } else {
                left_gap
            };
            let h = band.bottom - band.top;
            return Some(DockGeometry {
                is_rustyfiles: true,
                is_thin: h < 40,
                has_full_backdrop_bar,
                band_rect: band,
                left_gap,
                right_gap,
                fallback_anchor_right_x: band.right - 220,
            });
        }

        // Fallback if RustyFiles is running but DockGap wasn't visible yet
        let h = band.bottom - band.top;
        return Some(DockGeometry {
            is_rustyfiles: !st.backdrops.is_empty(),
            is_thin: h < 40,
            has_full_backdrop_bar,
            band_rect: band,
            left_gap: None,
            right_gap: None,
            fallback_anchor_right_x: band.right - 455,
        });
    }

    None
}

/// Computes exact `(x, y)` top-left position for `RustyBattDockIsland` matching the chosen `DockSlot`.
pub fn compute_dock_island_rect(
    geom: &DockGeometry,
    slot: rb_core::DockSlot,
    island_w: i32,
    island_h: i32,
) -> (i32, i32) {
    let gap_margin = 10;
    let x = match slot {
        rb_core::DockSlot::RightTray => {
            if let Some(rg) = geom.right_gap {
                // Anchor right next to the right system tray island (matches BatTray's exact spot!)
                rg.right - island_w - gap_margin
            } else {
                geom.fallback_anchor_right_x - island_w
            }
        }
        rb_core::DockSlot::LeftCenter => {
            if let Some(lg) = geom.left_gap {
                lg.right - island_w - gap_margin
            } else {
                geom.band_rect.left + 84
            }
        }
        rb_core::DockSlot::RightCenter => {
            if let Some(rg) = geom.right_gap {
                rg.left + gap_margin
            } else {
                geom.fallback_anchor_right_x - island_w
            }
        }
    };

    let band_h = geom.band_rect.bottom - geom.band_rect.top;
    let y = geom.band_rect.top + (band_h - island_h) / 2;
    (
        x.clamp(geom.band_rect.left + 4, geom.band_rect.right - island_w - 4),
        y,
    )
}

/// Walks the topmost band from the front down and returns `true` if any visible
/// RustyFiles dock backdrop or Explorer taskbar sits above `target` in Z-order.
pub fn is_window_behind_rustyfiles_dock(target: HWND) -> bool {
    unsafe {
        let mut h = match GetTopWindow(None) {
            Ok(w) if !w.0.is_null() => w,
            _ => return false,
        };
        while !h.0.is_null() {
            if h == target {
                return false;
            }
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TOPMOST.0) == 0 {
                // Left the topmost band without encountering target
                return true;
            }
            if IsWindowVisible(h).as_bool() {
                let cls = get_class(h);
                if cls == "rustyfiles.DockBackdropGlass"
                    || cls == "rustyfiles.DockBackdropLayered"
                    || cls == "Shell_TrayWnd"
                {
                    return true;
                }
            }
            match GetWindow(h, GW_HWNDNEXT) {
                Ok(next) => h = next,
                Err(_) => break,
            }
        }
    }
    false
}
