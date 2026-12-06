#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod fmt;
mod net;
mod render;
mod settings;
mod taskbar;

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GW_CHILD, GetCursorPos, GetMessageW, GetParent, GetWindow, GetWindowRect,
    HWND_TOP, IDC_ARROW, IsWindow, IsWindowVisible, LoadCursorW, MA_NOACTIVATE, MF_CHECKED,
    MF_STRING, MF_UNCHECKED, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetTimer,
    SetWindowPos, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_MOUSEACTIVATE, WM_NULL,
    WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_CHILD, WS_CLIPSIBLINGS, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_sys::core::PCWSTR;
use windows_sys::w;

const MENU_AUTOSTART: usize = 1;
const MENU_EXIT: usize = 2;
const MENU_MEGABITS: usize = 3;
const CONTROL_CLASS: PCWSTR = w!("BitFlow");
const WIDGET_CLASS: PCWSTR = w!("BitFlowWidget");

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// The hidden top-level window: owns the timer, the menu and the process lifetime.
static CONTROL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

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
    /// Show every rate in megabits per second instead of auto-scaled bytes; saved in the registry.
    megabits: bool,
    up: String,
    down: String,
    theme: taskbar::Theme,
    drawn: Option<Frame>,
    /// The overlay, a child of the taskbar; dies with it when Explorer restarts.
    widget: HWND,
}

thread_local! {
    static STATE: RefCell<State> = const {
        RefCell::new(State {
            sample: None,
            megabits: false,
            up: String::new(),
            down: String::new(),
            theme: taskbar::Theme::Dark,
            drawn: None,
            widget: std::ptr::null_mut(),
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
    let format = if state.megabits {
        fmt::format_mbps
    } else {
        fmt::format_rate
    };
    state.up = format(up);
    state.down = format(down);
    state.sample = Some((cur, now));
}

/// Keeps the overlay attached to the taskbar, placed and drawn. As a child of the taskbar it
/// is covered and uncovered together with it, so fullscreen apps need no detection.
fn refresh(state: &mut State) {
    let Some(bar) = taskbar::find() else { return };
    // SAFETY: both calls accept any handle value, stale or null.
    if unsafe { IsWindow(state.widget) == 0 || GetParent(state.widget) != bar.hwnd } {
        // SAFETY: as above; destroying a stale handle just fails.
        unsafe { DestroyWindow(state.widget) };
        state.widget = create_widget(bar.hwnd);
        state.drawn = None;
        if state.widget.is_null() {
            return;
        }
    }
    let rect = taskbar::place(bar.rect, bar.tray, &bar.widgets, bar.dpi);
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    let frame = Frame {
        edges: [rect.left, rect.top, rect.right, rect.bottom],
        dpi: bar.dpi,
        theme: state.theme,
        up: state.up.clone(),
        down: state.down.clone(),
    };
    if state.drawn.as_ref() != Some(&frame) {
        let ok = render::draw(
            state.widget,
            width,
            height,
            bar.dpi,
            state.theme,
            &state.up,
            &state.down,
        );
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
    // SAFETY: `state.widget` and `bar.hwnd` were just checked; out-pointers are to live locals.
    unsafe {
        let mut current: RECT = std::mem::zeroed();
        GetWindowRect(state.widget, &mut current);
        let moved = (current.left, current.top, current.right, current.bottom)
            != (rect.left, rect.top, rect.right, rect.bottom);
        // Stay above the taskbar's own content, which can raise itself when clicked.
        let on_top = GetWindow(bar.hwnd, GW_CHILD) == state.widget;
        if moved || !on_top || IsWindowVisible(state.widget) == 0 {
            let mut origin = POINT {
                x: rect.left,
                y: rect.top,
            };
            ScreenToClient(bar.hwnd, &mut origin);
            SetWindowPos(
                state.widget,
                HWND_TOP,
                origin.x,
                origin.y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

fn create_widget(taskbar: HWND) -> HWND {
    // SAFETY: the class is registered in `main`; a stale parent makes creation return null.
    unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE,
            WIDGET_CLASS,
            std::ptr::null(),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            1,
            1,
            taskbar,
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        )
    }
}

/// Opens the menu just above `anchor`, owned by the control window.
fn show_menu(anchor: HWND) {
    let owner = CONTROL.load(Ordering::Relaxed);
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
        let mut megabits = false;
        with_state(|state| megabits = state.megabits);
        let check = if megabits { MF_CHECKED } else { MF_UNCHECKED };
        AppendMenuW(menu, MF_STRING | check, MENU_MEGABITS, w!("Megabits only"));
        AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Exit"));
        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let mut window: RECT = std::mem::zeroed();
        GetWindowRect(anchor, &mut window);
        // Needed so the menu closes on an outside click.
        SetForegroundWindow(owner);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            cursor.x,
            window.top,
            0,
            owner,
            std::ptr::null(),
        );
        PostMessageW(owner, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match choice as usize {
            MENU_AUTOSTART => autostart::set(!enabled),
            MENU_MEGABITS => {
                settings::set_megabits(!megabits);
                with_state(|state| state.megabits = !megabits);
            }
            MENU_EXIT => {
                DestroyWindow(owner);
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

/// The hidden control window: timer ticks and the broadcasts only top-level windows get.
unsafe extern "system" fn control_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => with_state(|s| {
            sample(s);
            refresh(s);
        }),
        WM_DISPLAYCHANGE | WM_DPICHANGED => with_state(refresh),
        // SAFETY: WM_SETTINGCHANGE's lparam is null or a NUL-terminated string.
        WM_SETTINGCHANGE if unsafe { is_color_change(lparam) } => with_state(|s| {
            s.theme = taskbar::theme();
            refresh(s);
        }),
        // SAFETY: no arguments that can be invalid.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // Explorer restarted: the old overlay died with the old taskbar.
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => with_state(refresh),
        // SAFETY: forwards the window procedure's own arguments unchanged.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}

/// The overlay inside the taskbar: only the right-click menu.
unsafe extern "system" fn widget_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        // Clicks must not take focus from the taskbar.
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_RBUTTONUP => {
            show_menu(hwnd);
            0
        }
        // SAFETY: forwards the window procedure's own arguments unchanged.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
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
        for (name, proc) in [
            (CONTROL_CLASS, control_proc as _),
            (WIDGET_CLASS, widget_proc as _),
        ] {
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                lpszClassName: name,
                ..std::mem::zeroed()
            };
            if RegisterClassW(&class) == 0 {
                return;
            }
        }
        // Never shown.
        let control = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CONTROL_CLASS,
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
        if control.is_null() || SetTimer(control, 1, 1000, None) == 0 {
            return;
        }
        CONTROL.store(control, Ordering::Relaxed);
        with_state(|s| {
            s.theme = taskbar::theme();
            s.megabits = settings::megabits();
            sample(s);
            refresh(s);
        });

        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
