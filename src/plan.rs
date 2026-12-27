//! Windows power plan knobs (same as Control Panel > Power Options), applied to the active plan.
use std::os::windows::process::CommandExt;
use std::process::Command;

const NO_WINDOW: u32 = 0x0800_0000;
pub const SUB_PROC: &str = "54533251-82be-4824-96c1-47b60b740d00";
pub const PROC_MAX: &str = "bc5038f7-23e0-4960-96da-33abaf5935ec";
/// the same limit for the performance cores, which have their own setting
pub const PROC_MAX_P: &str = "bc5038f7-23e0-4960-96da-33abaf5935ed";
pub const BOOST: &str = "be337238-0d82-4146-a960-4f3749d470c7";

pub fn pc(args: &[&str]) -> bool {
    Command::new("powercfg")
        .args(args)
        .creation_flags(NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// cpu_max: 5..=100 percent. boost: 0 = off, 1 = on, 2 = aggressive.
pub fn apply(cpu_max: u32, boost: u32) -> bool {
    let m = cpu_max.clamp(5, 100).to_string();
    let b = boost.min(4).to_string();
    let mut ok = true;
    for kind in ["/setacvalueindex", "/setdcvalueindex"] {
        ok &= pc(&[kind, "SCHEME_CURRENT", SUB_PROC, PROC_MAX, &m]);
        ok &= pc(&[kind, "SCHEME_CURRENT", SUB_PROC, PROC_MAX_P, &m]);
        ok &= pc(&[kind, "SCHEME_CURRENT", SUB_PROC, BOOST, &b]);
    }
    ok & pc(&["/setactive", "SCHEME_CURRENT"])
}
