use rb_core::{
    AppConfig, ColorRgba, FlyoutAnim, PowerState, SoundPack, ThemeMode, ThemePalette,
    WirelessDevice,
};
use rb_dock::{
    get_monitor_work_rect, get_window_dpi_scale, is_gpu_compositor_available, present_window,
    window_ex_style_for_compositor, GlassRenderSpec, GlassSurfaceKind,
};
use rb_icons::{draw_device_icon_masked, draw_icon, draw_icon_masked, Canvas, IconKind, RectF};
use std::collections::HashMap;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetWindowRect, LoadCursorW, PostMessageW, RegisterClassW,
    SetForegroundWindow, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, HTCLIENT,
    HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE,
    SW_SHOW, WA_INACTIVE, WINDOW_DISPLAY_AFFINITY, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_USER,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_FLYOUT_INPUT: u32 = WM_USER + 140;
pub const INPUT_CLICK: usize = 1;
pub const INPUT_MOUSEMOVE: usize = 2;
pub const INPUT_WHEEL: usize = 3;
pub const INPUT_DEACTIVATE: usize = 4;
pub const INPUT_CHAR: usize = 5;
pub const INPUT_KEYDOWN: usize = 6;
pub const INPUT_MOUSEDOWN: usize = 7;
pub const INPUT_CAPTURE_LOST: usize = 8;

const SHADOW_PAD: f32 = 16.0;
const BASE_W: f32 = 384.0;
const HEADER_H: f32 = 48.0;
const CARD_COLLAPSED_H: f32 = 62.0;
const CARD_DRAWER_EXTRA_H: f32 = 82.0;
const CARD_GAP: f32 = 6.0;
const PAD_V: f32 = 10.0;
const MAX_VISIBLE_CARDS: usize = 6;
const SETTINGS_H: f32 = 422.0;
const SETTINGS_GLASS_EXTRA_H: f32 = 173.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlyoutView {
    Devices,
    Settings,
}

#[derive(Debug, Clone)]
pub enum HitAction {
    Refresh,
    OpenSettings,
    BackToDevices,
    QuitApp,
    ToggleCard(String),
    StartRename(String),
    SaveRename(String),
    ResetRename(String),
    ToggleDockVisibility(String),
    DeleteDisconnected(String),
    CycleTheme,
    SyncGlassFromRustyFiles,
    CycleTrayStyle,
    CycleDockSlot,
    CycleToastCorner,
    CycleToastAnim,
    CycleFlyoutAnim,
    CyclePollInterval,
    CycleSoundPack,
    PreviewSoundLow,
    PreviewSoundCritical,
    PreviewSoundFull,
    ToggleQuietInGames,
    ToggleAutostart,
    TestAlert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassSlider {
    Frost,
    Refraction,
    Tint,
    Saturation,
    Surface,
}

impl GlassSlider {
    pub fn max_pct(self) -> u8 {
        match self {
            GlassSlider::Saturation => 150,
            _ => 100,
        }
    }
}

struct SliderZone {
    rect: RectF,
    track_x0: f32,
    track_x1: f32,
    slider: GlassSlider,
}

struct HitZone {
    rect: RectF,
    action: HitAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlyoutPhase {
    Hidden,
    Opening,
    Open,
    Closing,
}

pub struct FlyoutWindow {
    pub hwnd: HWND,
    pub phase: FlyoutPhase,
    pub view: FlyoutView,
    phase_t: f32,
    tab_t: f32, // 0.0 = Devices, 1.0 = Settings
    current_viewport_h: f32,
    scroll_y: f32,
    expanded_id: Option<String>,
    expand_map: HashMap<String, f32>,
    removing_map: HashMap<String, f32>,
    pub editing_id: Option<String>,
    pub edit_buf: String,
    hover_pt: Option<(f32, f32)>,
    pressed_pt: Option<(f32, f32)>,
    last_hover_idx: Option<usize>,
    hits: Vec<HitZone>,
    sliders: Vec<SliderZone>,
    dragging_slider: Option<(GlassSlider, f32, f32)>,
    last_frame: Instant,
    anchor_rect: RECT,
    last_close_ms: u64,
    excluded_from_capture: bool,
}

static FLYOUT_OWNER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

impl FlyoutWindow {
    pub fn create(owner_hwnd: HWND) -> anyhow::Result<Self> {
        FLYOUT_OWNER.store(owner_hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
        unsafe {
            let hinst = GetModuleHandleW(None)?;
            let class_name = w!("RustyBattFlyoutClass");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(flyout_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | window_ex_style_for_compositor(),
                class_name,
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                400,
                400,
                None,
                None,
                hinst,
                None,
            )?;

            Ok(Self {
                hwnd,
                phase: FlyoutPhase::Hidden,
                view: FlyoutView::Devices,
                phase_t: 0.0,
                tab_t: 0.0,
                current_viewport_h: 260.0,
                scroll_y: 0.0,
                expanded_id: None,
                expand_map: HashMap::new(),
                removing_map: HashMap::new(),
                editing_id: None,
                edit_buf: String::new(),
                hover_pt: None,
                pressed_pt: None,
                last_hover_idx: None,
                hits: Vec::new(),
                sliders: Vec::new(),
                dragging_slider: None,
                last_frame: Instant::now(),
                anchor_rect: RECT::default(),
                last_close_ms: 0,
                excluded_from_capture: false,
            })
        }
    }

    pub fn is_open_or_opening(&self) -> bool {
        matches!(self.phase, FlyoutPhase::Opening | FlyoutPhase::Open)
    }

    pub fn closed_just_now(&self) -> bool {
        rb_telemetry::wake_monitor::monotonic_ms().saturating_sub(self.last_close_ms) < 220
    }

    pub fn ensure_on_top(&self) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn set_exclude_from_capture(&mut self, exclude: bool) {
        if self.excluded_from_capture == exclude {
            return;
        }
        self.excluded_from_capture = exclude;
        unsafe {
            let aff = if exclude {
                WINDOW_DISPLAY_AFFINITY(0x11)
            } else {
                WINDOW_DISPLAY_AFFINITY(0)
            };
            let _ = SetWindowDisplayAffinity(self.hwnd, aff);
        }
    }

    pub fn open(
        &mut self,
        initial_view: FlyoutView,
        anchor_rect: RECT,
        devices: &[WirelessDevice],
        cfg: &AppConfig,
        theme: &ThemePalette,
        autostart: bool,
    ) {
        self.anchor_rect = anchor_rect;
        self.view = initial_view;
        self.tab_t = if initial_view == FlyoutView::Settings { 1.0 } else { 0.0 };
        self.editing_id = None;
        self.edit_buf.clear();
        self.phase = FlyoutPhase::Opening;
        self.phase_t = 0.0;
        self.last_frame = Instant::now();
        self.current_viewport_h = self.target_viewport_h(devices, cfg);

        self.set_exclude_from_capture(theme.is_glass && is_gpu_compositor_available());
        self.render(devices, cfg, theme, autostart);
        self.ensure_on_top();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn close(&mut self) {
        if matches!(self.phase, FlyoutPhase::Opening | FlyoutPhase::Open) {
            self.phase = FlyoutPhase::Closing;
            self.phase_t = 0.0;
            self.editing_id = None;
            self.last_frame = Instant::now();
            self.last_close_ms = rb_telemetry::wake_monitor::monotonic_ms();
        }
    }

    pub fn start_remove_animation(&mut self, id: &str) {
        self.removing_map.insert(id.to_string(), 0.0);
        if self.expanded_id.as_deref() == Some(id) {
            self.expanded_id = None;
        }
        self.last_frame = Instant::now();
    }

    pub fn set_view(&mut self, view: FlyoutView) {
        self.view = view;
        self.editing_id = None;
        self.last_frame = Instant::now();
    }

    pub fn toggle_expand(&mut self, id: &str) {
        if self.expanded_id.as_deref() == Some(id) {
            self.expanded_id = None;
        } else {
            self.expanded_id = Some(id.to_string());
        }
        self.last_frame = Instant::now();
    }

    /// Updates cursor hover position; returns `true` only when the hovered control changed.
    pub fn set_hover(&mut self, x: f32, y: f32) -> bool {
        self.hover_pt = Some((x, y));
        let idx = self.hits.iter().rposition(|z| z.rect.contains(x, y));
        if idx != self.last_hover_idx {
            self.last_hover_idx = idx;
            true
        } else {
            false
        }
    }

    pub fn set_pressed(&mut self, pt: Option<(f32, f32)>) {
        self.pressed_pt = pt;
    }

    fn is_pressed(&self, r: RectF) -> bool {
        self.pressed_pt.map(|(x, y)| r.contains(x, y)).unwrap_or(false)
    }

    pub fn on_wheel(&mut self, delta: i16, devices: &[WirelessDevice]) {
        if self.view != FlyoutView::Devices || devices.len() <= MAX_VISIBLE_CARDS {
            self.scroll_y = 0.0;
            return;
        }
        let max_scroll = self.max_devices_scroll(devices);
        let step = 42.0;
        self.scroll_y = (self.scroll_y - (delta as f32 / 120.0) * step).clamp(0.0, max_scroll);
    }

    pub fn is_dragging_slider(&self) -> bool {
        self.dragging_slider.is_some()
    }

    pub fn start_slider_drag(&mut self, x: f32, y: f32) -> Option<(GlassSlider, u8)> {
        for z in &self.sliders {
            if z.rect.contains(x, y) {
                self.dragging_slider = Some((z.slider, z.track_x0, z.track_x1));
                unsafe {
                    let _ = SetCapture(self.hwnd);
                }
                return Some((z.slider, slider_value_from_x(x, z.track_x0, z.track_x1, z.slider.max_pct())));
            }
        }
        None
    }

    pub fn update_slider_drag(&self, x: f32) -> Option<(GlassSlider, u8)> {
        let (slider, x0, x1) = self.dragging_slider?;
        Some((slider, slider_value_from_x(x, x0, x1, slider.max_pct())))
    }

    pub fn end_slider_drag(&mut self) -> bool {
        if self.dragging_slider.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
            true
        } else {
            false
        }
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<HitAction> {
        for z in self.hits.iter().rev() {
            if z.rect.contains(x, y) {
                return Some(z.action.clone());
            }
        }
        None
    }

    pub fn update_anchor(&mut self, anchor: RECT) {
        self.anchor_rect = anchor;
    }

    /// Computes exact natural logical height of the `Dispositivos` list (uncapped).
    fn devices_content_height(&self, devices: &[WirelessDevice]) -> f32 {
        if devices.is_empty() {
            return 84.0;
        }
        let mut h = PAD_V * 2.0;
        for (i, d) in devices.iter().enumerate() {
            let exp = self.expand_map.get(&d.id).copied().unwrap_or(0.0);
            let rem = self.removing_map.get(&d.id).copied().unwrap_or(0.0);
            let card_h = (CARD_COLLAPSED_H + CARD_DRAWER_EXTRA_H * exp) * (1.0 - rem);
            h += card_h;
            if i + 1 < devices.len() {
                h += CARD_GAP * (1.0 - rem);
            }
        }
        h
    }

    /// Exact logical height of the first 6 devices (caps viewport at 6, scrolling 7+).
    fn six_cards_cap_height(&self, devices: &[WirelessDevice]) -> f32 {
        let count = devices.len().min(MAX_VISIBLE_CARDS);
        let mut h = PAD_V * 2.0;
        for i in 0..count {
            let exp = self.expand_map.get(&devices[i].id).copied().unwrap_or(0.0);
            h += CARD_COLLAPSED_H + CARD_DRAWER_EXTRA_H * exp;
            if i + 1 < count {
                h += CARD_GAP;
            }
        }
        h
    }

    fn max_devices_scroll(&self, devices: &[WirelessDevice]) -> f32 {
        if devices.len() <= MAX_VISIBLE_CARDS {
            return 0.0;
        }
        (self.devices_content_height(devices) - self.six_cards_cap_height(devices)).max(0.0)
    }

    fn target_viewport_h(&self, devices: &[WirelessDevice], cfg: &AppConfig) -> f32 {
        if self.view == FlyoutView::Settings {
            SETTINGS_H
                + if cfg.theme_mode == ThemeMode::HyperGlass {
                    SETTINGS_GLASS_EXTRA_H
                } else {
                    0.0
                }
        } else if devices.len() >= 7 {
            self.six_cards_cap_height(devices)
        } else {
            self.devices_content_height(devices)
        }
    }

    /// Advances all smooth animations (open/close, tab slide, height lerp, accordions, removals).
    /// Returns `(still_animating, finished_removing_ids)`.
    pub fn tick(
        &mut self,
        devices: &[WirelessDevice],
        cfg: &AppConfig,
        theme: &ThemePalette,
        autostart: bool,
    ) -> (bool, Vec<String>) {
        if self.phase == FlyoutPhase::Hidden {
            return (false, Vec::new());
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = now;
        let mut animating = false;

        // Open / close phase
        match self.phase {
            FlyoutPhase::Opening => {
                let dur = match cfg.flyout_anim {
                    FlyoutAnim::Spring => 0.23,
                    FlyoutAnim::Slide => 0.25,
                    FlyoutAnim::Scale => 0.20,
                };
                self.phase_t += dt / dur;
                if self.phase_t >= 1.0 {
                    self.phase_t = 1.0;
                    self.phase = FlyoutPhase::Open;
                } else {
                    animating = true;
                }
            }
            FlyoutPhase::Closing => {
                self.phase_t += dt / 0.15;
                if self.phase_t >= 1.0 {
                    self.phase = FlyoutPhase::Hidden;
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_HIDE);
                    }
                    return (false, Vec::new());
                } else {
                    animating = true;
                }
            }
            FlyoutPhase::Open => {}
            FlyoutPhase::Hidden => return (false, Vec::new()),
        }

        // Tab slide lerp (Dispositivos <-> Ajustes)
        let target_tab = if self.view == FlyoutView::Settings { 1.0 } else { 0.0 };
        if (self.tab_t - target_tab).abs() > 0.002 {
            let speed = 1.0 - (-16.0 * dt).exp();
            self.tab_t += (target_tab - self.tab_t) * speed;
            animating = true;
        } else {
            self.tab_t = target_tab;
        }

        // Accordion expand/collapse lerp per device
        for d in devices {
            let target = if self.expanded_id.as_deref() == Some(d.id.as_str()) {
                1.0
            } else {
                0.0
            };
            let cur = self.expand_map.entry(d.id.clone()).or_insert(0.0);
            if (*cur - target).abs() > 0.003 {
                let speed = 1.0 - (-18.0 * dt).exp();
                *cur += (target - *cur) * speed;
                animating = true;
            } else {
                *cur = target;
            }
        }

        // Disconnected-device removal slide-out animations
        let mut finished = Vec::new();
        for (id, p) in self.removing_map.iter_mut() {
            *p += dt / 0.24;
            if *p >= 1.0 {
                finished.push(id.clone());
            } else {
                animating = true;
            }
        }
        for id in &finished {
            self.removing_map.remove(id);
        }

        // Clamp scroll
        let max_scroll = self.max_devices_scroll(devices);
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);

        // Smooth dynamic viewport height lerp (anchored at bottom above Dock!)
        let target_h = self.target_viewport_h(devices, cfg);
        if (self.current_viewport_h - target_h).abs() > 0.4 {
            let speed = 1.0 - (-17.0 * dt).exp();
            self.current_viewport_h += (target_h - self.current_viewport_h) * speed;
            animating = true;
        } else {
            self.current_viewport_h = target_h;
        }

        self.render(devices, cfg, theme, autostart);
        (animating, finished)
    }

    pub fn render(
        &mut self,
        devices: &[WirelessDevice],
        cfg: &AppConfig,
        theme: &ThemePalette,
        autostart: bool,
    ) {
        self.hits.clear();
        self.sliders.clear();
        let s = get_window_dpi_scale(self.hwnd);
        let pad = (SHADOW_PAD * s).round();
        let w = (BASE_W * s).round();
        let hdr_h = (HEADER_H * s).round();
        let vp_h = (self.current_viewport_h * s).round();
        let card_h = hdr_h + vp_h;
        let total_w = (w + pad * 2.0) as u32;
        let total_h = (card_h + pad * 2.0) as u32;

        let gpu_glass = theme.is_glass && is_gpu_compositor_available();
        self.set_exclude_from_capture(gpu_glass);

        // Compute bottom-anchored screen coordinates BEFORE presenting so GPU refraction aligns 1:1.
        let (_, work) = get_monitor_work_rect(self.anchor_rect.left + 10, self.anchor_rect.top + 10);
        let anchor_cx = (self.anchor_rect.left + self.anchor_rect.right) / 2;
        let ideal_left = if anchor_cx > (work.left + work.right) / 2 {
            self.anchor_rect.right - w as i32
        } else {
            anchor_cx - w as i32 / 2
        };
        let clamped_card_x = ideal_left.clamp(work.left + 8, work.right - w as i32 - 8);
        let clamped_card_bottom = (self.anchor_rect.top - (8.0 * s) as i32)
            .min(work.bottom - (8.0 * s) as i32);
        let base_x = clamped_card_x - pad as i32;
        let base_y = clamped_card_bottom - card_h as i32 - pad as i32;

        let (alpha, oy) = match self.phase {
            FlyoutPhase::Opening => {
                let u = match cfg.flyout_anim {
                    FlyoutAnim::Spring => ease_out_back_soft(self.phase_t),
                    FlyoutAnim::Slide => ease_out_cubic(self.phase_t),
                    FlyoutAnim::Scale => ease_out_back_soft(self.phase_t),
                };
                let dist = match cfg.flyout_anim {
                    FlyoutAnim::Spring => 16.0,
                    FlyoutAnim::Slide => 26.0,
                    FlyoutAnim::Scale => 10.0,
                };
                ((self.phase_t * 1.45).clamp(0.0, 1.0), ((1.0 - u) * dist * s).round() as i32)
            }
            FlyoutPhase::Open => (1.0, 0),
            FlyoutPhase::Closing => {
                let e = ease_in_cubic(self.phase_t);
                ((1.0 - e).clamp(0.0, 1.0), (e * 14.0 * s).round() as i32)
            }
            FlyoutPhase::Hidden => (0.0, 0),
        };

        let mut c = Canvas::new(total_w, total_h);
        let win_rect = RectF::new(pad, pad, w, card_h);
        let radius = 14.0 * s;
        let ts = theme.text_scale;

        if !gpu_glass {
            c.draw_drop_shadow(win_rect, radius, 12.0 * s, 145);
            c.fill_round_rect(win_rect, radius, theme.window);
            c.stroke_round_rect(win_rect, radius, 1.0, theme.border);
        }

        // Header divider (inset 1px hairline matching RustyFiles)
        c.fill_round_rect(
            RectF::new(win_rect.x + 12.0 * s, win_rect.y + hdr_h - 1.0, win_rect.w - 24.0 * s, 1.0),
            0.0,
            theme.divider,
        );

        // ===== HEADER =====
        let hx = win_rect.x + 14.0 * s;
        let hy = win_rect.y;
        if self.tab_t < 0.5 {
            // Devices header: [Logo + RustyBatt] ... [Refresh] [Gear]
            let lb = RectF::new(hx, hy + (hdr_h - 26.0 * s) * 0.5, 26.0 * s, 26.0 * s);
            c.fill_round_rect(lb, 7.0 * s, theme.selection);
            c.stroke_round_rect(lb, 7.0 * s, 1.0, theme.border);
            draw_icon(
                &mut c.pixmap,
                IconKind::Logo,
                lb.x + 5.5 * s,
                lb.y + 5.5 * s,
                15.0 * s,
                theme.accent,
            );
            c.draw_text_vcenter(
                "RustyBatt",
                lb.x + lb.w + 9.0 * s,
                hy,
                hdr_h,
                14.0 * s * ts,
                theme.text,
                &c.fonts.semibold,
                None,
            );

            let btn_sz = 28.0 * s;
            let gear_r = RectF::new(
                win_rect.x + win_rect.w - 12.0 * s - btn_sz,
                hy + (hdr_h - btn_sz) * 0.5,
                btn_sz,
                btn_sz,
            );
            let ref_r = RectF::new(gear_r.x - 4.0 * s - btn_sz, gear_r.y, btn_sz, btn_sz);
            if self.is_pressed(ref_r) {
                c.fill_round_rect(ref_r, 7.0 * s, theme.pressed);
            } else if self.is_hovered(ref_r) {
                c.fill_round_rect(ref_r, 7.0 * s, theme.hover);
            }
            if self.is_pressed(gear_r) {
                c.fill_round_rect(gear_r, 7.0 * s, theme.pressed);
            } else if self.is_hovered(gear_r) {
                c.fill_round_rect(gear_r, 7.0 * s, theme.hover);
            }
            draw_icon(
                &mut c.pixmap,
                IconKind::Refresh,
                ref_r.x + 6.5 * s,
                ref_r.y + 6.5 * s,
                15.0 * s,
                if self.is_hovered(ref_r) { theme.text } else { theme.text_secondary },
            );
            draw_icon(
                &mut c.pixmap,
                IconKind::Gear,
                gear_r.x + 6.5 * s,
                gear_r.y + 6.5 * s,
                15.0 * s,
                if self.is_hovered(gear_r) { theme.text } else { theme.text_secondary },
            );
            self.hits.push(HitZone {
                rect: ref_r,
                action: HitAction::Refresh,
            });
            self.hits.push(HitZone {
                rect: gear_r,
                action: HitAction::OpenSettings,
            });
        } else {
            // Settings header: [← Dispositivos]  Ajustes ... [Salir]
            let back_r = RectF::new(hx, hy + (hdr_h - 28.0 * s) * 0.5, 118.0 * s, 28.0 * s);
            let back_bg = if self.is_pressed(back_r) {
                theme.pressed
            } else if self.is_hovered(back_r) {
                theme.hover
            } else {
                ColorRgba::rgba(0, 0, 0, 0)
            };
            c.fill_round_rect(back_r, 7.0 * s, back_bg);
            if self.is_hovered(back_r) || self.is_pressed(back_r) {
                c.stroke_round_rect(back_r, 7.0 * s, 1.0, theme.border);
            }
            draw_icon(
                &mut c.pixmap,
                IconKind::BackArrow,
                back_r.x + 8.0 * s,
                back_r.y + 7.5 * s,
                13.0 * s,
                theme.text_secondary,
            );
            c.draw_text_vcenter(
                "Dispositivos",
                back_r.x + 26.0 * s,
                back_r.y,
                back_r.h,
                12.2 * s * ts,
                theme.text,
                &c.fonts.semibold,
                None,
            );
            self.hits.push(HitZone {
                rect: back_r,
                action: HitAction::BackToDevices,
            });

            c.draw_text_vcenter(
                "Ajustes",
                back_r.x + back_r.w + 10.0 * s,
                hy,
                hdr_h,
                13.8 * s * ts,
                theme.text,
                &c.fonts.semibold,
                None,
            );

            let quit_r = RectF::new(
                win_rect.x + win_rect.w - 14.0 * s - 56.0 * s,
                hy + (hdr_h - 26.0 * s) * 0.5,
                56.0 * s,
                26.0 * s,
            );
            c.fill_round_rect(
                quit_r,
                7.0 * s,
                theme.danger.with_alpha(if self.is_pressed(quit_r) {
                    52
                } else if self.is_hovered(quit_r) {
                    34
                } else {
                    18
                }),
            );
            c.stroke_round_rect(quit_r, 7.0 * s, 1.0, theme.danger.with_alpha(72));
            let qw = c.measure_text("Salir", 11.8 * s * ts, &c.fonts.semibold);
            c.draw_text_vcenter(
                "Salir",
                quit_r.x + (quit_r.w - qw) * 0.5,
                quit_r.y,
                quit_r.h,
                11.8 * s * ts,
                theme.danger,
                &c.fonts.semibold,
                None,
            );
            self.hits.push(HitZone {
                rect: quit_r,
                action: HitAction::QuitApp,
            });
        }

        // ===== TWO-PANE CLIPPED VIEWPORT =====
        let vp_rect = RectF::new(win_rect.x, win_rect.y + hdr_h, w, vp_h);
        let vp_mask = c.make_clip_mask(vp_rect, 0.0);
        let slide_offset = -ease_in_out_cubic(self.tab_t) * w;

        // Pane 1: Devices
        let dev_ox = vp_rect.x + slide_offset;
        if dev_ox + w > vp_rect.x && dev_ox < vp_rect.x + w {
            self.render_devices_pane(&mut c, devices, theme, dev_ox, vp_rect, s, vp_mask.as_ref());
        }

        // Pane 2: Settings
        let set_ox = vp_rect.x + slide_offset + w;
        if set_ox + w > vp_rect.x && set_ox < vp_rect.x + w {
            self.render_settings_pane(
                &mut c,
                cfg,
                theme,
                autostart,
                set_ox,
                vp_rect,
                s,
                vp_mask.as_ref(),
            );
        }

        let glass_spec = if gpu_glass {
            Some(GlassRenderSpec {
                card_rect: (win_rect.x, win_rect.y, win_rect.w, win_rect.h),
                corner_radius_px: radius,
                dpi_scale: s,
                tint_rgb: [
                    theme.window.r as f32 / 255.0,
                    theme.window.g as f32 / 255.0,
                    theme.window.b as f32 / 255.0,
                ],
                params: theme.glass,
                kind: GlassSurfaceKind::Flyout,
                embedded_in_dock_bar: false,
            })
        } else {
            None
        };
        present_window(self.hwnd, base_x, base_y + oy, &c, alpha, glass_spec.as_ref());
    }

    #[allow(clippy::too_many_arguments)]
    fn render_devices_pane(
        &mut self,
        c: &mut Canvas,
        devices: &[WirelessDevice],
        theme: &ThemePalette,
        ox: f32,
        vp_rect: RectF,
        s: f32,
        mask: Option<&rb_icons::ClipMask>,
    ) {
        let base_w = BASE_W * s;
        let pad_x = 10.0 * s;
        let card_w = base_w - pad_x * 2.0;

        if devices.is_empty() {
            let msg = "Sin dispositivos detectados";
            let mw = c.measure_text(msg, 12.5 * s, &c.fonts.regular);
            c.draw_text_vcenter(
                msg,
                ox + (base_w - mw) * 0.5,
                vp_rect.y,
                vp_rect.h,
                12.5 * s,
                theme.text_tertiary,
                &c.fonts.regular,
                Some(vp_rect),
            );
            return;
        }

        let mut cy = vp_rect.y + PAD_V * s - self.scroll_y * s;
        let now_unix = rb_core::device::now_unix_secs();

        for d in devices {
            let exp = self.expand_map.get(&d.id).copied().unwrap_or(0.0);
            let rem = self.removing_map.get(&d.id).copied().unwrap_or(0.0);
            let card_h = (CARD_COLLAPSED_H + CARD_DRAWER_EXTRA_H * exp) * (1.0 - rem) * s;
            let cr = RectF::new(ox + pad_x + rem * 18.0 * s, cy, card_w, card_h);

            if cr.y + cr.h >= vp_rect.y && cr.y <= vp_rect.y + vp_rect.h && rem < 0.98 {
                let card_clip = vp_rect.intersect(cr);
                if card_clip.h <= 1.0 || card_clip.w <= 1.0 {
                    cy += card_h + CARD_GAP * (1.0 - rem) * s;
                    continue;
                }
                let fully_inside = rem == 0.0
                    && cr.x >= vp_rect.x
                    && cr.x + cr.w <= vp_rect.x + vp_rect.w
                    && cr.y >= vp_rect.y
                    && cr.y + cr.h <= vp_rect.y + vp_rect.h;
                let owned_card_mask = if fully_inside {
                    None
                } else {
                    c.make_clip_mask(card_clip, 0.0)
                };
                let card_mask = if fully_inside {
                    mask
                } else {
                    owned_card_mask.as_ref()
                };
                let is_disc = d.state == PowerState::Disconnected;
                let is_open = self.expanded_id.as_deref() == Some(d.id.as_str());
                let col = theme.battery_color(d.battery_pct, d.state);
                let bg = if d.state == PowerState::Sleeping || is_disc {
                    theme.card_muted
                } else {
                    theme.card
                };
                let alpha_scale = (1.0 - rem) * if is_disc { 0.78 } else { 1.0 };
                let bg_a = bg.with_alpha(((bg.a as f32) * alpha_scale).round().clamp(0.0, 255.0) as u8);
                let ts = theme.text_scale;

                c.fill_round_rect_masked(cr, 10.0 * s, bg_a, mask);
                let hovered = self.is_hovered(cr);
                let pressed = self.is_pressed(cr);
                if pressed {
                    c.fill_round_rect_masked(cr, 10.0 * s, theme.pressed, mask);
                } else if is_open {
                    c.fill_round_rect_masked(cr, 10.0 * s, theme.selection.with_alpha(26), mask);
                } else if hovered {
                    c.fill_round_rect_masked(cr, 10.0 * s, theme.hover, mask);
                }
                if is_open {
                    c.stroke_round_rect_masked(cr, 10.0 * s, 1.0, theme.accent, mask);
                } else if hovered {
                    c.stroke_round_rect_masked(cr, 10.0 * s, 1.0, theme.accent.with_alpha(96), mask);
                } else {
                    c.stroke_round_rect_masked(cr, 10.0 * s, 1.0, theme.border, mask);
                }

                // Collapsed clean row (Icon + Name + clean Subtitle + % + State)
                let icon_box = RectF::new(cr.x + 12.0 * s, cr.y + 14.0 * s, 34.0 * s, 34.0 * s);
                c.fill_round_rect_masked(icon_box, 8.0 * s, theme.hover, card_mask);
                c.stroke_round_rect_masked(icon_box, 8.0 * s, 1.0, theme.divider, card_mask);
                draw_device_icon_masked(
                    &mut c.pixmap,
                    d.effective_kind(),
                    icon_box.x + 8.5 * s,
                    icon_box.y + 8.5 * s,
                    17.0 * s,
                    col,
                    card_mask,
                );

                // Right column: % and State (Semibold / Regular calm RustyFiles hierarchy)
                let pct_str = match d.battery_pct {
                    Some(p) => format!("{p}%"),
                    None => "—".to_string(),
                };
                let pct_w = c.measure_text(&pct_str, 13.8 * s * ts, &c.fonts.semibold);
                let st_str = d.state_label_es();
                let st_w = c.measure_text(st_str, 11.4 * s * ts, &c.fonts.regular);
                let right_col_w = pct_w.max(st_w);
                let right_edge = cr.x + cr.w - 13.0 * s;

                c.draw_text_clipped(
                    &pct_str,
                    right_edge - pct_w,
                    cr.y + 27.0 * s,
                    13.8 * s * ts,
                    col,
                    &c.fonts.semibold,
                    Some(card_clip),
                );
                let st_col = match d.state {
                    PowerState::Charging => theme.charging,
                    PowerState::Sleeping => theme.text_secondary,
                    PowerState::Disconnected => theme.text_tertiary,
                    PowerState::Active => theme.text_secondary,
                };
                c.draw_text_clipped(
                    st_str,
                    right_edge - st_w,
                    cr.y + 45.0 * s,
                    11.4 * s * ts,
                    st_col,
                    &c.fonts.regular,
                    Some(card_clip),
                );

                let text_x = icon_box.x + icon_box.w + 11.0 * s;
                let text_max_w = (right_edge - right_col_w - text_x - 10.0 * s).max(50.0);

                // Inline Rename mode vs display name
                if self.editing_id.as_deref() == Some(d.id.as_str()) {
                    let input_w = (text_max_w - 48.0 * s).max(60.0);
                    let input_r = RectF::new(text_x, cr.y + 10.0 * s, input_w, 22.0 * s);
                    c.fill_round_rect_masked(input_r, 6.0 * s, theme.content, card_mask);
                    c.stroke_round_rect_masked(input_r, 6.0 * s, 1.2, theme.accent, card_mask);
                    let shown = format!("{}|", self.edit_buf);
                    let trunc = c.truncate_text(&shown, 12.0 * s, input_w - 10.0 * s, &c.fonts.semibold);
                    c.draw_text_vcenter(
                        &trunc,
                        input_r.x + 6.0 * s,
                        input_r.y,
                        input_r.h,
                        12.0 * s,
                        theme.text,
                        &c.fonts.semibold,
                        Some(card_clip),
                    );
                    let ok_r = RectF::new(input_r.x + input_r.w + 4.0 * s, input_r.y, 20.0 * s, 22.0 * s);
                    c.fill_round_rect_masked(ok_r, 6.0 * s, theme.accent, card_mask);
                    draw_icon_masked(&mut c.pixmap, IconKind::Check, ok_r.x + 4.0 * s, ok_r.y + 5.0 * s, 12.0 * s, theme.accent_text, card_mask);
                    self.hits.push(HitZone {
                        rect: ok_r,
                        action: HitAction::SaveRename(d.id.clone()),
                    });
                    if d.alias.is_some() {
                        let rst_r = RectF::new(ok_r.x + ok_r.w + 4.0 * s, input_r.y, 20.0 * s, 22.0 * s);
                        c.fill_round_rect_masked(rst_r, 6.0 * s, ColorRgba::rgba(255, 255, 255, 22), card_mask);
                        draw_icon_masked(&mut c.pixmap, IconKind::Reset, rst_r.x + 4.0 * s, rst_r.y + 5.0 * s, 12.0 * s, theme.text_secondary, card_mask);
                        self.hits.push(HitZone {
                            rect: rst_r,
                            action: HitAction::ResetRename(d.id.clone()),
                        });
                    }
                } else {
                    let name_trunc =
                        c.truncate_text(d.display_name(), 13.8 * s, text_max_w, &c.fonts.semibold);
                    c.draw_text_clipped(
                        &name_trunc,
                        text_x,
                        cr.y + 28.0 * s,
                        13.8 * s,
                        if is_disc { theme.text_secondary } else { theme.text },
                        &c.fonts.semibold,
                        Some(card_clip),
                    );
                }

                // Clean human subtitle ("Ratón · 2.4 GHz", "Mando · Inalámbrico")
                let sub = d.subtitle_es();
                c.draw_text_clipped(
                    &sub,
                    text_x,
                    cr.y + 46.0 * s,
                    11.8 * s,
                    theme.text_tertiary,
                    &c.fonts.regular,
                    Some(card_clip),
                );

                // Card hit area for click-to-expand accordion (unless currently typing rename)
                if self.editing_id.as_deref() != Some(d.id.as_str()) {
                    self.hits.push(HitZone {
                        rect: RectF::new(cr.x, cr.y, cr.w, CARD_COLLAPSED_H * s),
                        action: HitAction::ToggleCard(d.id.clone()),
                    });
                }

                // ===== EXPANDED ACCORDION DRAWER =====
                if exp > 0.08 {
                    let drawer_top = cr.y + CARD_COLLAPSED_H * s;
                    let drawer_clip = vp_rect.intersect(RectF::new(
                        cr.x,
                        drawer_top,
                        cr.w,
                        (cr.y + cr.h - drawer_top).max(0.0),
                    ));
                    if drawer_clip.h > 1.0 && drawer_clip.w > 1.0 {
                        let drawer_rect = RectF::new(cr.x + 12.0 * s, drawer_top, cr.w - 24.0 * s, CARD_DRAWER_EXTRA_H * exp * s);
                        let drawer_mask = c.make_clip_mask(drawer_clip, 0.0);
                        c.fill_round_rect_masked(
                            RectF::new(drawer_rect.x, drawer_top, drawer_rect.w, 1.0),
                            0.0,
                            theme.divider,
                            drawer_mask.as_ref(),
                        );

                        // Time estimate + animated sparkline (or clear no-battery-report note)
                        let est = d.estimated_time_es(now_unix);
                        if d.battery_pct.is_none() && !is_disc {
                            c.draw_circle_masked(
                                drawer_rect.x + 4.0 * s,
                                drawer_top + 20.0 * s,
                                3.5 * s,
                                theme.accent.with_alpha(190),
                                drawer_mask.as_ref(),
                            );
                            c.draw_text_clipped(
                                &est,
                                drawer_rect.x + 13.0 * s,
                                drawer_top + 24.0 * s,
                                11.8 * s,
                                theme.text_secondary,
                                &c.fonts.semibold,
                                Some(drawer_clip),
                            );
                        } else {
                            c.draw_text_clipped(
                                &est,
                                drawer_rect.x,
                                drawer_top + 24.0 * s,
                                12.0 * s,
                                theme.text_secondary,
                                &c.fonts.regular,
                                Some(drawer_clip),
                            );
                            let sp_r = RectF::new(
                                drawer_rect.x + drawer_rect.w - 116.0 * s,
                                drawer_top + 8.0 * s,
                                116.0 * s,
                                26.0 * s,
                            );
                            c.draw_sparkline(
                                sp_r,
                                &d.sparkline_values(),
                                col,
                                1.9 * s,
                                exp.clamp(0.0, 1.0),
                                drawer_mask.as_ref(),
                            );
                        }

                        // Action pills row: [Renombrar] [En bandeja / Oculto]  ... [Eliminar (if Disconnected)]
                        let by = drawer_top + 44.0 * s;
                        let bh = 28.0 * s;
                        let ren_r = RectF::new(drawer_rect.x, by, 102.0 * s, bh);
                        c.fill_round_rect_masked(
                            ren_r,
                            7.0 * s,
                            if self.is_pressed(ren_r) {
                                theme.pressed
                            } else if self.is_hovered(ren_r) {
                                theme.hover
                            } else {
                                theme.content
                            },
                            drawer_mask.as_ref(),
                        );
                        c.stroke_round_rect_masked(ren_r, 7.0 * s, 1.0, theme.border, drawer_mask.as_ref());
                        draw_icon_masked(&mut c.pixmap, IconKind::EditPencil, ren_r.x + 8.0 * s, ren_r.y + 8.0 * s, 12.0 * s, theme.text, drawer_mask.as_ref());
                        c.draw_text_vcenter("Renombrar", ren_r.x + 25.0 * s, ren_r.y, ren_r.h, 11.4 * s * ts, theme.text, &c.fonts.semibold, Some(drawer_clip));
                        self.hits.push(HitZone {
                            rect: ren_r,
                            action: HitAction::StartRename(d.id.clone()),
                        });

                        let eye_lbl = if d.show_in_dock { "En bandeja" } else { "Oculto" };
                        let eye_w = if d.show_in_dock { 106.0 * s } else { 78.0 * s };
                        let eye_r = RectF::new(ren_r.x + ren_r.w + 6.0 * s, by, eye_w, bh);
                        let eye_bg = if d.show_in_dock {
                            if self.is_pressed(eye_r) {
                                theme.selection.with_alpha(86)
                            } else if self.is_hovered(eye_r) {
                                theme.selection.with_alpha(68)
                            } else {
                                theme.selection.with_alpha(46)
                            }
                        } else if self.is_pressed(eye_r) {
                            theme.pressed
                        } else if self.is_hovered(eye_r) {
                            theme.hover
                        } else {
                            theme.content
                        };
                        let eye_fg = if d.show_in_dock { theme.accent } else { theme.text_secondary };
                        c.fill_round_rect_masked(eye_r, 7.0 * s, eye_bg, drawer_mask.as_ref());
                        c.stroke_round_rect_masked(
                            eye_r,
                            7.0 * s,
                            1.0,
                            if d.show_in_dock { theme.accent.with_alpha(88) } else { theme.border },
                            drawer_mask.as_ref(),
                        );
                        draw_icon_masked(
                            &mut c.pixmap,
                            if d.show_in_dock { IconKind::Eye } else { IconKind::EyeOff },
                            eye_r.x + 8.0 * s,
                            eye_r.y + 8.0 * s,
                            12.0 * s,
                            eye_fg,
                            drawer_mask.as_ref(),
                        );
                        c.draw_text_vcenter(eye_lbl, eye_r.x + 25.0 * s, eye_r.y, eye_r.h, 11.4 * s * ts, eye_fg, &c.fonts.semibold, Some(drawer_clip));
                        self.hits.push(HitZone {
                            rect: eye_r,
                            action: HitAction::ToggleDockVisibility(d.id.clone()),
                        });

                        if is_disc {
                            let del_w = 88.0 * s;
                            let del_r = RectF::new(drawer_rect.x + drawer_rect.w - del_w, by, del_w, bh);
                            c.fill_round_rect_masked(
                                del_r,
                                7.0 * s,
                                theme.danger.with_alpha(if self.is_pressed(del_r) {
                                    60
                                } else if self.is_hovered(del_r) {
                                    42
                                } else {
                                    22
                                }),
                                drawer_mask.as_ref(),
                            );
                            c.stroke_round_rect_masked(del_r, 7.0 * s, 1.0, theme.danger.with_alpha(78), drawer_mask.as_ref());
                            draw_icon_masked(&mut c.pixmap, IconKind::Trash, del_r.x + 8.0 * s, del_r.y + 8.0 * s, 12.0 * s, theme.danger, drawer_mask.as_ref());
                            c.draw_text_vcenter("Eliminar", del_r.x + 25.0 * s, del_r.y, del_r.h, 11.4 * s * ts, theme.danger, &c.fonts.semibold, Some(drawer_clip));
                            self.hits.push(HitZone {
                                rect: del_r,
                                action: HitAction::DeleteDisconnected(d.id.clone()),
                            });
                        }
                    }
                }
            }

            cy += card_h + CARD_GAP * (1.0 - rem) * s;
        }

        // Minimal 4px rounded scrollbar ONLY when 7+ devices!
        if devices.len() > MAX_VISIBLE_CARDS {
            let max_scroll = self.max_devices_scroll(devices);
            if max_scroll > 1.0 {
                let total_h = self.devices_content_height(devices);
                let track_h = vp_rect.h - 12.0 * s;
                let thumb_h = ((vp_rect.h / s / total_h) * track_h).clamp(28.0 * s, track_h);
                let ratio = (self.scroll_y / max_scroll).clamp(0.0, 1.0);
                let thumb_y = vp_rect.y + 6.0 * s + (track_h - thumb_h) * ratio;
                c.fill_round_rect_masked(
                    RectF::new(ox + base_w - 6.0 * s, thumb_y, 3.5 * s, thumb_h),
                    2.0 * s,
                    ColorRgba::rgba(207, 232, 212, 68),
                    mask,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_settings_pane(
        &mut self,
        c: &mut Canvas,
        cfg: &AppConfig,
        theme: &ThemePalette,
        autostart: bool,
        ox: f32,
        vp_rect: RectF,
        s: f32,
        mask: Option<&rb_icons::ClipMask>,
    ) {
        let base_w = BASE_W * s;
        let pad_x = 12.0 * s;
        let inner_w = base_w - pad_x * 2.0;
        let half_w = (inner_w - 8.0 * s) * 0.5;
        let mut y = vp_rect.y + 12.0 * s;

        // Row 1: Tema (full width cycle pill; shows "Auto · Glass" when syncing RustyFiles glass)
        let theme_lbl = if cfg.theme_mode == ThemeMode::RustyFilesSync && theme.is_glass {
            "Auto · Glass"
        } else {
            cfg.theme_mode.label_es()
        };
        self.draw_setting_row_cycle(
            c, theme, mask, vp_rect,
            RectF::new(ox + pad_x, y, inner_w, 40.0 * s),
            "Tema",
            theme_lbl,
            s, HitAction::CycleTheme,
        );
        y += 47.0 * s;

        // Expandable HyperGlass customization sliders (mirrors RustyFiles's 5 sliders!)
        if cfg.theme_mode == ThemeMode::HyperGlass {
            let panel_r = RectF::new(ox + pad_x, y, inner_w, 166.0 * s);
            c.fill_round_rect_masked(panel_r, 11.0 * s, theme.card, mask);
            c.stroke_round_rect_masked(panel_r, 11.0 * s, 1.0, theme.border, mask);

            c.draw_text_vcenter(
                "Personalizar HyperGlass",
                panel_r.x + 12.0 * s,
                panel_r.y + 4.0 * s,
                26.0 * s,
                11.8 * s,
                theme.text,
                &c.fonts.semibold,
                Some(vp_rect),
            );
            let sync_w = 104.0 * s;
            let sync_r = RectF::new(
                panel_r.x + panel_r.w - sync_w - 10.0 * s,
                panel_r.y + 6.5 * s,
                sync_w,
                21.0 * s,
            );
            c.fill_round_rect_masked(
                sync_r,
                6.0 * s,
                if self.is_hovered(sync_r) {
                    theme.accent.with_alpha(52)
                } else {
                    theme.content
                },
                mask,
            );
            c.stroke_round_rect_masked(sync_r, 6.0 * s, 1.0, theme.border, mask);
            let slbl = "Sinc. RustyFiles";
            let sw = c.measure_text(slbl, 10.5 * s, &c.fonts.semibold);
            c.draw_text_vcenter(
                slbl,
                sync_r.x + (sync_r.w - sw) * 0.5,
                sync_r.y,
                sync_r.h,
                10.5 * s,
                theme.accent,
                &c.fonts.semibold,
                Some(vp_rect),
            );
            self.hits.push(HitZone {
                rect: sync_r,
                action: HitAction::SyncGlassFromRustyFiles,
            });

            let mut sy = panel_r.y + 33.0 * s;
            let rows = [
                ("Desenfoque", cfg.hyperglass.frost, GlassSlider::Frost),
                ("Refracción", cfg.hyperglass.refraction, GlassSlider::Refraction),
                ("Tinte", cfg.hyperglass.tint, GlassSlider::Tint),
                ("Saturación", cfg.hyperglass.saturation, GlassSlider::Saturation),
                ("Superficie", cfg.hyperglass.surface, GlassSlider::Surface),
            ];
            for (lbl, val, kind) in rows {
                self.draw_glass_slider_row(
                    c, theme, mask, vp_rect,
                    panel_r.x + 12.0 * s,
                    sy,
                    inner_w - 24.0 * s,
                    lbl,
                    val,
                    kind,
                    s,
                );
                sy += 25.0 * s;
            }
            y += SETTINGS_GLASS_EXTRA_H * s;
        }

        // Row 2: Estilo bandeja | Posición Dock
        self.draw_setting_tile_cycle(
            c, theme, mask, vp_rect,
            RectF::new(ox + pad_x, y, half_w, 54.0 * s),
            "Estilo bandeja",
            cfg.tray_style.label_es(),
            s, HitAction::CycleTrayStyle,
        );
        self.draw_setting_tile_cycle(
            c, theme, mask, vp_rect,
            RectF::new(ox + pad_x + half_w + 8.0 * s, y, half_w, 54.0 * s),
            "Posición Dock",
            cfg.dock_slot.label_es(),
            s, HitAction::CycleDockSlot,
        );
        y += 61.0 * s;

        // Row 3: Esquina alerta | Animación alerta
        self.draw_setting_tile_cycle(
            c, theme, mask, vp_rect,
            RectF::new(ox + pad_x, y, half_w, 54.0 * s),
            "Esquina alerta",
            cfg.toast_corner.label_es(),
            s, HitAction::CycleToastCorner,
        );
        self.draw_setting_tile_cycle(
            c, theme, mask, vp_rect,
            RectF::new(ox + pad_x + half_w + 8.0 * s, y, half_w, 54.0 * s),
            "Animación alerta",
            cfg.toast_anim.label_es(),
            s, HitAction::CycleToastAnim,
        );
        y += 61.0 * s;

        // Row 4: Animación Flyout | Lectura cada
        self.draw_setting_tile_cycle(
            c, theme, mask, vp_rect,
            RectF::new(ox + pad_x, y, half_w, 54.0 * s),
            "Animación Flyout",
            cfg.flyout_anim.label_es(),
            s, HitAction::CycleFlyoutAnim,
        );
        let poll_lbl = cfg.poll_interval_label();
        self.draw_setting_tile_cycle(
            c, theme, mask, vp_rect,
            RectF::new(ox + pad_x + half_w + 8.0 * s, y, half_w, 54.0 * s),
            "Lectura cada",
            &poll_lbl,
            s, HitAction::CyclePollInterval,
        );
        y += 61.0 * s;

        // Row 5: Pack de sonido + 3 mini preview buttons
        let snd_r = RectF::new(ox + pad_x, y, inner_w, 74.0 * s);
        c.fill_round_rect_masked(snd_r, 11.0 * s, theme.card, mask);
        c.stroke_round_rect_masked(snd_r, 11.0 * s, 1.0, theme.border, mask);
        c.draw_text_vcenter("Sonido", snd_r.x + 12.0 * s, snd_r.y + 4.0 * s, 30.0 * s, 12.6 * s, theme.text, &c.fonts.semibold, Some(vp_rect));
        let pack_btn = RectF::new(snd_r.x + snd_r.w - 140.0 * s, snd_r.y + 7.0 * s, 128.0 * s, 25.0 * s);
        c.fill_round_rect_masked(pack_btn, 7.0 * s, theme.content, mask);
        c.stroke_round_rect_masked(pack_btn, 7.0 * s, 1.0, theme.border, mask);
        let pl = cfg.sound_pack.label_es();
        let pw = c.measure_text(pl, 11.8 * s, &c.fonts.semibold);
        c.draw_text_vcenter(pl, pack_btn.x + (pack_btn.w - pw) * 0.5, pack_btn.y, pack_btn.h, 11.8 * s, theme.accent, &c.fonts.semibold, Some(vp_rect));
        self.hits.push(HitZone {
            rect: pack_btn,
            action: HitAction::CycleSoundPack,
        });

        let bw = (inner_w - 24.0 * s - 12.0 * s) / 3.0;
        let py_btn = snd_r.y + 40.0 * s;
        for (idx, (lbl, col, act)) in [
            ("Baja", theme.warning, HitAction::PreviewSoundLow),
            ("Crítica", theme.danger, HitAction::PreviewSoundCritical),
            ("100%", theme.accent, HitAction::PreviewSoundFull),
        ]
        .into_iter()
        .enumerate()
        {
            let br = RectF::new(snd_r.x + 12.0 * s + idx as f32 * (bw + 6.0 * s), py_btn, bw, 26.0 * s);
            c.fill_round_rect_masked(br, 7.0 * s, col.with_alpha(if self.is_hovered(br) { 52 } else { 32 }), mask);
            draw_icon_masked(&mut c.pixmap, IconKind::Play, br.x + 10.0 * s, br.y + 8.0 * s, 10.0 * s, col, mask);
            c.draw_text_vcenter(lbl, br.x + 25.0 * s, br.y, br.h, 11.6 * s, col, &c.fonts.semibold, Some(vp_rect));
            self.hits.push(HitZone { rect: br, action: act });
        }
        y += 81.0 * s;

        // Row 6: Toggles (Silenciar en juegos | Iniciar con Windows)
        self.draw_setting_toggle_row(
            c, theme, mask, vp_rect,
            RectF::new(ox + pad_x, y, half_w, 40.0 * s),
            "Sin juegos",
            cfg.quiet_in_games,
            s, HitAction::ToggleQuietInGames,
        );
        self.draw_setting_toggle_row(
            c, theme, mask, vp_rect,
            RectF::new(ox + pad_x + half_w + 8.0 * s, y, half_w, 40.0 * s),
            "Autoarranque",
            autostart,
            s, HitAction::ToggleAutostart,
        );
        y += 49.0 * s;

        // Row 7: Primary test alert button
        let test_r = RectF::new(ox + pad_x, y, inner_w, 38.0 * s);
        let t_bg = if self.is_pressed(test_r) {
            theme.accent.with_alpha(205)
        } else if self.is_hovered(test_r) {
            theme.accent.with_alpha(232)
        } else {
            theme.accent
        };
        c.fill_round_rect_masked(test_r, 8.0 * s, t_bg, mask);
        let t_lbl = "Probar alerta";
        let tw = c.measure_text(t_lbl, 13.0 * s * theme.text_scale, &c.fonts.semibold);
        c.draw_text_vcenter(
            t_lbl,
            test_r.x + (test_r.w - tw) * 0.5,
            test_r.y,
            test_r.h,
            13.0 * s * theme.text_scale,
            theme.accent_text,
            &c.fonts.semibold,
            Some(vp_rect),
        );
        self.hits.push(HitZone {
            rect: test_r,
            action: HitAction::TestAlert,
        });

        let _ = SoundPack::SageOrganic;
        let _ = ThemeMode::RustyFilesSync;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_setting_row_cycle(
        &mut self,
        c: &mut Canvas,
        theme: &ThemePalette,
        mask: Option<&rb_icons::ClipMask>,
        vp_rect: RectF,
        r: RectF,
        label: &str,
        value: &str,
        s: f32,
        action: HitAction,
    ) {
        let ts = theme.text_scale;
        c.fill_round_rect_masked(r, 10.0 * s, theme.card, mask);
        if self.is_pressed(r) {
            c.fill_round_rect_masked(r, 10.0 * s, theme.pressed, mask);
        } else if self.is_hovered(r) {
            c.fill_round_rect_masked(r, 10.0 * s, theme.hover, mask);
        }
        c.stroke_round_rect_masked(r, 10.0 * s, 1.0, if self.is_hovered(r) { theme.accent.with_alpha(110) } else { theme.border }, mask);
        c.draw_text_vcenter(label, r.x + 12.0 * s, r.y, r.h, 12.4 * s * ts, theme.text, &c.fonts.regular, Some(vp_rect));
        let vw = c.measure_text(value, 11.6 * s * ts, &c.fonts.semibold);
        let pill_w = (vw + 34.0 * s).max(122.0 * s);
        let pill_h = 26.0 * s;
        let pr = RectF::new(r.x + r.w - pill_w - 10.0 * s, r.y + (r.h - pill_h) * 0.5, pill_w, pill_h);
        c.fill_round_rect_masked(pr, 7.0 * s, theme.content, mask);
        c.stroke_round_rect_masked(pr, 7.0 * s, 1.0, if self.is_hovered(r) { theme.accent } else { theme.border }, mask);
        c.draw_text_vcenter(value, pr.x + 11.0 * s, pr.y, pr.h, 11.6 * s * ts, theme.text, &c.fonts.semibold, Some(vp_rect));
        draw_icon_masked(&mut c.pixmap, IconKind::ChevronDown, pr.x + pr.w - 18.0 * s, pr.y + (pr.h - 11.0 * s) * 0.5, 11.0 * s, theme.text_secondary, mask);
        self.hits.push(HitZone { rect: r, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_setting_tile_cycle(
        &mut self,
        c: &mut Canvas,
        theme: &ThemePalette,
        mask: Option<&rb_icons::ClipMask>,
        vp_rect: RectF,
        r: RectF,
        label: &str,
        value: &str,
        s: f32,
        action: HitAction,
    ) {
        let ts = theme.text_scale;
        c.fill_round_rect_masked(r, 10.0 * s, theme.card, mask);
        if self.is_pressed(r) {
            c.fill_round_rect_masked(r, 10.0 * s, theme.pressed, mask);
        } else if self.is_hovered(r) {
            c.fill_round_rect_masked(r, 10.0 * s, theme.hover, mask);
        }
        c.stroke_round_rect_masked(
            r,
            10.0 * s,
            1.0,
            if self.is_hovered(r) { theme.accent.with_alpha(130) } else { theme.border },
            mask,
        );
        c.draw_text_clipped(label, r.x + 11.0 * s, r.y + 21.0 * s, 11.2 * s * ts, theme.text_secondary, &c.fonts.regular, Some(vp_rect));
        c.draw_text_clipped(value, r.x + 11.0 * s, r.y + 42.0 * s, 12.6 * s * ts, theme.accent, &c.fonts.semibold, Some(vp_rect));
        draw_icon_masked(&mut c.pixmap, IconKind::ChevronDown, r.x + r.w - 20.0 * s, r.y + r.h * 0.5 - 5.5 * s, 11.0 * s, theme.text_tertiary, mask);
        self.hits.push(HitZone { rect: r, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_setting_toggle_row(
        &mut self,
        c: &mut Canvas,
        theme: &ThemePalette,
        mask: Option<&rb_icons::ClipMask>,
        vp_rect: RectF,
        r: RectF,
        label: &str,
        on: bool,
        s: f32,
        action: HitAction,
    ) {
        let ts = theme.text_scale;
        c.fill_round_rect_masked(r, 10.0 * s, theme.card, mask);
        if self.is_pressed(r) {
            c.fill_round_rect_masked(r, 10.0 * s, theme.pressed, mask);
        } else if self.is_hovered(r) {
            c.fill_round_rect_masked(r, 10.0 * s, theme.hover, mask);
        }
        c.stroke_round_rect_masked(
            r,
            10.0 * s,
            1.0,
            if self.is_hovered(r) { theme.accent.with_alpha(110) } else { theme.border },
            mask,
        );
        c.draw_text_vcenter(label, r.x + 11.0 * s, r.y, r.h, 12.2 * s * ts, theme.text, &c.fonts.regular, Some(vp_rect));
        // Authentic RustyFiles / Fluent toggle switch (34x18: outlined OFF, filled ON)
        let sw = 34.0 * s;
        let sh = 18.0 * s;
        let sr = RectF::new(r.x + r.w - sw - 10.0 * s, r.y + (r.h - sh) * 0.5, sw, sh);
        if on {
            c.fill_round_rect_masked(sr, sh * 0.5, theme.accent, mask);
            c.draw_circle_masked(sr.x + sr.w - sh * 0.5, sr.y + sh * 0.5, 6.0 * s, theme.accent_text, mask);
        } else {
            c.fill_round_rect_masked(sr, sh * 0.5, theme.content, mask);
            c.stroke_round_rect_masked(sr, sh * 0.5, 1.0, theme.text_tertiary, mask);
            c.draw_circle_masked(sr.x + sh * 0.5, sr.y + sh * 0.5, 5.2 * s, theme.text_secondary, mask);
        }
        self.hits.push(HitZone { rect: r, action });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_glass_slider_row(
        &mut self,
        c: &mut Canvas,
        theme: &ThemePalette,
        mask: Option<&rb_icons::ClipMask>,
        vp_rect: RectF,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        value: u8,
        slider: GlassSlider,
        s: f32,
    ) {
        let row_h = 22.0 * s;
        let lbl_w = 78.0 * s;
        let val_w = 40.0 * s;
        let track_x0 = x + lbl_w;
        let track_x1 = (x + w - val_w - 8.0 * s).max(track_x0 + 60.0 * s);
        let track_w = track_x1 - track_x0;
        let cy = y + row_h * 0.5;
        let max_v = slider.max_pct() as f32;
        let t = (value as f32 / max_v).clamp(0.0, 1.0);
        let knob_x = track_x0 + track_w * t;
        let hit_r = RectF::new(track_x0 - 8.0 * s, y, track_w + 16.0 * s, row_h);
        let active = self.dragging_slider.is_some_and(|(k, _, _)| k == slider)
            || self.is_hovered(hit_r);

        c.draw_text_vcenter(
            label,
            x,
            y,
            row_h,
            11.4 * s,
            theme.text_secondary,
            &c.fonts.regular,
            Some(vp_rect),
        );

        let th = 4.0 * s;
        c.fill_round_rect_masked(
            RectF::new(track_x0, cy - th * 0.5, track_w, th),
            th * 0.5,
            ColorRgba::rgba(255, 255, 255, 34),
            mask,
        );
        if t > 0.005 {
            c.fill_round_rect_masked(
                RectF::new(track_x0, cy - th * 0.5, (track_w * t).max(th), th),
                th * 0.5,
                theme.accent,
                mask,
            );
        }
        let kr = if active { 6.2 * s } else { 5.2 * s };
        c.draw_circle_masked(knob_x, cy, kr, ColorRgba::rgb(255, 255, 255), mask);
        c.draw_circle_masked(knob_x, cy, kr * 0.45, theme.accent, mask);

        let val_str = format!("{value}%");
        let vw = c.measure_text(&val_str, 11.4 * s, &c.fonts.bold);
        c.draw_text_vcenter(
            &val_str,
            x + w - vw,
            y,
            row_h,
            11.4 * s,
            theme.text,
            &c.fonts.bold,
            Some(vp_rect),
        );

        self.sliders.push(SliderZone {
            rect: hit_r,
            track_x0,
            track_x1,
            slider,
        });
    }

    fn is_hovered(&self, r: RectF) -> bool {
        self.hover_pt.map(|(x, y)| r.contains(x, y)).unwrap_or(false)
    }
}

fn slider_value_from_x(x: f32, x0: f32, x1: f32, max_pct: u8) -> u8 {
    let span = (x1 - x0).max(1.0);
    let t = ((x - x0) / span).clamp(0.0, 1.0);
    (t * max_pct as f32).round().clamp(0.0, max_pct as f32) as u8
}

fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}

fn ease_out_back_soft(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    let s = 1.25;
    t * t * ((s + 1.0) * t + s) + 1.0
}

unsafe extern "system" fn flyout_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let owner = FLYOUT_OWNER.load(std::sync::atomic::Ordering::Relaxed);
    match msg {
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_ok() {
                let s = get_window_dpi_scale(hwnd);
                let pad = (SHADOW_PAD * s).round() as i32;
                let in_card = sx >= wr.left + pad
                    && sx < wr.right - pad
                    && sy >= wr.top + pad
                    && sy < wr.bottom - pad;
                return LRESULT(if in_card { HTCLIENT as isize } else { HTTRANSPARENT as isize });
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_LBUTTONDOWN => {
            if owner != 0 {
                let _ = PostMessageW(HWND(owner as *mut _), WM_FLYOUT_INPUT, WPARAM(INPUT_MOUSEDOWN), lparam);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if owner != 0 {
                let _ = PostMessageW(HWND(owner as *mut _), WM_FLYOUT_INPUT, WPARAM(INPUT_CAPTURE_LOST), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if owner != 0 {
                let _ = PostMessageW(HWND(owner as *mut _), WM_FLYOUT_INPUT, WPARAM(INPUT_CLICK), lparam);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if owner != 0 {
                let _ = PostMessageW(HWND(owner as *mut _), WM_FLYOUT_INPUT, WPARAM(INPUT_MOUSEMOVE), lparam);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if owner != 0 {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                let _ = PostMessageW(
                    HWND(owner as *mut _),
                    WM_FLYOUT_INPUT,
                    WPARAM(INPUT_WHEEL),
                    LPARAM(delta as isize),
                );
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE && owner != 0 {
                let _ = PostMessageW(HWND(owner as *mut _), WM_FLYOUT_INPUT, WPARAM(INPUT_DEACTIVATE), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if owner != 0 {
                let _ = PostMessageW(HWND(owner as *mut _), WM_FLYOUT_INPUT, WPARAM(INPUT_CHAR), LPARAM(wparam.0 as isize));
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if owner != 0 {
                let _ = PostMessageW(HWND(owner as *mut _), WM_FLYOUT_INPUT, WPARAM(INPUT_KEYDOWN), LPARAM(wparam.0 as isize));
            }
            LRESULT(0)
        }
        _ => {
            let _ = POINT::default();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}
