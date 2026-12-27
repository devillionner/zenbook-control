//! ASUS speaker volume boost, the same way MyASUS does it: ASUS's own helper tells Dolby
//! (no administrator needed). The state shown is what Dolby itself has saved.
use std::path::PathBuf;

const DOLBY_STATE: &str = "C:\\ProgramData\\Dolby\\DAX3\\Runtime.xml";

/// Boost gain Dolby applies now, in decibels (0 = off). None if Dolby's file cannot be read.
pub fn gain_db() -> Option<f32> {
    let xml = std::fs::read_to_string(DOLBY_STATE).ok()?;
    let v = xml.split("<VlldpSystemGain value=\"").nth(1)?.split('"').next()?;
    Some(v.parse::<i32>().ok()? as f32 / 16.0)
}

fn helper() -> Option<PathBuf> {
    let store = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()) + "\\System32\\DriverStore\\FileRepository";
    std::fs::read_dir(store)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("asussci2.inf_"))
        .map(|e| e.path().join("ASUSOptimization\\AsusHotkey.exe"))
        .filter(|p| p.is_file())
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

/// False if the ASUS helper is missing or did not start.
pub fn set_boost(on: bool) -> bool {
    let arg = if on { "-DolbyBoostEnable" } else { "-DolbyBoostDisable" };
    helper().is_some_and(|h| std::process::Command::new(h).arg(arg).spawn().is_ok())
}
