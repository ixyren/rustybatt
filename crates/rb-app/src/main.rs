#![cfg_attr(not(test), windows_subsystem = "windows")]

mod flyout;
mod notifications;
mod system_bridge;

use flyout::{
    FlyoutPhase, FlyoutView, FlyoutWindow, GlassSlider, HitAction, INPUT_CAPTURE_LOST,
    INPUT_CHAR, INPUT_CLICK, INPUT_DEACTIVATE, INPUT_KEYDOWN, INPUT_MOUSEDOWN, INPUT_MOUSEMOVE,
    INPUT_WHEEL, WM_FLYOUT_INPUT,
};
use notifications::{ToastPayload, ToastWindow, WM_TOAST_CLICKED};
use rb_audio::{play_cue, SoundCue};
use rb_core::{
    AppConfig, DeviceKind, HistoryStore, HyperGlassConfig, HyperGlassParams, PowerState,
    ThemePalette, WirelessDevice,
};
use rb_dock::{
    acquire_live_glass_frame, find_rustyfiles_dock_geometry, get_window_dpi_scale,
    is_foreground_fullscreen_on_monitor, is_window_behind_rustyfiles_dock,
    refresh_live_glass_windows, DockGeometry, DockIsland, TrayFallback, WM_ISLAND_LEFT_CLICK,
    WM_ISLAND_RIGHT_CLICK, WM_TRAY_CALLBACK,
};
use rb_telemetry::{wake_monitor, TelemetryEngine, TelemetryReading};
use std::collections::HashMap;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetMessageW, KillTimer,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage,
    EVENT_SYSTEM_FOREGROUND, MSG, PM_REMOVE, WINDOW_EX_STYLE, WINDOW_STYLE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_DESTROY, WM_QUIT, WM_RBUTTONUP, WM_TIMER,
    WM_USER, WNDCLASSW,
};

const WM_WAKE_REFRESH: u32 = WM_USER + 201;
const WM_SHOW_EXISTING: u32 = WM_USER + 202;
const WM_POLL_COMPLETE: u32 = WM_USER + 203;
const WM_ZORDER_CHECK: u32 = WM_USER + 204;
const WM_QUIT_CLEAN: u32 = system_bridge::WM_QUIT_CLEAN;
const WM_ISLAND_HOVER_CHANGED: u32 = WM_USER + 103;
const TIMER_ANIM_ID: usize = 1;
const TIMER_POLL_ID: usize = 2;
const TIMER_RECHECK_ID: usize = 3;
const TIMER_ZORDER_ID: usize = 4;
const TIMER_GLASS_ID: usize = 5;

static HOOK_OWNER_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

unsafe extern "system" fn fg_event_hook(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    let owner = HOOK_OWNER_HWND.load(std::sync::atomic::Ordering::Relaxed);
    if owner != 0 {
        let _ = PostMessageW(HWND(owner as *mut _), WM_ZORDER_CHECK, WPARAM(0), LPARAM(0));
    }
}

static POLL_RESULT: Mutex<Option<(Vec<TelemetryReading>, bool)>> = Mutex::new(None);

struct AppState {
    config: AppConfig,
    history: HistoryStore,
    theme: ThemePalette,
    look_mtime: Option<SystemTime>,
    settings_mtime: Option<SystemTime>,
    telemetry: TelemetryEngine,
    devices: Vec<WirelessDevice>,
    dock_geom: Option<DockGeometry>,
    island: DockIsland,
    flyout: FlyoutWindow,
    toast: ToastWindow,
    tray_fallback: TrayFallback,
    anim_timer_active: bool,
    glass_timer_ms: u32,
    last_poll: Instant,
    poll_tx: mpsc::Sender<(HashMap<String, u8>, bool)>,
    poll_in_flight: bool,
    poll_pending: bool,
    poll_pending_alerts: bool,
    last_quiet: bool,
    alerted_low: HashMap<String, u8>, // device id -> lowest tier already notified (20, 10)
    alerted_full: HashMap<String, bool>,
    toast_demo_idx: usize,
    autostart: bool,
}

static APP_STATE: Mutex<Option<AppStatePtr>> = Mutex::new(None);
struct AppStatePtr(*mut AppState);
unsafe impl Send for AppStatePtr {}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--uninstall") {
        system_bridge::run_uninstall();
        return;
    }

    if args.iter().any(|a| a == "--diag") {
        run_diag();
        return;
    }

    // Parse optional RustyFiles launcher hint `--theme <light|dark|black>` (ignored otherwise).
    let cli_theme_hint: Option<String> = args
        .windows(2)
        .find(|w| w[0] == "--theme")
        .map(|w| w[1].to_lowercase());
    if let Some(ref hint) = cli_theme_hint {
        std::env::set_var("RUSTYBATT_CLI_THEME", hint);
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let _mutex = CreateMutexW(None, true, w!("Local\\RustyBattSingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(existing) = FindWindowW(w!("RustyBattOwnerClass"), None) {
                if !existing.0.is_null() {
                    let _ = PostMessageW(existing, WM_SHOW_EXISTING, WPARAM(0), LPARAM(0));
                }
            }
            return;
        }
    }

    let ico_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("rustybatt.ico")))
        .filter(|p| p.exists());
    system_bridge::ensure_aumid_registered(ico_path.as_ref());

    unsafe {
        let hinst = GetModuleHandleW(None).expect("hinstance");
        let class_name = w!("RustyBattOwnerClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(owner_wndproc),
            hInstance: hinst.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let owner_hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            HWND(-3isize as *mut _),
            None,
            hinst,
            None,
        )
        .expect("owner hwnd");

        let mut config = AppConfig::load();
        let mut history = HistoryStore::load();
        let theme = ThemePalette::for_config(&config);
        let look_mtime = ThemePalette::rustyfiles_look_mtime();
        let settings_mtime = HyperGlassParams::rustyfiles_settings_mtime();
        let telemetry = TelemetryEngine::new();
        // Instant startup (< 5 ms): show cached history immediately while background worker polls live!
        let mut devices = telemetry.merge_readings(Vec::new(), &mut config, &mut history);
        for d in &mut devices {
            if d.last_seen_unix > 0 {
                d.state = PowerState::Sleeping;
            }
        }

        let (poll_tx, poll_rx) = mpsc::channel::<(HashMap<String, u8>, bool)>();
        let worker_hwnd_raw = owner_hwnd.0 as isize;
        std::thread::Builder::new()
            .name("rb-telemetry".into())
            .spawn(move || {
                let engine = TelemetryEngine::new();
                while let Ok((cached_pct, check_alerts)) = poll_rx.recv() {
                    let readings = engine.collect_readings(&cached_pct);
                    if let Ok(mut slot) = POLL_RESULT.lock() {
                        *slot = Some((readings, check_alerts));
                    }
                    let _ = PostMessageW(
                        HWND(worker_hwnd_raw as *mut _),
                        WM_POLL_COMPLETE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            })
            .ok();

        let island = DockIsland::create(owner_hwnd).expect("dock island");
        let flyout = FlyoutWindow::create(owner_hwnd).expect("flyout");
        let toast = ToastWindow::create(owner_hwnd).expect("toast");
        let tray_fallback = TrayFallback::new(owner_hwnd);
        let dock_geom = find_rustyfiles_dock_geometry();
        let autostart = system_bridge::is_autostart_enabled();

        let mut state = Box::new(AppState {
            config,
            history,
            theme,
            look_mtime,
            settings_mtime,
            telemetry,
            devices,
            dock_geom,
            island,
            flyout,
            toast,
            tray_fallback,
            anim_timer_active: false,
            glass_timer_ms: 0,
            last_poll: Instant::now(),
            poll_tx,
            poll_in_flight: false,
            poll_pending: false,
            poll_pending_alerts: false,
            last_quiet: false,
            alerted_low: HashMap::new(),
            alerted_full: HashMap::new(),
            toast_demo_idx: 0,
            autostart,
        });

        state.last_quiet = state.is_fullscreen_quiet();
        state.refresh_dock_and_tray();
        state.sync_glass_timer(owner_hwnd);
        state.request_poll(false);
        let raw_ptr = Box::into_raw(state);
        *APP_STATE.lock().unwrap() = Some(AppStatePtr(raw_ptr));

        wake_monitor::spawn(owner_hwnd.0 as isize, WM_WAKE_REFRESH);
        HOOK_OWNER_HWND.store(owner_hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
        let fg_hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(fg_event_hook),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let _ = SetTimer(owner_hwnd, TIMER_POLL_ID, 500, None);

        let mut msg = MSG::default();
        'main_loop: loop {
            let animating = APP_STATE
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|p| (*p.0).anim_timer_active))
                .unwrap_or(false);

            if animating {
                // Drain all pending input/system messages before rendering one VSync frame
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        break 'main_loop;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                with_state(|st| {
                    if st.theme.is_glass {
                        let hwnds = st.visible_glass_hwnds();
                        let _ = acquire_live_glass_frame(&hwnds);
                    }
                    let (flyout_anim, removed_ids) = st.flyout.tick(
                        &st.devices,
                        &st.config,
                        &st.theme,
                        st.autostart,
                    );
                    if !removed_ids.is_empty() {
                        st.devices.retain(|d| !removed_ids.contains(&d.id));
                        st.refresh_dock_and_tray();
                    }
                    let toast_anim = st.toast.tick(&st.theme);
                    if !flyout_anim && !toast_anim {
                        st.stop_anim_timer(owner_hwnd);
                    }
                });

                if DwmFlush().is_err() {
                    std::thread::sleep(Duration::from_millis(8));
                }
            } else {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    break 'main_loop;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        // Cleanup
        if !fg_hook.0.is_null() {
            let _ = UnhookWinEvent(fg_hook);
        }
        let _ = KillTimer(owner_hwnd, TIMER_ANIM_ID);
        let _ = KillTimer(owner_hwnd, TIMER_POLL_ID);
        let _ = KillTimer(owner_hwnd, TIMER_ZORDER_ID);
        let _ = KillTimer(owner_hwnd, TIMER_GLASS_ID);
        if let Some(p) = APP_STATE.lock().unwrap().take() {
            drop(Box::from_raw(p.0));
        }
    }
}

fn with_state<F: FnOnce(&mut AppState)>(f: F) {
    let ptr = APP_STATE.lock().ok().and_then(|g| g.as_ref().map(|p| p.0));
    if let Some(p) = ptr {
        unsafe { f(&mut *p) }
    }
}

impl AppState {
    fn ensure_anim_timer(&mut self, owner: HWND) {
        self.anim_timer_active = true;
        self.sync_glass_timer(owner);
    }

    fn stop_anim_timer(&mut self, owner: HWND) {
        self.anim_timer_active = false;
        self.sync_glass_timer(owner);
    }

    fn visible_glass_hwnds(&self) -> Vec<HWND> {
        let mut out = Vec::with_capacity(3);
        if self.island.is_visible() {
            out.push(self.island.hwnd);
        }
        if self.flyout.phase != FlyoutPhase::Hidden {
            out.push(self.flyout.hwnd);
        }
        if self.toast.is_active() {
            out.push(self.toast.hwnd);
        }
        out
    }

    fn sync_glass_timer(&mut self, owner: HWND) {
        let desired_ms = if !self.theme.is_glass || self.anim_timer_active {
            0
        } else if self.flyout.phase != FlyoutPhase::Hidden || self.toast.is_active() {
            25
        } else if self.island.is_visible() {
            50
        } else {
            0
        };
        if desired_ms != self.glass_timer_ms {
            self.glass_timer_ms = desired_ms;
            unsafe {
                if desired_ms == 0 {
                    let _ = KillTimer(owner, TIMER_GLASS_ID);
                } else {
                    let _ = SetTimer(owner, TIMER_GLASS_ID, desired_ms, None);
                }
            }
        }
    }

    fn is_fullscreen_quiet(&self) -> bool {
        if !self.config.quiet_in_games {
            return false;
        }
        if let Some(g) = self.dock_geom {
            return is_foreground_fullscreen_on_monitor(g.band_rect);
        }
        false
    }

    fn check_zorder(&self) {
        if self.is_fullscreen_quiet() && !self.flyout.is_open_or_opening() {
            return;
        }
        if self.island.is_visible() && is_window_behind_rustyfiles_dock(self.island.hwnd) {
            self.island.ensure_above_dock();
            if self.flyout.phase != FlyoutPhase::Hidden {
                self.flyout.ensure_on_top();
            }
            if self.toast.is_active() {
                self.toast.ensure_on_top();
            }
        }
    }

    fn refresh_dock_and_tray(&mut self) {
        self.dock_geom = find_rustyfiles_dock_geometry();
        let lowest = self
            .devices
            .iter()
            .filter(|d| d.show_in_dock && d.state != PowerState::Disconnected)
            .filter_map(|d| d.battery_pct)
            .min();
        let tip_parts: Vec<String> = self
            .devices
            .iter()
            .filter(|d| {
                d.show_in_dock && (d.state != PowerState::Disconnected || d.last_seen_unix > 0)
            })
            .map(|d| match (d.state, d.battery_pct) {
                (PowerState::Disconnected, _) => format!("{}: Desconectado", d.display_name()),
                (_, Some(p)) => format!("{}: {}%", d.display_name(), p),
                (_, None) => format!("{}: Sin reporte", d.display_name()),
            })
            .collect();
        let tip = if tip_parts.is_empty() {
            "RustyBatt".to_string()
        } else {
            tip_parts.join(" · ")
        };

        if let Some(geom) = self.dock_geom {
            let quiet = self.is_fullscreen_quiet();
            if quiet && !self.flyout.is_open_or_opening() {
                self.island.set_visible(false);
            } else {
                let dpi = get_window_dpi_scale(self.island.hwnd);
                let vis: Vec<&WirelessDevice> = self
                    .devices
                    .iter()
                    .filter(|d| {
                        d.show_in_dock
                            && (d.state != PowerState::Disconnected || d.last_seen_unix > 0)
                    })
                    .collect();
                self.island.update_visual(
                    &vis,
                    self.config.tray_style,
                    self.config.dock_slot,
                    &self.theme,
                    &geom,
                    dpi,
                    self.flyout.is_open_or_opening(),
                );
                self.island.set_visible(true);
            }
            if !geom.is_rustyfiles {
                self.tray_fallback.update(lowest, &tip, &self.theme);
            }
        } else {
            self.island.set_visible(false);
            self.tray_fallback.update(lowest, &tip, &self.theme);
        }
    }

    fn request_poll(&mut self, check_alerts: bool) {
        if self.poll_in_flight {
            self.poll_pending = true;
            self.poll_pending_alerts |= check_alerts;
            return;
        }
        let cached_pct: HashMap<String, u8> = self
            .history
            .devices
            .iter()
            .filter_map(|(id, rec)| rec.last_battery_pct.map(|p| (id.clone(), p)))
            .collect();
        self.poll_in_flight = true;
        self.last_poll = Instant::now();
        let _ = self.poll_tx.send((cached_pct, check_alerts));
    }

    fn apply_poll_result(&mut self, owner: HWND, readings: Vec<TelemetryReading>, check_alerts: bool) {
        self.poll_in_flight = false;
        let new_devs = self
            .telemetry
            .merge_readings(readings, &mut self.config, &mut self.history);
        let _ = self.history.save();
        self.devices = new_devs;
        self.last_poll = Instant::now();

        if check_alerts {
            self.evaluate_alerts(owner);
        }
        self.refresh_dock_and_tray();
        if self.flyout.phase != FlyoutPhase::Hidden {
            self.flyout.update_anchor(self.island.current_rect());
            self.flyout
                .render(&self.devices, &self.config, &self.theme, self.autostart);
        }

        if self.poll_pending {
            let pending_alerts = self.poll_pending_alerts;
            self.poll_pending = false;
            self.poll_pending_alerts = false;
            self.request_poll(pending_alerts);
        }
    }

    fn evaluate_alerts(&mut self, owner: HWND) {
        let dock_rect = self
            .dock_geom
            .map(|g| g.band_rect)
            .unwrap_or(RECT { left: 0, top: 1392, right: 2560, bottom: 1440 });
        let quiet = self.is_fullscreen_quiet();

        let alerts_to_show: Vec<ToastPayload> = self
            .devices
            .iter()
            .filter_map(|d| {
                let pct = d.battery_pct?;
                if d.state == PowerState::Disconnected {
                    return None;
                }
                if d.state == PowerState::Charging {
                    if self.config.notify_full && pct == 100 {
                        if !self.alerted_full.get(&d.id).copied().unwrap_or(false) {
                            self.alerted_full.insert(d.id.clone(), true);
                            return Some(ToastPayload {
                                kind: d.effective_kind(),
                                name: d.display_name().to_string(),
                                pct: 100,
                                color: self.theme.accent,
                                cue: SoundCue::ChargeComplete,
                                title_prefix: "Carga completa",
                            });
                        }
                    } else if pct < 95 {
                        self.alerted_full.insert(d.id.clone(), false);
                    }
                    self.alerted_low.remove(&d.id);
                    return None;
                }
                // Active / Sleeping discharge thresholds
                self.alerted_full.insert(d.id.clone(), false);
                let prev_tier = self.alerted_low.get(&d.id).copied().unwrap_or(101);
                if pct <= self.config.critical_threshold && prev_tier > self.config.critical_threshold {
                    self.alerted_low.insert(d.id.clone(), self.config.critical_threshold);
                    return Some(ToastPayload {
                        kind: d.effective_kind(),
                        name: d.display_name().to_string(),
                        pct,
                        color: self.theme.danger,
                        cue: SoundCue::CriticalBattery,
                        title_prefix: "Batería crítica",
                    });
                } else if pct <= self.config.low_threshold && prev_tier > self.config.low_threshold {
                    self.alerted_low.insert(d.id.clone(), self.config.low_threshold);
                    return Some(ToastPayload {
                        kind: d.effective_kind(),
                        name: d.display_name().to_string(),
                        pct,
                        color: self.theme.danger,
                        cue: SoundCue::LowBattery,
                        title_prefix: "Batería baja",
                    });
                } else if pct > self.config.low_threshold + 5 {
                    self.alerted_low.remove(&d.id);
                }
                None
            })
            .collect();

        if let Some(first) = alerts_to_show.into_iter().next() {
            self.toast.show(
                first,
                self.config.toast_corner,
                self.config.toast_anim,
                self.config.sound_pack,
                self.config.sound_volume_pct,
                quiet,
                dock_rect,
                &self.theme,
            );
            self.ensure_anim_timer(owner);
        }
    }

    fn trigger_test_alert(&mut self, owner: HWND) {
        let samples = [
            ToastPayload {
                kind: DeviceKind::Gamepad,
                name: "GameSir G7 Pro".into(),
                pct: 16,
                color: self.theme.danger,
                cue: SoundCue::LowBattery,
                title_prefix: "Batería baja",
            },
            ToastPayload {
                kind: DeviceKind::Earbuds,
                name: "Redmi Buds 6 Play".into(),
                pct: 100,
                color: self.theme.accent,
                cue: SoundCue::ChargeComplete,
                title_prefix: "Carga completa",
            },
            ToastPayload {
                kind: DeviceKind::Mouse,
                name: "VXE NordicMouse 1K".into(),
                pct: 9,
                color: self.theme.danger,
                cue: SoundCue::CriticalBattery,
                title_prefix: "Batería crítica",
            },
        ];
        let payload = samples[self.toast_demo_idx % samples.len()].clone();
        self.toast_demo_idx += 1;
        let dock_rect = self
            .dock_geom
            .map(|g| g.band_rect)
            .unwrap_or(RECT { left: 0, top: 1392, right: 2560, bottom: 1440 });
        self.toast.show(
            payload,
            self.config.toast_corner,
            self.config.toast_anim,
            self.config.sound_pack,
            self.config.sound_volume_pct,
            false,
            dock_rect,
            &self.theme,
        );
        self.ensure_anim_timer(owner);
    }

    fn handle_action(&mut self, owner: HWND, action: HitAction) {
        match action {
            HitAction::Refresh => {
                self.request_poll(false);
            }
            HitAction::OpenSettings => {
                self.flyout.set_view(FlyoutView::Settings);
                self.ensure_anim_timer(owner);
            }
            HitAction::BackToDevices => {
                self.flyout.set_view(FlyoutView::Devices);
                self.ensure_anim_timer(owner);
            }
            HitAction::QuitApp => unsafe {
                PostQuitMessage(0);
            },
            HitAction::ToggleCard(id) => {
                self.flyout.toggle_expand(&id);
                self.ensure_anim_timer(owner);
            }
            HitAction::StartRename(id) => {
                if let Some(d) = self.devices.iter().find(|x| x.id == id) {
                    self.flyout.edit_buf = d.display_name().to_string();
                    self.flyout.editing_id = Some(id);
                    self.flyout
                        .render(&self.devices, &self.config, &self.theme, self.autostart);
                }
            }
            HitAction::SaveRename(id) => {
                let val = self.flyout.edit_buf.trim().to_string();
                if !val.is_empty() {
                    if let Some(d) = self.devices.iter_mut().find(|x| x.id == id) {
                        if val == d.detected_name {
                            d.alias = None;
                            self.config.device_aliases.remove(&id);
                        } else {
                            d.alias = Some(val.clone());
                            self.config.device_aliases.insert(id.clone(), val);
                        }
                    }
                    let _ = self.config.save();
                }
                self.flyout.editing_id = None;
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::ResetRename(id) => {
                self.config.device_aliases.remove(&id);
                let _ = self.config.save();
                if let Some(d) = self.devices.iter_mut().find(|x| x.id == id) {
                    d.alias = None;
                }
                self.flyout.editing_id = None;
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::ToggleDockVisibility(id) => {
                if let Some(d) = self.devices.iter_mut().find(|x| x.id == id) {
                    d.show_in_dock = !d.show_in_dock;
                    if d.show_in_dock {
                        self.config.hidden_from_dock.remove(&id);
                    } else {
                        self.config.hidden_from_dock.insert(id.clone());
                    }
                    let _ = self.config.save();
                }
                self.refresh_dock_and_tray();
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::DeleteDisconnected(id) => {
                self.config.dismissed_disconnected.insert(id.clone());
                self.config.hidden_from_dock.remove(&id);
                self.history.remove(&id);
                let _ = self.config.save();
                let _ = self.history.save();
                self.flyout.start_remove_animation(&id);
                self.ensure_anim_timer(owner);
            }
            HitAction::CycleTheme => {
                self.config.theme_mode = self.config.theme_mode.next();
                self.theme = ThemePalette::for_config(&self.config);
                let _ = self.config.save();
                self.refresh_dock_and_tray();
                self.sync_glass_timer(owner);
                self.ensure_anim_timer(owner);
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::SyncGlassFromRustyFiles => {
                self.config.hyperglass = HyperGlassConfig::from_rustyfiles();
                self.theme = ThemePalette::for_config(&self.config);
                let _ = self.config.save();
                self.refresh_dock_and_tray();
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::CycleTrayStyle => {
                self.config.tray_style = self.config.tray_style.next();
                let _ = self.config.save();
                self.refresh_dock_and_tray();
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::CycleDockSlot => {
                self.config.dock_slot = self.config.dock_slot.next();
                let _ = self.config.save();
                self.refresh_dock_and_tray();
                self.flyout.update_anchor(self.island.current_rect());
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::CycleToastCorner => {
                self.config.toast_corner = self.config.toast_corner.next();
                let _ = self.config.save();
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
                self.trigger_test_alert(owner);
            }
            HitAction::CycleToastAnim => {
                self.config.toast_anim = self.config.toast_anim.next();
                let _ = self.config.save();
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
                self.trigger_test_alert(owner);
            }
            HitAction::CycleFlyoutAnim => {
                self.config.flyout_anim = self.config.flyout_anim.next();
                let _ = self.config.save();
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::CyclePollInterval => {
                self.config.poll_interval_secs = self.config.next_poll_interval();
                let _ = self.config.save();
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
                self.request_poll(false);
            }
            HitAction::CycleSoundPack => {
                self.config.sound_pack = self.config.sound_pack.next();
                let _ = self.config.save();
                play_cue(
                    self.config.sound_pack,
                    SoundCue::DeviceWake,
                    self.config.sound_volume_pct,
                );
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::PreviewSoundLow => {
                play_cue(
                    self.config.sound_pack,
                    SoundCue::LowBattery,
                    self.config.sound_volume_pct,
                );
            }
            HitAction::PreviewSoundCritical => {
                play_cue(
                    self.config.sound_pack,
                    SoundCue::CriticalBattery,
                    self.config.sound_volume_pct,
                );
            }
            HitAction::PreviewSoundFull => {
                play_cue(
                    self.config.sound_pack,
                    SoundCue::ChargeComplete,
                    self.config.sound_volume_pct,
                );
            }
            HitAction::ToggleQuietInGames => {
                self.config.quiet_in_games = !self.config.quiet_in_games;
                let _ = self.config.save();
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::ToggleAutostart => {
                self.autostart = !self.autostart;
                system_bridge::set_autostart(self.autostart);
                self.flyout
                    .render(&self.devices, &self.config, &self.theme, self.autostart);
            }
            HitAction::TestAlert => {
                self.trigger_test_alert(owner);
            }
        }
    }
}

unsafe extern "system" fn owner_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ISLAND_LEFT_CLICK | WM_SHOW_EXISTING => {
            with_state(|st| {
                if st.flyout.is_open_or_opening() {
                    st.flyout.close();
                    st.ensure_anim_timer(hwnd);
                } else if !st.flyout.closed_just_now() {
                    st.refresh_dock_and_tray();
                    st.flyout.open(
                        FlyoutView::Devices,
                        st.island.current_rect(),
                        &st.devices,
                        &st.config,
                        &st.theme,
                        st.autostart,
                    );
                    st.ensure_anim_timer(hwnd);
                }
                st.refresh_dock_and_tray();
            });
            LRESULT(0)
        }
        WM_ISLAND_RIGHT_CLICK => {
            with_state(|st| {
                st.refresh_dock_and_tray();
                st.flyout.open(
                    FlyoutView::Settings,
                    st.island.current_rect(),
                    &st.devices,
                    &st.config,
                    &st.theme,
                    st.autostart,
                );
                st.ensure_anim_timer(hwnd);
            });
            LRESULT(0)
        }
        WM_ISLAND_HOVER_CHANGED => {
            with_state(|st| st.refresh_dock_and_tray());
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP {
                let _ = PostMessageW(hwnd, WM_ISLAND_LEFT_CLICK, WPARAM(0), LPARAM(0));
            } else if ev == WM_RBUTTONUP {
                let _ = PostMessageW(hwnd, WM_ISLAND_RIGHT_CLICK, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_TOAST_CLICKED => {
            with_state(|st| {
                let x = wparam.0 as i32;
                let y = lparam.0 as i32;
                if st.toast.is_click_on_close(x, y) {
                    st.toast.dismiss();
                    st.ensure_anim_timer(hwnd);
                } else {
                    st.toast.dismiss();
                    st.flyout.open(
                        FlyoutView::Devices,
                        st.island.current_rect(),
                        &st.devices,
                        &st.config,
                        &st.theme,
                        st.autostart,
                    );
                    st.ensure_anim_timer(hwnd);
                }
            });
            LRESULT(0)
        }
        WM_FLYOUT_INPUT => {
            with_state(|st| match wparam.0 {
                INPUT_MOUSEDOWN => {
                    let x = (lparam.0 & 0xFFFF) as i16 as f32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                    if let Some((slider, val)) = st.flyout.start_slider_drag(x, y) {
                        apply_glass_slider(&mut st.config.hyperglass, slider, val);
                        st.theme = ThemePalette::for_config(&st.config);
                        st.refresh_dock_and_tray();
                        st.flyout
                            .render(&st.devices, &st.config, &st.theme, st.autostart);
                    } else {
                        st.flyout.set_pressed(Some((x, y)));
                        st.flyout
                            .render(&st.devices, &st.config, &st.theme, st.autostart);
                    }
                }
                INPUT_CLICK => {
                    st.flyout.set_pressed(None);
                    if st.flyout.end_slider_drag() {
                        let _ = st.config.save();
                        st.flyout
                            .render(&st.devices, &st.config, &st.theme, st.autostart);
                        return;
                    }
                    let x = (lparam.0 & 0xFFFF) as i16 as f32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                    if let Some(act) = st.flyout.hit_test(x, y) {
                        st.handle_action(hwnd, act);
                    } else {
                        st.flyout
                            .render(&st.devices, &st.config, &st.theme, st.autostart);
                    }
                }
                INPUT_CAPTURE_LOST => {
                    st.flyout.set_pressed(None);
                    if st.flyout.end_slider_drag() {
                        let _ = st.config.save();
                        st.flyout
                            .render(&st.devices, &st.config, &st.theme, st.autostart);
                    }
                }
                INPUT_MOUSEMOVE => {
                    let x = (lparam.0 & 0xFFFF) as i16 as f32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                    if let Some((slider, val)) = st.flyout.update_slider_drag(x) {
                        if apply_glass_slider(&mut st.config.hyperglass, slider, val) {
                            st.theme = ThemePalette::for_config(&st.config);
                            st.refresh_dock_and_tray();
                            st.flyout
                                .render(&st.devices, &st.config, &st.theme, st.autostart);
                        }
                        return;
                    }
                    if st.flyout.set_hover(x, y)
                        && st.flyout.phase == FlyoutPhase::Open
                        && !st.anim_timer_active
                    {
                        st.flyout
                            .render(&st.devices, &st.config, &st.theme, st.autostart);
                    }
                }
                INPUT_WHEEL => {
                    let delta = lparam.0 as i16;
                    st.flyout.on_wheel(delta, &st.devices);
                    st.flyout
                        .render(&st.devices, &st.config, &st.theme, st.autostart);
                }
                INPUT_DEACTIVATE => {
                    st.flyout.set_pressed(None);
                    if st.flyout.editing_id.is_none() && !st.flyout.is_dragging_slider() {
                        st.flyout.close();
                        st.ensure_anim_timer(hwnd);
                        st.refresh_dock_and_tray();
                    }
                }
                INPUT_CHAR => {
                    if st.flyout.editing_id.is_some() {
                        let ch_code = lparam.0 as u32;
                        if let Some(ch) = char::from_u32(ch_code) {
                            if !ch.is_control() && st.flyout.edit_buf.chars().count() < 32 {
                                st.flyout.edit_buf.push(ch);
                                st.flyout.render(&st.devices, &st.config, &st.theme, st.autostart);
                            }
                        }
                    }
                }
                INPUT_KEYDOWN => {
                    let vk = lparam.0 as u16;
                    if let Some(id) = st.flyout.editing_id.clone() {
                        if vk == VK_BACK.0 {
                            st.flyout.edit_buf.pop();
                            st.flyout.render(&st.devices, &st.config, &st.theme, st.autostart);
                        } else if vk == VK_RETURN.0 {
                            st.handle_action(hwnd, HitAction::SaveRename(id));
                        } else if vk == VK_ESCAPE.0 {
                            st.flyout.editing_id = None;
                            st.flyout.render(&st.devices, &st.config, &st.theme, st.autostart);
                        }
                    } else if vk == VK_ESCAPE.0 {
                        if st.flyout.view == FlyoutView::Settings {
                            st.flyout.set_view(FlyoutView::Devices);
                            st.ensure_anim_timer(hwnd);
                        } else {
                            st.flyout.close();
                            st.ensure_anim_timer(hwnd);
                        }
                    }
                }
                _ => {}
            });
            LRESULT(0)
        }
        WM_WAKE_REFRESH => {
            with_state(|st| {
                st.request_poll(true);
                unsafe {
                    let _ = SetTimer(hwnd, TIMER_RECHECK_ID, 2200, None);
                }
            });
            LRESULT(0)
        }
        WM_POLL_COMPLETE => {
            let maybe = POLL_RESULT.lock().ok().and_then(|mut g| g.take());
            if let Some((readings, check_alerts)) = maybe {
                with_state(|st| {
                    st.apply_poll_result(hwnd, readings, check_alerts);
                });
            }
            LRESULT(0)
        }
        WM_ZORDER_CHECK => {
            with_state(|st| {
                st.check_zorder();
                if st.theme.is_glass && !st.anim_timer_active {
                    st.refresh_dock_and_tray();
                }
            });
            unsafe {
                let _ = SetTimer(hwnd, TIMER_ZORDER_ID, 100, None);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_GLASS_ID {
                with_state(|st| {
                    if st.theme.is_glass && !st.anim_timer_active {
                        let hwnds = st.visible_glass_hwnds();
                        let _ = refresh_live_glass_windows(&hwnds);
                    }
                });
            } else if wparam.0 == TIMER_ANIM_ID {
                with_state(|st| {
                    let (flyout_anim, removed_ids) = st.flyout.tick(
                        &st.devices,
                        &st.config,
                        &st.theme,
                        st.autostart,
                    );
                    if !removed_ids.is_empty() {
                        st.devices.retain(|d| !removed_ids.contains(&d.id));
                        st.refresh_dock_and_tray();
                    }
                    let toast_anim = st.toast.tick(&st.theme);
                    if !flyout_anim && !toast_anim {
                        st.stop_anim_timer(hwnd);
                    }
                });
            } else if wparam.0 == TIMER_POLL_ID {
                with_state(|st| {
                    let mut need_redraw = false;

                    // Hot-reload RustyFiles look.json and settings.toml (HyperGlass sliders) changes
                    let l_mtime = ThemePalette::rustyfiles_look_mtime();
                    let s_mtime = HyperGlassParams::rustyfiles_settings_mtime();
                    if l_mtime != st.look_mtime || s_mtime != st.settings_mtime {
                        st.look_mtime = l_mtime;
                        st.settings_mtime = s_mtime;
                        if st.config.theme_mode == rb_core::ThemeMode::RustyFilesSync
                            || st.config.theme_mode == rb_core::ThemeMode::HyperGlass
                        {
                            st.theme = ThemePalette::for_config(&st.config);
                            need_redraw = true;
                            if st.flyout.phase != FlyoutPhase::Hidden {
                                st.flyout.render(
                                    &st.devices,
                                    &st.config,
                                    &st.theme,
                                    st.autostart,
                                );
                            }
                        }
                    }

                    // Only redraw Dock Island when RustyFiles Dock geometry or fullscreen state changed
                    let new_geom = find_rustyfiles_dock_geometry();
                    if !same_dock_geom(st.dock_geom, new_geom) {
                        need_redraw = true;
                    }
                    let new_quiet = st.is_fullscreen_quiet();
                    if new_quiet != st.last_quiet {
                        st.last_quiet = new_quiet;
                        need_redraw = true;
                    }
                    if need_redraw {
                        st.refresh_dock_and_tray();
                    } else {
                        // Zero-redraw fast Z-order guard against RustyFiles raising its dock above us
                        st.check_zorder();
                    }
                    st.sync_glass_timer(hwnd);

                    // Periodic non-blocking async telemetry poll
                    if st.last_poll.elapsed() >= Duration::from_secs(st.config.poll_interval_secs.max(2)) {
                        st.request_poll(true);
                    }
                });
            } else if wparam.0 == TIMER_ZORDER_ID {
                unsafe {
                    let _ = KillTimer(hwnd, TIMER_ZORDER_ID);
                }
                with_state(|st| st.check_zorder());
            } else if wparam.0 == TIMER_RECHECK_ID {
                unsafe {
                    let _ = KillTimer(hwnd, TIMER_RECHECK_ID);
                }
                with_state(|st| {
                    st.request_poll(true);
                });
            }
            LRESULT(0)
        }
        WM_QUIT_CLEAN | WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn apply_glass_slider(hg: &mut HyperGlassConfig, slider: GlassSlider, val: u8) -> bool {
    let slot = match slider {
        GlassSlider::Frost => &mut hg.frost,
        GlassSlider::Refraction => &mut hg.refraction,
        GlassSlider::Tint => &mut hg.tint,
        GlassSlider::Saturation => &mut hg.saturation,
        GlassSlider::Surface => &mut hg.surface,
    };
    if *slot != val {
        *slot = val;
        true
    } else {
        false
    }
}

fn same_rect(a: RECT, b: RECT) -> bool {
    a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
}

fn same_opt_rect(a: Option<RECT>, b: Option<RECT>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => same_rect(x, y),
        (None, None) => true,
        _ => false,
    }
}

fn same_dock_geom(a: Option<DockGeometry>, b: Option<DockGeometry>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            x.is_rustyfiles == y.is_rustyfiles
                && x.is_thin == y.is_thin
                && x.fallback_anchor_right_x == y.fallback_anchor_right_x
                && same_rect(x.band_rect, y.band_rect)
                && same_opt_rect(x.left_gap, y.left_gap)
                && same_opt_rect(x.right_gap, y.right_gap)
        }
        (None, None) => true,
        _ => false,
    }
}

fn run_diag() {
    // Attach to parent console so `--diag` prints cleanly in PowerShell even with GUI subsystem
    unsafe {
        use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }

    let t0 = Instant::now();
    let mut cfg = AppConfig::load();
    let mut hist = HistoryStore::load();
    let theme = ThemePalette::for_config(&cfg);
    let geom = find_rustyfiles_dock_geometry();
    let engine = TelemetryEngine::new();
    let devs = engine.poll(&mut cfg, &mut hist);
    let elapsed_ms = t0.elapsed().as_millis();

    let mut report = String::new();
    report.push_str("=== RustyBatt Diagnostics ===\n");
    report.push_str(&format!("Poll time: {} ms\n", elapsed_ms));
    report.push_str(&format!(
        "Theme: {:?} | window=#{:02X}{:02X}{:02X} accent=#{:02X}{:02X}{:02X}\n",
        cfg.theme_mode,
        theme.window.r, theme.window.g, theme.window.b,
        theme.accent.r, theme.accent.g, theme.accent.b
    ));
    match geom {
        Some(g) => report.push_str(&format!(
            "Dock: rustyfiles={} thin={} band=[{},{},{},{}] left_gap={:?} right_gap={:?}\n",
            g.is_rustyfiles,
            g.is_thin,
            g.band_rect.left, g.band_rect.top, g.band_rect.right, g.band_rect.bottom,
            g.left_gap.map(|r| (r.left, r.top, r.right, r.bottom)),
            g.right_gap.map(|r| (r.left, r.top, r.right, r.bottom)),
        )),
        None => report.push_str("Dock: none detected\n"),
    }
    report.push_str(&format!("Detected devices ({}):\n", devs.len()));
    for d in &devs {
        report.push_str(&format!(
            "  - [{}] {} | {} | {:?}% | {} | id={}\n",
            d.effective_kind().category_es(),
            d.display_name(),
            d.subtitle_es(),
            d.battery_pct,
            d.state_label_es(),
            d.id
        ));
    }

    // Write directly to stdout handle + diag file in APPDATA for reliable PowerShell capture
    print!("{report}");
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let dir = std::path::PathBuf::from(local).join("RustyBatt");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("diag.txt"), &report);
    }
}
