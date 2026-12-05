use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, FindWindowExW, FindWindowW, GetWindowRect, GetWindowThreadProcessId,
    IsWindowVisible,
};
use windows_sys::core::BOOL;
use windows_sys::w;

// Sizes at 96 DPI.
const WIDTH: i32 = 88;
const GAP: i32 = 4;
const FALLBACK_TRAY: i32 = 250;

pub struct Taskbar {
    pub hwnd: HWND,
    pub rect: RECT,
    pub tray: Option<RECT>,
    /// Widgets other programs have put inside the taskbar.
    pub widgets: Vec<RECT>,
    pub dpi: u32,
}

pub fn find() -> Option<Taskbar> {
    // SAFETY: handles are null-checked; out-pointers are to live locals.
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), std::ptr::null());
        if bar.is_null() {
            return None;
        }
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(bar, &mut rect) == 0 {
            return None;
        }
        let child = FindWindowExW(
            bar,
            std::ptr::null_mut(),
            w!("TrayNotifyWnd"),
            std::ptr::null(),
        );
        let mut tray: RECT = std::mem::zeroed();
        let found = !child.is_null() && GetWindowRect(child, &mut tray) != 0;
        let dpi = match GetDpiForWindow(bar) {
            0 => 96,
            d => d,
        };
        Some(Taskbar {
            hwnd: bar,
            rect,
            tray: found.then_some(tray),
            widgets: widgets(bar),
            dpi,
        })
    }
}

struct Search {
    shell: u32,
    found: Vec<RECT>,
}

fn widgets(bar: HWND) -> Vec<RECT> {
    let mut search = Search {
        shell: 0,
        found: Vec::new(),
    };
    // SAFETY: `search` outlives EnumChildWindows, which calls `collect` synchronously with it.
    unsafe {
        GetWindowThreadProcessId(bar, &mut search.shell);
        EnumChildWindows(bar, Some(collect), (&raw mut search) as LPARAM);
    }
    search.found
}

/// Keeps visible taskbar children that do not belong to Explorer.
unsafe extern "system" fn collect(hwnd: HWND, search: LPARAM) -> BOOL {
    // SAFETY: `search` is the `&raw mut Search` passed by `widgets`, alive and unaliased for this call.
    unsafe {
        let search = &mut *(search as *mut Search);
        let mut process = 0;
        GetWindowThreadProcessId(hwnd, &mut process);
        let mut rect: RECT = std::mem::zeroed();
        if process != search.shell
            && IsWindowVisible(hwnd) != 0
            && GetWindowRect(hwnd, &mut rect) != 0
        {
            search.found.push(rect);
        }
    }
    1
}

/// Our window: full taskbar height, right edge just left of the tray and of any widget there.
pub fn place(taskbar: RECT, tray: Option<RECT>, widgets: &[RECT], dpi: u32) -> RECT {
    let scale = |v: i32| v * dpi as i32 / 96;
    let tray_left = tray
        .filter(|t| t.right > t.left && t.left > taskbar.left && t.left < taskbar.right)
        .map_or(taskbar.right - scale(FALLBACK_TRAY), |t| t.left);
    let mut right = tray_left - scale(GAP);
    // A child spanning half the taskbar is a host surface, not a widget to dodge.
    let half = (taskbar.right - taskbar.left) / 2;
    // Each step moves strictly left, so this ends.
    while let Some(w) = widgets.iter().find(|w| {
        let width = w.right - w.left;
        width > 0 && width < half && w.left < right && w.right > right - scale(WIDTH)
    }) {
        right = w.left - scale(GAP);
    }
    RECT {
        left: right - scale(WIDTH),
        top: taskbar.top,
        right,
        bottom: taskbar.bottom,
    }
}

/// Colour scheme of the taskbar, which decides the text colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

pub fn theme() -> Theme {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `value` and `size` describe a live u32 buffer; constant NUL-terminated names.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    if status == 0 && value != 0 {
        Theme::Light
    } else {
        Theme::Dark
    }
}

pub fn fullscreen() -> bool {
    let mut state = 0;
    // SAFETY: out-pointer is to a live local.
    let ok = unsafe { SHQueryUserNotificationState(&mut state) } >= 0;
    ok && [
        QUNS_BUSY,
        QUNS_RUNNING_D3D_FULL_SCREEN,
        QUNS_PRESENTATION_MODE,
    ]
    .contains(&state)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAR: RECT = RECT {
        left: 0,
        top: 1032,
        right: 1920,
        bottom: 1080,
    };

    fn edges(r: RECT) -> (i32, i32, i32, i32) {
        (r.left, r.top, r.right, r.bottom)
    }

    #[test]
    fn left_of_tray() {
        let tray = RECT { left: 1600, ..BAR };
        assert_eq!(
            edges(place(BAR, Some(tray), &[], 96)),
            (1508, 1032, 1596, 1080)
        );
        assert_eq!(
            edges(place(BAR, Some(tray), &[], 144)),
            (1462, 1032, 1594, 1080)
        );
    }

    #[test]
    fn fallback_without_usable_tray() {
        let expected = (1578, 1032, 1666, 1080);
        assert_eq!(edges(place(BAR, None, &[], 96)), expected);
        let empty = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        assert_eq!(edges(place(BAR, Some(empty), &[], 96)), expected);
    }

    #[test]
    fn dodges_widgets() {
        let tray = RECT { left: 1600, ..BAR };
        let span = |left, right| RECT { left, right, ..BAR };
        // Two stacked widgets listed out of order, plus a full-width host that is ignored.
        let widgets = [span(1380, 1440), span(1444, 1598), span(0, 1920)];
        let r = place(BAR, Some(tray), &widgets, 96);
        assert_eq!((r.left, r.right), (1288, 1376));
        // A widget far from the tray does not move us.
        let r = place(BAR, Some(tray), &[span(800, 900)], 96);
        assert_eq!(r.right, 1596);
    }
}
