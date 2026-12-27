//! "Start with Windows": a value in HKCU\...\Run that starts the app minimized.
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::PCWSTR;

const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const NAME: &str = "ZenbookControl";
pub const FLAG: &str = "--minimized";

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn enabled() -> bool {
    let (k, n) = (w(KEY), w(NAME));
    let mut sz = 0u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_SZ, None, None, Some(&mut sz)).is_ok() }
}

pub fn set(on: bool) -> bool {
    let (k, n) = (w(KEY), w(NAME));
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return false };
            let v = w(&format!("\"{}\" {FLAG}", exe.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), REG_SZ.0, Some(v.as_ptr() as *const _), (v.len() * 2) as u32).is_ok()
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr())).is_ok()
        }
    }
}
