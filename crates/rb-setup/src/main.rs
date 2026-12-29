#![cfg_attr(not(test), windows_subsystem = "windows")]

use rb_core::{ColorRgba, ThemePalette};
use rb_dock::{get_monitor_work_rect, get_window_dpi_scale, present_layered_window};
use rb_icons::{draw_icon, generate_ico_bytes, Canvas, IconKind, RectF};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, LoadCursorW, PostQuitMessage,
    RegisterClassW, SendMessageW, ShowWindow, TranslateMessage, HTCAPTION, IDC_ARROW, MSG,
    SW_SHOW, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCLBUTTONDOWN, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_TOPMOST, WS_POPUP,
};

const AUMID: &str = "RustyBatt.WirelessBattery";
const PAYLOAD_EXE: &[u8] = include_bytes!("../../../target/release/RustyBatt.exe");

const BASE_W: f32 = 420.0;
const BASE_H: f32 = 316.0;
const SHADOW_PAD: f32 = 16.0;

struct SetupState {
    hwnd: HWND,
    autostart: bool,
    start_shortcut: bool,
    close_battray: bool,
    hover_pt: Option<(f32, f32)>,
    status_text: Option<String>,
    done: bool,
    rects: SetupRects,
}

#[derive(Default)]
struct SetupRects {
    close: RectF,
    opt_autostart: RectF,
    opt_shortcut: RectF,
    opt_battray: RectF,
    install_btn: RectF,
    header_drag: RectF,
}

static SETUP_STATE: Mutex<Option<SetupPtr>> = Mutex::new(None);
struct SetupPtr(*mut SetupState);
unsafe impl Send for SetupPtr {}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--silent") {
        let _ = perform_install(true, true, false, false);
        return;
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let hinst = GetModuleHandleW(None).expect("hinst");
        let cls = w!("RustyBattSetupClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(setup_wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: cls,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_LAYERED,
            cls,
            w!("RustyBatt"),
            WS_POPUP,
            0,
            0,
            452,
            348,
            None,
            None,
            hinst,
            None,
        )
        .expect("setup hwnd");

        let mut st = Box::new(SetupState {
            hwnd,
            autostart: true,
            start_shortcut: true,
            close_battray: true,
            hover_pt: None,
            status_text: None,
            done: false,
            rects: SetupRects::default(),
        });
        st.render();
        let _ = ShowWindow(hwnd, SW_SHOW);

        let ptr = Box::into_raw(st);
        *SETUP_STATE.lock().unwrap() = Some(SetupPtr(ptr));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if let Some(p) = SETUP_STATE.lock().unwrap().take() {
            drop(Box::from_raw(p.0));
        }
    }
}

fn with_setup<F: FnOnce(&mut SetupState)>(f: F) {
    let ptr = SETUP_STATE.lock().ok().and_then(|g| g.as_ref().map(|p| p.0));
    if let Some(p) = ptr {
        unsafe { f(&mut *p) }
    }
}

impl SetupState {
    fn render(&mut self) {
        let mut th = ThemePalette::for_mode(rb_core::ThemeMode::RustyFilesSync);
        // Installer uses layered GDI (not DComp GPU glass): always keep opaque RustyFiles surfaces
        if th.is_glass {
            th.is_glass = false;
            th.window = th.window.with_alpha(250);
            th.content = ColorRgba::rgba(0x15, 0x1A, 0x17, 255);
            th.card = ColorRgba::rgba(0x23, 0x2B, 0x25, 255);
            th.card_muted = ColorRgba::rgba(0x1C, 0x23, 0x1E, 255);
            th.text = ColorRgba::rgb(0xE4, 0xED, 0xE6);
            th.text_secondary = ColorRgba::rgb(0xAB, 0xBB, 0xAE);
            th.text_tertiary = ColorRgba::rgb(0x7F, 0x91, 0x83);
        }
        let s = get_window_dpi_scale(self.hwnd);
        let ts = th.text_scale;
        let pad = (SHADOW_PAD * s).round();
        let w = (BASE_W * s).round();
        let h = (BASE_H * s).round();
        let tw = (w + pad * 2.0) as u32;
        let th_px = (h + pad * 2.0) as u32;

        let mut c = Canvas::new(tw, th_px);
        let wr = RectF::new(pad, pad, w, h);
        let radius = 14.0 * s;

        c.draw_drop_shadow(wr, radius, 12.0 * s, 150);
        c.fill_round_rect(wr, radius, th.window);
        c.stroke_round_rect(wr, radius, 1.0, th.border);

        self.rects.header_drag = RectF::new(wr.x, wr.y, wr.w - 48.0 * s, 74.0 * s);

        // Ghost close button matching RustyFiles toolbar rules
        let close_r = RectF::new(wr.x + wr.w - 40.0 * s, wr.y + 14.0 * s, 28.0 * s, 28.0 * s);
        if self.is_hovered(close_r) {
            c.fill_round_rect(close_r, 7.0 * s, th.hover);
        }
        draw_icon(
            &mut c.pixmap,
            IconKind::CloseX,
            close_r.x + 8.0 * s,
            close_r.y + 8.0 * s,
            12.0 * s,
            if self.is_hovered(close_r) { th.text } else { th.text_secondary },
        );
        self.rects.close = close_r;

        // Logo + title (calm RustyFiles Semibold hierarchy)
        let lb = RectF::new(wr.x + 22.0 * s, wr.y + 20.0 * s, 40.0 * s, 40.0 * s);
        c.fill_round_rect(lb, 10.0 * s, th.selection);
        c.stroke_round_rect(lb, 10.0 * s, 1.0, th.border);
        draw_icon(&mut c.pixmap, IconKind::Logo, lb.x + 10.0 * s, lb.y + 10.0 * s, 20.0 * s, th.accent);

        c.draw_text(
            "RustyBatt",
            lb.x + lb.w + 13.0 * s,
            lb.y + 19.0 * s,
            17.5 * s * ts,
            th.text,
            &c.fonts.semibold,
        );
        c.draw_text(
            "Instalador v1.0",
            lb.x + lb.w + 13.0 * s,
            lb.y + 36.0 * s,
            12.0 * s * ts,
            th.text_secondary,
            &c.fonts.regular,
        );

        let rx = wr.x + 22.0 * s;
        let rw = wr.w - 44.0 * s;
        let mut y = wr.y + 80.0 * s;

        self.rects.opt_autostart = self.draw_opt(
            &mut c, &th, RectF::new(rx, y, rw, 42.0 * s),
            "Iniciar con Windows", self.autostart, th.accent, s, false,
        );
        y += 49.0 * s;

        self.rects.opt_shortcut = self.draw_opt(
            &mut c, &th, RectF::new(rx, y, rw, 42.0 * s),
            "Acceso directo en Inicio", self.start_shortcut, th.accent, s, false,
        );
        y += 49.0 * s;

        self.rects.opt_battray = self.draw_opt(
            &mut c, &th, RectF::new(rx, y, rw, 42.0 * s),
            "Cerrar BatTray anterior", self.close_battray, th.warning, s, true,
        );
        y += 58.0 * s;

        // Primary CTA button (radius 8px, Semibold accent_text)
        let btn_r = RectF::new(rx, y, rw, 40.0 * s);
        let btn_col = if self.done {
            th.accent.with_alpha(200)
        } else if self.is_hovered(btn_r) {
            th.accent.with_alpha(232)
        } else {
            th.accent
        };
        c.fill_round_rect(btn_r, 8.0 * s, btn_col);
        let lbl = self.status_text.as_deref().unwrap_or("Instalar");
        let lw = c.measure_text(lbl, 13.5 * s * ts, &c.fonts.semibold);
        c.draw_text_vcenter(
            lbl,
            btn_r.x + (btn_r.w - lw) * 0.5,
            btn_r.y,
            btn_r.h,
            13.5 * s * ts,
            th.accent_text,
            &c.fonts.semibold,
            None,
        );
        self.rects.install_btn = btn_r;

        // Center on primary monitor work area
        let (_, work) = get_monitor_work_rect(100, 100);
        let x = work.left + (work.right - work.left - tw as i32) / 2;
        let wy = work.top + (work.bottom - work.top - th_px as i32) / 2;
        present_layered_window(self.hwnd, x, wy, &c, 1.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_opt(
        &self,
        c: &mut Canvas,
        th: &ThemePalette,
        r: RectF,
        label: &str,
        checked: bool,
        accent: ColorRgba,
        s: f32,
        warm_tint: bool,
    ) -> RectF {
        let bg = if warm_tint {
            th.warning.with_alpha(if self.is_hovered(r) { 28 } else { 16 })
        } else if self.is_hovered(r) {
            th.hover
        } else {
            th.card
        };
        c.fill_round_rect(r, 10.0 * s, bg);
        c.stroke_round_rect(
            r,
            10.0 * s,
            1.0,
            if warm_tint { th.warning.with_alpha(72) } else { th.border },
        );
        c.draw_text_vcenter(
            label,
            r.x + 14.0 * s,
            r.y,
            r.h,
            12.8 * s * th.text_scale,
            if warm_tint { th.warning } else { th.text },
            &c.fonts.regular,
            None,
        );

        // Fluent / RustyFiles toggle switch (34x18: outlined OFF, filled ON)
        let sw = 34.0 * s;
        let sh = 18.0 * s;
        let sr = RectF::new(r.x + r.w - sw - 12.0 * s, r.y + (r.h - sh) * 0.5, sw, sh);
        if checked {
            c.fill_round_rect(sr, sh * 0.5, accent);
            c.draw_circle(sr.x + sr.w - sh * 0.5, sr.y + sh * 0.5, 6.0 * s, th.accent_text);
        } else {
            c.fill_round_rect(sr, sh * 0.5, th.content);
            c.stroke_round_rect(sr, sh * 0.5, 1.0, th.text_tertiary);
            c.draw_circle(sr.x + sh * 0.5, sr.y + sh * 0.5, 5.2 * s, th.text_secondary);
        }
        r
    }

    fn is_hovered(&self, r: RectF) -> bool {
        self.hover_pt.map(|(x, y)| r.contains(x, y)).unwrap_or(false)
    }
}

fn perform_install(
    autostart: bool,
    start_shortcut: bool,
    close_battray: bool,
    launch_after: bool,
) -> anyhow::Result<()> {
    if close_battray {
        stop_process_by_name("battray.exe");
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
                let _ = RegDeleteValueW(hkey, w!("BatTray"));
                let _ = RegCloseKey(hkey);
            }
        }
    }

    // Stop any previous running RustyBatt before overwriting exe
    stop_process_by_name("RustyBatt.exe");
    std::thread::sleep(std::time::Duration::from_millis(120));

    let local = std::env::var("LOCALAPPDATA")?;
    let install_dir = PathBuf::from(local).join("RustyBatt");
    fs::create_dir_all(&install_dir)?;

    let exe_path = install_dir.join("RustyBatt.exe");
    let ico_path = install_dir.join("rustybatt.ico");
    fs::write(&exe_path, PAYLOAD_EXE)?;
    fs::write(&ico_path, generate_ico_bytes())?;

    register_aumid(&ico_path);
    register_uninstall(&exe_path, &ico_path, &install_dir);

    if autostart {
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
                let cmd = format!("\"{}\"", exe_path.to_string_lossy());
                set_reg_sz(hkey, "RustyBatt", &cmd);
                let _ = RegCloseKey(hkey);
            }
        }
    }

    if start_shortcut {
        let _ = create_start_menu_shortcut(&exe_path, &ico_path);
    }

    if launch_after {
        let _ = std::process::Command::new(&exe_path).spawn();
    }
    Ok(())
}

fn stop_process_by_name(target: &str) {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                if name.eq_ignore_ascii_case(target) {
                    if let Ok(proc_h) = OpenProcess(PROCESS_TERMINATE, false, entry.th32ProcessID) {
                        let _ = TerminateProcess(proc_h, 0);
                        let _ = CloseHandle(proc_h);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
}

fn set_reg_sz(hkey: HKEY, name: &str, value: &str) {
    let nw: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let vw: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = unsafe { std::slice::from_raw_parts(vw.as_ptr() as *const u8, vw.len() * 2) };
    unsafe {
        let _ = RegSetValueExW(hkey, PCWSTR(nw.as_ptr()), 0, REG_SZ, Some(bytes));
    }
}

fn set_reg_dword(hkey: HKEY, name: &str, value: u32) {
    let nw: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = value.to_le_bytes();
    unsafe {
        let _ = RegSetValueExW(hkey, PCWSTR(nw.as_ptr()), 0, REG_DWORD, Some(&bytes));
    }
}

fn register_aumid(ico_path: &Path) {
    unsafe {
        let subkey = format!(r"Software\Classes\AppUserModelId\{AUMID}");
        let sw: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sw.as_ptr()),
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
            set_reg_sz(hkey, "IconUri", &ico_path.to_string_lossy());
            let _ = RegCloseKey(hkey);
        }
    }
}

fn register_uninstall(exe_path: &Path, ico_path: &Path, install_dir: &Path) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RustyBatt"),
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
            set_reg_sz(hkey, "DisplayVersion", "1.0.0");
            set_reg_sz(hkey, "Publisher", "RustyBatt");
            set_reg_sz(hkey, "DisplayIcon", &ico_path.to_string_lossy());
            set_reg_sz(hkey, "InstallLocation", &install_dir.to_string_lossy());
            let uninst = format!("\"{}\" --uninstall", exe_path.to_string_lossy());
            set_reg_sz(hkey, "UninstallString", &uninst);
            set_reg_dword(hkey, "NoModify", 1);
            set_reg_dword(hkey, "NoRepair", 1);
            let _ = RegCloseKey(hkey);
        }
    }
}

fn create_start_menu_shortcut(exe_path: &Path, ico_path: &Path) -> anyhow::Result<()> {
    let appdata = std::env::var("APPDATA")?;
    let lnk_path = PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("RustyBatt.lnk");

    unsafe {
        let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let exe_w: Vec<u16> = exe_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let ico_w: Vec<u16> = ico_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        shell_link.SetPath(PCWSTR(exe_w.as_ptr()))?;
        shell_link.SetIconLocation(PCWSTR(ico_w.as_ptr()), 0)?;
        shell_link.SetDescription(w!("RustyBatt"))?;

        // Attach System.AppUserModel.ID property so RustyFiles links toast notifications cleanly
        if let Ok(props) = shell_link.cast::<IPropertyStore>() {
            let pkey = PROPERTYKEY {
                fmtid: windows::core::GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
                pid: 5,
            };
            let pv = windows_core::PROPVARIANT::from(AUMID);
            let _ = props.SetValue(&pkey, &pv);
            let _ = props.Commit();
        }

        let pf: IPersistFile = shell_link.cast()?;
        let lnk_w: Vec<u16> = lnk_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        pf.Save(PCWSTR(lnk_w.as_ptr()), true)?;
    }
    Ok(())
}

unsafe extern "system" fn setup_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            with_setup(|st| {
                st.hover_pt = Some((x, y));
                st.render();
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let drag = {
                let mut d = false;
                with_setup(|st| {
                    d = st.rects.header_drag.contains(x, y);
                });
                d
            };
            if drag {
                let _ = ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            with_setup(|st| {
                if st.rects.close.contains(x, y) {
                    PostQuitMessage(0);
                    return;
                }
                if st.rects.opt_autostart.contains(x, y) {
                    st.autostart = !st.autostart;
                    st.render();
                } else if st.rects.opt_shortcut.contains(x, y) {
                    st.start_shortcut = !st.start_shortcut;
                    st.render();
                } else if st.rects.opt_battray.contains(x, y) {
                    st.close_battray = !st.close_battray;
                    st.render();
                } else if st.rects.install_btn.contains(x, y) {
                    if st.done {
                        PostQuitMessage(0);
                        return;
                    }
                    st.status_text = Some("Instalando...".into());
                    st.render();
                    match perform_install(st.autostart, st.start_shortcut, st.close_battray, true) {
                        Ok(()) => {
                            st.done = true;
                            st.status_text = Some("Instalado · Cerrar".into());
                        }
                        Err(_) => {
                            st.status_text = Some("Error al instalar".into());
                        }
                    }
                    st.render();
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
