use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
};
use windows_sys::w;

// Sizes at 96 DPI.
const WIDTH: i32 = 88;
const HEIGHT: i32 = 48;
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

/// Keeps visible taskbar descendants that belong neither to Explorer nor to us.
fn widgets(bar: HWND) -> Vec<RECT> {
    let mut windows = Vec::new();
    descendants(bar, &mut windows);
    // SAFETY: these calls accept any handle value, stale included; out-pointers are to live locals.
    unsafe {
        let mut shell = 0;
        GetWindowThreadProcessId(bar, &mut shell);
        let ours = GetCurrentProcessId();
        windows
            .into_iter()
            .filter_map(|hwnd| {
                let mut process = 0;
                GetWindowThreadProcessId(hwnd, &mut process);
                let mut rect: RECT = std::mem::zeroed();
                (process != shell
                    && process != ours
                    && IsWindowVisible(hwnd) != 0
                    && GetWindowRect(hwnd, &mut rect) != 0)
                    .then_some(rect)
            })
            .collect()
    }
}

/// Walks with `FindWindowExW`: `EnumChildWindows` leaves most of the taskbar's children out
/// while the Start menu is open.
fn descendants(parent: HWND, found: &mut Vec<HWND>) {
    let mut child = std::ptr::null_mut();
    // The cap ends the walk should another process reorder siblings under us.
    for _ in 0..256 {
        // SAFETY: stale or null handles only make the call return null; null filters match any window.
        child = unsafe { FindWindowExW(parent, child, std::ptr::null(), std::ptr::null()) };
        if child.is_null() {
            break;
        }
        found.push(child);
        descendants(child, found);
    }
}

/// Our window: full taskbar height, right edge just left of the tray and of any widget there.
pub fn place(taskbar: RECT, tray: Option<RECT>, widgets: &[RECT], dpi: u32) -> RECT {
    let scale = |v: i32| v * dpi as i32 / 96;
    if taskbar.bottom - taskbar.top > taskbar.right - taskbar.left {
        // Stacks the overlay above the tray and above any widget there.
        let tray_top = tray
            .filter(|t| t.bottom > t.top && t.top > taskbar.top && t.top < taskbar.bottom)
            .map_or(taskbar.bottom - scale(FALLBACK_TRAY), |t| t.top);
        let mut bottom = tray_top - scale(GAP);
        let half = (taskbar.bottom - taskbar.top) / 2;
        while let Some(w) = widgets.iter().find(|w| {
            let height = w.bottom - w.top;
            height > 0 && height < half && w.top < bottom && w.bottom > bottom - scale(HEIGHT)
        }) {
            bottom = w.top - scale(GAP);
        }
        return RECT {
            left: taskbar.left,
            top: bottom - scale(HEIGHT),
            right: taskbar.right,
            bottom,
        };
    }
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
    fn walks_nested_windows() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_CHILD, WS_POPUP,
        };
        let create = |style, parent| {
            // SAFETY: a system class and constant arguments; the handle is checked below.
            unsafe {
                CreateWindowExW(
                    0,
                    w!("STATIC"),
                    std::ptr::null(),
                    style,
                    0,
                    0,
                    1,
                    1,
                    parent,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            }
        };
        let root = create(WS_POPUP, std::ptr::null_mut());
        assert!(!root.is_null());
        let first = create(WS_CHILD, root);
        let nested = create(WS_CHILD, first);
        let second = create(WS_CHILD, root);
        let mut found = Vec::new();
        descendants(root, &mut found);
        // SAFETY: `root` was created above on this thread.
        unsafe { DestroyWindow(root) };
        assert_eq!(found.len(), 3);
        assert!([first, nested, second].iter().all(|w| found.contains(w)));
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
    fn vertical_bar_sits_above_tray() {
        let bar = RECT {
            left: 0,
            top: 0,
            right: 72,
            bottom: 1080,
        };
        let tray = RECT { top: 900, ..bar };
        assert_eq!(edges(place(bar, Some(tray), &[], 96)), (0, 848, 72, 896));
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
