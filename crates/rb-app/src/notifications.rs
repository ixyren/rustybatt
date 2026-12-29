use crate::system_bridge;
use rb_audio::{play_cue, SoundCue};
use rb_core::{
    ColorRgba, DeviceKind, NotificationAnim, NotificationCorner, SoundPack, ThemePalette,
};
use rb_dock::{
    get_monitor_work_rect, get_window_dpi_scale, is_gpu_compositor_available, present_window,
    window_ex_style_for_compositor, GlassRenderSpec, GlassSurfaceKind,
};
use rb_icons::{draw_device_icon, draw_icon, Canvas, IconKind, RectF};
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetWindowRect, LoadCursorW, PostMessageW,
    RegisterClassW, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, HTCLIENT, HTTRANSPARENT,
    HWND_TOPMOST, IDC_HAND, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
    WINDOW_DISPLAY_AFFINITY, WM_LBUTTONUP, WM_NCHITTEST, WM_USER, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_TOAST_CLICKED: u32 = WM_USER + 130;
const SHADOW_PAD: f32 = 14.0;
const BASE_W: f32 = 292.0;
const BASE_H: f32 = 62.0;
const TOTAL_MS: f32 = 5000.0;
const HOVER_LEAVE_GRACE_MS: f32 = 1200.0;

#[derive(Clone)]
pub struct ToastPayload {
    pub kind: DeviceKind,
    pub name: String,
    pub pct: u8,
    pub color: ColorRgba,
    pub cue: SoundCue,
    pub title_prefix: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToastPhase {
    Hidden,
    Entering,
    Visible,
    Exiting,
}

pub struct ToastWindow {
    pub hwnd: HWND,
    owner_hwnd: HWND,
    payload: Option<ToastPayload>,
    corner: NotificationCorner,
    anim: NotificationAnim,
    phase: ToastPhase,
    phase_t: f32,
    remaining_ms: f32,
    hovered: bool,
    last_frame: Instant,
    dock_rect: RECT,
    excluded_from_capture: bool,
}

static TOAST_OWNER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

impl ToastWindow {
    pub fn create(owner_hwnd: HWND) -> anyhow::Result<Self> {
        TOAST_OWNER.store(owner_hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
        unsafe {
            let hinst = GetModuleHandleW(None)?;
            let class_name = w!("RustyBattToastClass");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(toast_wndproc),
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
                WS_POPUP,
                0,
                0,
                300,
                86,
                None,
                None,
                hinst,
                None,
            )?;

            Ok(Self {
                hwnd,
                owner_hwnd,
                payload: None,
                corner: NotificationCorner::TopRight,
                anim: NotificationAnim::SpringSlide,
                phase: ToastPhase::Hidden,
                phase_t: 0.0,
                remaining_ms: TOTAL_MS,
                hovered: false,
                last_frame: Instant::now(),
                dock_rect: RECT::default(),
                excluded_from_capture: false,
            })
        }
    }

    #[allow(dead_code)]
    pub fn is_active(&self) -> bool {
        self.phase != ToastPhase::Hidden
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

    pub fn show(
        &mut self,
        payload: ToastPayload,
        corner: NotificationCorner,
        anim: NotificationAnim,
        sound_pack: SoundPack,
        sound_volume_pct: u8,
        quiet_visual_and_sound: bool,
        dock_rect: RECT,
        theme: &ThemePalette,
    ) {
        // ALWAYS register silently in RustyFiles's UserNotificationListener (even during fullscreen games)
        system_bridge::send_silent_rustyfiles_notification(
            &payload.name,
            payload.pct,
            payload.title_prefix,
        );

        if quiet_visual_and_sound {
            return;
        }

        play_cue(sound_pack, payload.cue, sound_volume_pct);

        self.payload = Some(payload);
        self.corner = corner;
        self.anim = anim;
        self.dock_rect = dock_rect;
        self.phase = ToastPhase::Entering;
        self.phase_t = 0.0;
        self.remaining_ms = TOTAL_MS;
        self.hovered = false;
        self.last_frame = Instant::now();

        let gpu_glass = theme.is_glass && is_gpu_compositor_available();
        if self.excluded_from_capture != gpu_glass {
            self.excluded_from_capture = gpu_glass;
            unsafe {
                let aff = if gpu_glass {
                    WINDOW_DISPLAY_AFFINITY(0x11)
                } else {
                    WINDOW_DISPLAY_AFFINITY(0)
                };
                let _ = SetWindowDisplayAffinity(self.hwnd, aff);
            }
        }

        self.render_frame(theme);
        self.ensure_on_top();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }

    pub fn dismiss(&mut self) {
        if matches!(self.phase, ToastPhase::Entering | ToastPhase::Visible) {
            self.phase = ToastPhase::Exiting;
            self.phase_t = 0.0;
            self.last_frame = Instant::now();
        }
    }

    /// Drives both animation AND single-clock hover-freeze timer. Returns `true` while active.
    pub fn tick(&mut self, theme: &ThemePalette) -> bool {
        if self.phase == ToastPhase::Hidden {
            return false;
        }
        let now = Instant::now();
        let dt_ms = (now.duration_since(self.last_frame).as_secs_f32() * 1000.0).min(80.0);
        self.last_frame = now;

        // Reliable Win32 hover detection against the toast window RECT
        let mut cursor = POINT::default();
        let mut wr = RECT::default();
        let is_hover_now = unsafe {
            GetCursorPos(&mut cursor).is_ok()
                && GetWindowRect(self.hwnd, &mut wr).is_ok()
                && cursor.x >= wr.left
                && cursor.x <= wr.right
                && cursor.y >= wr.top
                && cursor.y <= wr.bottom
        };

        if self.hovered && !is_hover_now {
            // Grace cushion on mouse leave so toast never snaps shut instantly
            self.remaining_ms = self.remaining_ms.max(HOVER_LEAVE_GRACE_MS);
        }
        self.hovered = is_hover_now;

        match self.phase {
            ToastPhase::Entering => {
                self.phase_t += dt_ms / 300.0;
                if self.phase_t >= 1.0 {
                    self.phase_t = 1.0;
                    self.phase = ToastPhase::Visible;
                }
            }
            ToastPhase::Visible => {
                // SINGLE SHARED CLOCK: freezes indefinitely while hovered!
                if !self.hovered {
                    self.remaining_ms = (self.remaining_ms - dt_ms).max(0.0);
                    if self.remaining_ms <= 0.0 {
                        self.phase = ToastPhase::Exiting;
                        self.phase_t = 0.0;
                    }
                }
            }
            ToastPhase::Exiting => {
                self.phase_t += dt_ms / 180.0;
                if self.phase_t >= 1.0 {
                    self.phase = ToastPhase::Hidden;
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_HIDE);
                    }
                    return false;
                }
            }
            ToastPhase::Hidden => return false,
        }

        self.render_frame(theme);
        true
    }

    fn render_frame(&self, theme: &ThemePalette) {
        let Some(p) = &self.payload else { return };
        let scale = get_window_dpi_scale(self.hwnd);
        let pad = (SHADOW_PAD * scale).round();
        let card_w = (BASE_W * scale).round();
        let card_h = (BASE_H * scale).round();
        let total_w = (card_w + pad * 2.0) as u32;
        let total_h = (card_h + pad * 2.0) as u32;

        let mut c = Canvas::new(total_w, total_h);
        let card = RectF::new(pad, pad, card_w, card_h);
        let radius = 14.0 * scale;
        let ts = theme.text_scale;

        // Compute target corner position relative to rcWork (never overlaps RustyFiles Dock!)
        let (_, work) = get_monitor_work_rect(self.dock_rect.left + 20, self.dock_rect.top + 10);
        let margin = (16.0 * scale).round() as i32;
        let base_x = if self.corner.is_right() {
            work.right - margin - card_w as i32 - pad as i32
        } else {
            work.left + margin - pad as i32
        };
        let base_y = if self.corner.is_top() {
            work.top + margin - pad as i32
        } else {
            work.bottom - margin - card_h as i32 - pad as i32
        };

        let gpu_glass = theme.is_glass && is_gpu_compositor_available();
        if gpu_glass {
            c.stroke_round_rect(card, radius, 1.0, p.color.with_alpha(68));
        } else {
            c.draw_drop_shadow(card, radius, 10.0 * scale, 130);
            c.fill_round_rect(card, radius, theme.window);
            c.stroke_round_rect(card, radius, 1.0, theme.border);
        }

        // Ultra-clean capsule content: ONLY [Icon box] [Device Name] [Battery icon + %] + hover X
        let icon_box_sz = 34.0 * scale;
        let ib = RectF::new(
            card.x + 12.0 * scale,
            card.y + (card_h - icon_box_sz) * 0.5,
            icon_box_sz,
            icon_box_sz,
        );
        c.fill_round_rect(ib, 8.0 * scale, theme.hover);
        c.stroke_round_rect(ib, 8.0 * scale, 1.0, theme.divider);
        let isz = 17.0 * scale;
        draw_device_icon(
            &mut c.pixmap,
            p.kind,
            ib.x + (icon_box_sz - isz) * 0.5,
            ib.y + (icon_box_sz - isz) * 0.5,
            isz,
            p.color,
        );

        let pct_str = format!("{}%", p.pct);
        let pct_w = c.measure_text(&pct_str, 13.5 * scale * ts, &c.fonts.semibold);
        let close_w = if self.hovered { 22.0 * scale } else { 0.0 };
        let right_edge = card.x + card.w - 13.0 * scale - close_w;
        let pct_x = right_edge - pct_w;

        c.draw_text_vcenter(
            &pct_str,
            pct_x,
            card.y,
            card_h - 2.0,
            13.5 * scale * ts,
            p.color,
            &c.fonts.semibold,
            None,
        );

        // Mini horizontal battery pill icon left of %
        let bw = 20.0 * scale;
        let bh = 11.0 * scale;
        let bx = pct_x - bw - 7.0 * scale;
        let by = card.y + (card_h - 2.0 - bh) * 0.5;
        c.stroke_round_rect(RectF::new(bx, by, bw - 2.0 * scale, bh), 2.8 * scale, 1.5 * scale, p.color);
        c.fill_round_rect(
            RectF::new(bx + bw - 1.2 * scale, by + bh * 0.3, 2.0 * scale, bh * 0.4),
            1.0 * scale,
            p.color,
        );
        let fill_max = bw - 6.0 * scale;
        let fw = (fill_max * (p.pct as f32 / 100.0)).max(2.0 * scale);
        c.fill_round_rect(
            RectF::new(bx + 2.0 * scale, by + 2.2 * scale, fw, bh - 4.4 * scale),
            1.2 * scale,
            p.color,
        );

        // Hover-only subtle ghost close pill
        if self.hovered {
            let xr = RectF::new(card.x + card.w - 28.0 * scale, card.y + (card_h - 20.0 * scale) * 0.5, 20.0 * scale, 20.0 * scale);
            c.fill_round_rect(xr, 6.0 * scale, theme.hover);
            draw_icon(
                &mut c.pixmap,
                IconKind::CloseX,
                xr.x + 4.5 * scale,
                xr.y + 4.5 * scale,
                11.0 * scale,
                theme.text_secondary,
            );
        }

        // Device name cleanly truncated
        let name_x = ib.x + ib.w + 11.0 * scale;
        let name_max_w = (bx - name_x - 8.0 * scale).max(40.0);
        let name_disp = c.truncate_text(&p.name, 13.2 * scale * ts, name_max_w, &c.fonts.semibold);
        c.draw_text_vcenter(
            &name_disp,
            name_x,
            card.y,
            card_h - 2.0,
            13.2 * scale * ts,
            theme.text,
            &c.fonts.semibold,
            None,
        );

        // Razor-thin 2px bottom progress hairline driven by the SINGLE shared clock
        if let Some(mask) = c.make_clip_mask(card, radius) {
            let ratio = (self.remaining_ms / TOTAL_MS).clamp(0.0, 1.0);
            let bar_h = (2.2 * scale).max(2.0);
            let bar_y = card.y + card.h - bar_h;
            c.fill_round_rect_masked(
                RectF::new(card.x, bar_y, card.w, bar_h),
                0.0,
                theme.divider,
                Some(&mask),
            );
            c.fill_round_rect_masked(
                RectF::new(card.x, bar_y, card.w * ratio, bar_h),
                0.0,
                p.color,
                Some(&mask),
            );
        }

        // Reuse base_x/base_y computed above for HyperGlass 1:1 alignment

        let (alpha, ox, oy) = match self.phase {
            ToastPhase::Entering => {
                let u = ease_out_back_soft(self.phase_t);
                let a = (self.phase_t * 1.4).clamp(0.0, 1.0);
                let (dx, dy) = match self.anim {
                    NotificationAnim::SpringSlide => {
                        let dir = if self.corner.is_right() { 1.0 } else { -1.0 };
                        ((1.0 - u) * 44.0 * scale * dir, 0.0)
                    }
                    NotificationAnim::MagneticPop => (0.0, (1.0 - u) * 10.0 * scale),
                    NotificationAnim::GravityLift => {
                        let dir = if self.corner.is_top() { -1.0 } else { 1.0 };
                        (0.0, (1.0 - u) * 32.0 * scale * dir)
                    }
                    NotificationAnim::MinimalFade => {
                        (0.0, (1.0 - ease_out_cubic(self.phase_t)) * 8.0 * scale)
                    }
                };
                (a, dx.round() as i32, dy.round() as i32)
            }
            ToastPhase::Visible => (1.0, 0, 0),
            ToastPhase::Exiting => {
                let e = ease_in_cubic(self.phase_t);
                let a = (1.0 - e).clamp(0.0, 1.0);
                let (dx, dy) = match self.anim {
                    NotificationAnim::SpringSlide => {
                        let dir = if self.corner.is_right() { 1.0 } else { -1.0 };
                        (e * 32.0 * scale * dir, 0.0)
                    }
                    NotificationAnim::GravityLift => {
                        let dir = if self.corner.is_top() { -1.0 } else { 1.0 };
                        (0.0, e * 22.0 * scale * dir)
                    }
                    _ => (0.0, e * 8.0 * scale),
                };
                (a, dx.round() as i32, dy.round() as i32)
            }
            ToastPhase::Hidden => (0.0, 0, 0),
        };

        let _ = self.owner_hwnd;
        let glass_spec = if gpu_glass {
            Some(GlassRenderSpec {
                card_rect: (card.x, card.y, card.w, card.h),
                corner_radius_px: radius,
                dpi_scale: scale,
                tint_rgb: [
                    theme.window.r as f32 / 255.0,
                    theme.window.g as f32 / 255.0,
                    theme.window.b as f32 / 255.0,
                ],
                params: theme.glass,
                kind: GlassSurfaceKind::Toast,
                embedded_in_dock_bar: false,
            })
        } else {
            None
        };
        present_window(self.hwnd, base_x + ox, base_y + oy, &c, alpha, glass_spec.as_ref());
    }

    pub fn is_click_on_close(&self, x_px: i32, y_px: i32) -> bool {
        let scale = get_window_dpi_scale(self.hwnd);
        let pad = SHADOW_PAD * scale;
        let card_w = BASE_W * scale;
        x_px as f32 >= pad + card_w - 30.0 * scale && (y_px as f32) >= pad
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

fn ease_out_back_soft(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    let s = 1.35;
    t * t * ((s + 1.0) * t + s) + 1.0
}

unsafe extern "system" fn toast_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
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
        return LRESULT(HTCLIENT as isize);
    }
    if msg == WM_LBUTTONUP {
        let x = (lparam.0 & 0xFFFF) as i16 as i32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
        let owner = TOAST_OWNER.load(std::sync::atomic::Ordering::Relaxed);
        if owner != 0 {
            let _ = PostMessageW(
                HWND(owner as *mut _),
                WM_TOAST_CLICKED,
                WPARAM(x as usize),
                LPARAM(y as isize),
            );
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
