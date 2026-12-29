pub mod fullscreen;
pub mod glass_engine;
pub mod island;
pub mod layered;
pub mod rustyfiles_sync;
pub mod tray_fallback;

pub use fullscreen::is_foreground_fullscreen_on_monitor;
pub use glass_engine::{
    acquire_live_glass_frame, is_gpu_compositor_available, present_window,
    refresh_live_glass_windows, window_ex_style_for_compositor, GlassRenderSpec, GlassSurfaceKind,
};
pub use island::{DockIsland, WM_ISLAND_LEFT_CLICK, WM_ISLAND_RIGHT_CLICK};
pub use layered::{
    capture_screen_rect, get_monitor_work_rect, get_window_dpi_scale, present_layered_window,
};
pub use rustyfiles_sync::{
    compute_dock_island_rect, find_rustyfiles_dock_geometry, is_window_behind_rustyfiles_dock,
    DockGeometry,
};
pub use tray_fallback::{TrayFallback, WM_TRAY_CALLBACK};
