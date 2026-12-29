use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::thread;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::{
    RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_INPUTSINK, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostMessageW,
    RegisterClassW, TranslateMessage, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_DEVICECHANGE,
    WM_INPUT, WNDCLASSW,
};

static START_INSTANT: OnceLock<Instant> = OnceLock::new();
static LAST_MOUSE_MS: AtomicU64 = AtomicU64::new(0);
static LAST_KBD_MS: AtomicU64 = AtomicU64::new(0);
static MOUSE_HAS_MOVED: AtomicBool = AtomicBool::new(false);
static KBD_HAS_TYPED: AtomicBool = AtomicBool::new(false);
static LAST_WAKE_POST_MS: AtomicU64 = AtomicU64::new(0);
static TARGET_HWND: AtomicU64 = AtomicU64::new(0);
static TARGET_MSG: AtomicU64 = AtomicU64::new(0);

pub fn monotonic_ms() -> u64 {
    START_INSTANT
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

pub fn last_mouse_input_ms() -> u64 {
    LAST_MOUSE_MS.load(Ordering::Relaxed)
}

pub fn mouse_has_moved() -> bool {
    MOUSE_HAS_MOVED.load(Ordering::Relaxed)
}

pub fn last_kbd_input_ms() -> u64 {
    LAST_KBD_MS.load(Ordering::Relaxed)
}

pub fn kbd_has_typed() -> bool {
    KBD_HAS_TYPED.load(Ordering::Relaxed)
}

/// Starts the background RawInput + WM_DEVICECHANGE instant-wake listener thread.
/// Notifies `notify_hwnd` with `notify_msg` when a sleeping device wakes (<1s) or USB/BT arrives.
pub fn spawn(notify_hwnd: isize, notify_msg: u32) {
    let _ = monotonic_ms();
    TARGET_HWND.store(notify_hwnd as u64, Ordering::Relaxed);
    TARGET_MSG.store(notify_msg as u64, Ordering::Relaxed);

    thread::Builder::new()
        .name("rb-wake".into())
        .spawn(move || unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name = w!("RustyBattWakeClass");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wake_wndproc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                HWND(-3isize as *mut _), // HWND_MESSAGE
                None,
                hinst,
                None,
            ) else {
                return;
            };

            let rids = [
                RAWINPUTDEVICE {
                    usUsagePage: 0x01,
                    usUsage: 0x02, // mouse
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: hwnd,
                },
                RAWINPUTDEVICE {
                    usUsagePage: 0x01,
                    usUsage: 0x06, // keyboard
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: hwnd,
                },
            ];
            let _ = RegisterRawInputDevices(&rids, std::mem::size_of::<RAWINPUTDEVICE>() as u32);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok();
}

unsafe extern "system" fn wake_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_INPUT => {
            use windows::Win32::UI::Input::{GetRawInputData, HRAWINPUT, RAWINPUT, RID_HEADER};
            let mut size = std::mem::size_of::<windows::Win32::UI::Input::RAWINPUTHEADER>() as u32;
            let mut raw = RAWINPUT::default();
            if GetRawInputData(
                HRAWINPUT(lparam.0 as *mut _),
                RID_HEADER,
                Some(&mut raw as *mut _ as *mut _),
                &mut size,
                std::mem::size_of::<windows::Win32::UI::Input::RAWINPUTHEADER>() as u32,
            ) != u32::MAX
            {
                let now = monotonic_ms();
                let mut woke = false;
                if raw.header.dwType == RIM_TYPEMOUSE.0 {
                    let prev = LAST_MOUSE_MS.swap(now, Ordering::Relaxed);
                    let first = !MOUSE_HAS_MOVED.swap(true, Ordering::Relaxed);
                    if first || now.saturating_sub(prev) >= 15_000 {
                        woke = true;
                    }
                } else if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                    let prev = LAST_KBD_MS.swap(now, Ordering::Relaxed);
                    let first = !KBD_HAS_TYPED.swap(true, Ordering::Relaxed);
                    if first || now.saturating_sub(prev) >= 15_000 {
                        woke = true;
                    }
                }
                if woke {
                    post_wake_debounced(now, 350);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DEVICECHANGE => {
            post_wake_debounced(monotonic_ms(), 350);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn post_wake_debounced(now: u64, debounce_ms: u64) {
    let last = LAST_WAKE_POST_MS.load(Ordering::Relaxed);
    if now.saturating_sub(last) < debounce_ms {
        return;
    }
    LAST_WAKE_POST_MS.store(now, Ordering::Relaxed);
    let h = TARGET_HWND.load(Ordering::Relaxed) as isize;
    let m = TARGET_MSG.load(Ordering::Relaxed) as u32;
    if h != 0 && m != 0 {
        unsafe {
            let _ = PostMessageW(HWND(h as *mut _), m, WPARAM(0), LPARAM(0));
        }
    }
}
