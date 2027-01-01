//! Intel Panel Self Refresh (PSR): bit 0x10 of FeatureTestControl on the Intel display adapter.
//! Reading needs no admin; changing it asks for admin and takes effect after a restart.
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::PCWSTR;

const CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
const PSR_OFF_BIT: u32 = 0x10;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn reg_dword(key: &str, name: &str) -> Option<u32> {
    let (k, n) = (wide(key), wide(name));
    let mut v = 0u32;
    let mut sz = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut sz))
    };
    if r.is_ok() { Some(v) } else { None }
}

fn reg_sz(key: &str, name: &str) -> Option<String> {
    let (k, n) = (wide(key), wide(name));
    let mut buf = vec![0u16; 256];
    let mut sz = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut sz))
    };
    if !r.is_ok() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Registry key of the Intel display adapter that has FeatureTestControl.
pub fn intel_key() -> Option<String> {
    (0..10).map(|i| format!(r"{CLASS}\{i:04}")).find(|k| {
        reg_sz(k, "DriverDesc").map(|d| d.contains("Intel")).unwrap_or(false) && reg_dword(k, "FeatureTestControl").is_some()
    })
}

/// Some(true) = PSR set to on in the registry, Some(false) = off, None = not found.
pub fn psr_enabled() -> Option<bool> {
    let k = intel_key()?;
    reg_dword(&k, "FeatureTestControl").map(|v| v & PSR_OFF_BIT == 0)
}

/// Ask for admin (UAC) and set PSR on/off. Returns false if the prompt could not start.
pub fn set_psr(enable: bool) -> bool {
    let Some(k) = intel_key() else { return false };
    let op = if enable { "-band (-bnot 16)" } else { "-bor 16" };
    let script = format!(
        "$k='HKLM:\\{k}'; $v=[int](Get-ItemProperty $k).FeatureTestControl; Set-ItemProperty $k -Name FeatureTestControl -Value ($v {op}) -Type DWord"
    );
    elevated(&script)
}

const KEYS: &str = r"SOFTWARE\ASUS\ASUS System Control Interface\AsusOptimization\ASUS Keyboard Hotkeys";
/// `TurnOffKeybdLightMode`: 3 is the ASUS default (after a minute, on charger and battery), 0 is never.
/// The seconds next to it are left alone: the service puts 60 back if it does not like the number.
const LIGHT_AUTO: u32 = 3;
const LIGHT_KEEP: u32 = 0;

/// Does the ASUS service turn the keyboard light off by itself? None: it has no such setting here.
pub fn key_light_auto() -> Option<bool> {
    reg_dword(KEYS, "TurnOffKeybdLightMode").map(|v| v != LIGHT_KEEP)
}

/// Ask for admin (UAC) in the background; `key_light_auto` shows what came of it.
/// The service is told with its own event: restarting it would put the light out.
pub fn set_key_light_auto(auto: bool) {
    let v = if auto { LIGHT_AUTO } else { LIGHT_KEEP };
    let script = format!(
        "$ErrorActionPreference='Stop'; Set-ItemProperty 'HKLM:\\{KEYS}' -Name TurnOffKeybdLightMode -Value {v} -Type DWord; \
         $e=[Threading.EventWaitHandle]::OpenExisting('Global\\ASUS ASLDRSrv KeybdLight Idle Behavior Change Event','Modify'); [void]$e.Set()"
    );
    std::thread::spawn(move || elevated(&script));
}

fn elevated(script: &str) -> bool {
    let enc: String = {
        let b: Vec<u8> = script.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        base64(&b)
    };
    let outer = format!(
        "Start-Process powershell -Verb RunAs -WindowStyle Hidden -Wait -ArgumentList '-NoProfile -EncodedCommand {enc}'"
    );
    Command::new("powershell")
        .args(["-NoProfile", "-Command", &outer])
        .creation_flags(0x0800_0000)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}
