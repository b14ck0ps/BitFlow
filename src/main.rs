#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod fmt;
mod net;
mod render;
mod taskbar;

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GW_OWNER, GWLP_HWNDPARENT, GetCursorPos, GetMessageW, GetWindow,
    GetWindowRect, HWND_TOPMOST, IDC_ARROW, LoadCursorW, MF_CHECKED, MF_STRING, MF_UNCHECKED, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TPM_BOTTOMALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_NULL, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_sys::w;

const MENU_AUTOSTART: usize = 1;
const MENU_EXIT: usize = 2;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// Everything that decides what is on screen.
#[derive(PartialEq)]
struct Frame {
    edges: [i32; 4],
    dpi: u32,
    theme: taskbar::Theme,
    up: String,
    down: String,
}

struct State {
    sample: Option<(Vec<net::Totals>, u64)>,
    up: String,
    down: String,
    theme: taskbar::Theme,
    drawn: Option<Frame>,
}

thread_local! {
    static STATE: RefCell<State> = const {
        RefCell::new(State {
            sample: None,
            up: String::new(),
            down: String::new(),
            theme: taskbar::Theme::Dark,
            drawn: None,
        })
    };
}

/// Runs `f` unless the state is already in use: window calls can re-enter the window
/// procedure, and the next tick repeats whatever is skipped.
fn with_state(f: impl FnOnce(&mut State)) {
    STATE.with(|state| {
        if let Ok(mut state) = state.try_borrow_mut() {
            f(&mut state);
        }
    });
}

fn sample(state: &mut State) {
    // On failure keep the last text and the last sample.
    let Some(cur) = net::totals() else { return };
    // SAFETY: no arguments, no preconditions.
    let now = unsafe { GetTickCount64() };
    let (down, up) = match &state.sample {
        Some((prev, then)) => net::rate(prev, &cur, now - then),
        None => (0.0, 0.0),
    };
    state.up = fmt::format_rate(up);
    state.down = fmt::format_rate(down);
    state.sample = Some((cur, now));
}

/// Places, draws and shows or hides the overlay.
fn refresh(hwnd: HWND, state: &mut State) {
    let Some(bar) = taskbar::find().filter(|_| !taskbar::fullscreen()) else {
        // SAFETY: `hwnd` is our window, alive while it receives messages.
        unsafe { ShowWindow(hwnd, SW_HIDE) };
        return;
    };
    let rect = taskbar::place(bar.rect, bar.tray, &bar.widgets, bar.dpi);
    let frame = Frame {
        edges: [rect.left, rect.top, rect.right, rect.bottom],
        dpi: bar.dpi,
        theme: state.theme,
        up: state.up.clone(),
        down: state.down.clone(),
    };
    if state.drawn.as_ref() != Some(&frame) {
        let ok = render::draw(hwnd, rect, bar.dpi, state.theme, &state.up, &state.down);
        state.drawn = ok.then_some(frame);
    }
    #[cfg(debug_assertions)]
    {
        let edges = |r: RECT| (r.left, r.top, r.right, r.bottom);
        println!(
            "taskbar {:?} tray {:?} dpi {} overlay {:?} | up {} down {}",
            edges(bar.rect),
            bar.tray.map(edges),
            bar.dpi,
            edges(rect),
            state.up,
            state.down
        );
    }
    // SAFETY: `hwnd` is our window and `bar.hwnd` was just found; a stale handle only makes these calls fail.
    unsafe {
        // An owned window always stays above its owner, so clicking the taskbar cannot cover
        // us. Set again whenever Explorer restarts and the taskbar window is new.
        if GetWindow(hwnd, GW_OWNER) != bar.hwnd {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, bar.hwnd as isize);
        }
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
        );
    }
}

fn show_menu(hwnd: HWND) {
    // SAFETY: `menu` is checked for null and destroyed before returning; out-pointers are to live locals.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let enabled = autostart::is_enabled();
        let check = if enabled { MF_CHECKED } else { MF_UNCHECKED };
        AppendMenuW(
            menu,
            MF_STRING | check,
            MENU_AUTOSTART,
            w!("Start with Windows"),
        );
        AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Exit"));
        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let mut window: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut window);
        // Needed so the menu closes on an outside click.
        SetForegroundWindow(hwnd);
        // Opened above the overlay so the per-tick topmost call cannot cover it.
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            cursor.x,
            window.top,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match choice as usize {
            MENU_AUTOSTART => autostart::set(!enabled),
            MENU_EXIT => {
                DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

/// True when a `WM_SETTINGCHANGE` announces a theme colour change.
///
/// # Safety
/// `lparam` is null or points to a NUL-terminated UTF-16 string, as `WM_SETTINGCHANGE` guarantees.
unsafe fn is_color_change(lparam: LPARAM) -> bool {
    let name = lparam as *const u16;
    if name.is_null() {
        return false;
    }
    // Stops at the first mismatch, so it never reads past the string's terminator.
    "ImmersiveColorSet\0"
        .encode_utf16()
        .enumerate()
        // SAFETY: `all` stops at the first mismatch, so reads never pass the caller's NUL terminator.
        .all(|(i, c)| unsafe { *name.add(i) } == c)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => with_state(|s| {
            sample(s);
            refresh(hwnd, s);
        }),
        WM_DISPLAYCHANGE | WM_DPICHANGED => with_state(|s| refresh(hwnd, s)),
        // SAFETY: WM_SETTINGCHANGE's lparam is null or a NUL-terminated string.
        WM_SETTINGCHANGE if unsafe { is_color_change(lparam) } => with_state(|s| {
            s.theme = taskbar::theme();
            refresh(hwnd, s);
        }),
        WM_RBUTTONUP => show_menu(hwnd),
        // SAFETY: no arguments that can be invalid.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            with_state(|s| refresh(hwnd, s));
        }
        // SAFETY: forwards the window procedure's own arguments unchanged.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}

fn main() {
    // SAFETY: plain Win32 setup; every handle is null-checked before use and out-pointers are to live locals.
    unsafe {
        // The handle stays open for the life of the process.
        let mutex = CreateMutexW(std::ptr::null(), 0, w!(r"Local\BitFlow"));
        if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );

        let instance = GetModuleHandleW(std::ptr::null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: w!("BitFlow"),
            ..std::mem::zeroed()
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            w!("BitFlow"),
            w!("BitFlow"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() || SetTimer(hwnd, 1, 1000, None) == 0 {
            return;
        }
        with_state(|s| {
            s.theme = taskbar::theme();
            sample(s);
            refresh(hwnd, s);
        });

        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
