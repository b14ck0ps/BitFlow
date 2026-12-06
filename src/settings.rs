use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::core::PCWSTR;
use windows_sys::w;

const KEY: PCWSTR = w!(r"Software\BitFlow");
const MEGABITS: PCWSTR = w!("Megabits");

/// Missing or unreadable counts as off.
pub fn megabits() -> bool {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: constant NUL-terminated names; `value` is a live u32 and `size` is its byte length.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            MEGABITS,
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    status == 0 && value != 0
}

/// A failed write only means the choice is forgotten at the next start.
pub fn set_megabits(on: bool) {
    let value = u32::from(on);
    // SAFETY: constant NUL-terminated names; `value` is a live u32 of the stated byte length.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEY,
            MEGABITS,
            REG_DWORD,
            (&raw const value).cast(),
            size_of::<u32>() as u32,
        )
    };
}
