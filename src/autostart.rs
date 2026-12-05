use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::core::PCWSTR;
use windows_sys::w;

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE: PCWSTR = w!("BitFlow");

pub fn is_enabled() -> bool {
    // SAFETY: constant NUL-terminated key and value names; null outputs only test existence.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            VALUE,
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    status == 0
}

/// Failures are ignored: the menu re-reads the registry, so it shows what really happened.
pub fn set(on: bool) {
    if !on {
        // SAFETY: constant NUL-terminated key and value names.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, VALUE) };
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let quote = u16::from(b'"');
    let command: Vec<u16> = std::iter::once(quote)
        .chain(exe.as_os_str().encode_wide())
        .chain([quote, 0])
        .collect();
    let bytes = (command.len() * 2) as u32;
    // SAFETY: `command` is NUL-terminated and `bytes` is its exact length in bytes, terminator included.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEY,
            VALUE,
            REG_SZ,
            command.as_ptr().cast(),
            bytes,
        )
    };
}
