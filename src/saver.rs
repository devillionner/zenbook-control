//! Energy-saving mode: Balanced plan, best power efficiency, Windows energy saver on battery,
//! capped cores and a dim screen. What was set before is kept in the config and put back later.
use crate::config::SaverBefore;
use crate::plan::{BOOST, PROC_MAX, PROC_MAX_P, SUB_PROC, pc};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::System::Power::{PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex};
use windows::core::GUID;

const NO_WINDOW: u32 = 0x0800_0000;
const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const SUB_SAVER: &str = "de830923-a562-41af-a086-e3a2c6bad2da";
const SAVER_LEVEL: &str = "e69653ca-cf7f-4f05-aa73-cb833fa90ad4";
/// power mode "best power efficiency" (overlay_scheme_min in powercfg)
const EFFICIENT: &str = "961cc777-2547-4f9d-8174-7d86181b8a7a";
const SCREEN: u32 = 30;
const SUB_VIDEO: &str = "7516b95f-f776-4464-8c53-06167f40cc99";
const LEVEL: &str = "aded5e82-b909-4619-9949-f5d71dac0bcb";
/// Highest core limit this mode allows, percent.
pub const CPU_TOP: u32 = 60;

// Power mode from Windows Settings, separately for the charger and the battery. powercfg changes
// only the one for the current power source; these are not in the `windows` crate.
#[link(name = "powrprof.dll", kind = "raw-dylib", modifiers = "+verbatim")]
unsafe extern "system" {
    fn PowerGetUserConfiguredACPowerMode(mode: *mut GUID) -> u32;
    fn PowerGetUserConfiguredDCPowerMode(mode: *mut GUID) -> u32;
    fn PowerSetUserConfiguredACPowerMode(mode: *const GUID) -> u32;
    fn PowerSetUserConfiguredDCPowerMode(mode: *const GUID) -> u32;
}

const NORMAL: &str = "00000000-0000-0000-0000-000000000000";
const FAST: &str = "ded574b5-45a0-4f42-8737-46345c09c238";

/// Power mode of Windows for a mode of the program: on the charger and on battery. Windows itself
/// switches between the two. None: a mode the program does not know, nothing is changed.
pub fn modes_of(profile: &str) -> Option<(&'static str, &'static str)> {
    match profile {
        crate::config::SAVER => Some((EFFICIENT, EFFICIENT)),
        "Тихий" => Some((NORMAL, EFFICIENT)),
        "Звичайний" | "Гра" => Some((FAST, NORMAL)),
        "Максимум" => Some((FAST, FAST)),
        _ => None,
    }
}

/// Name of a power mode as Windows itself shows it.
pub fn windows_name(id: &str) -> &'static str {
    match id {
        EFFICIENT => "Best power efficiency",
        FAST => "Best performance",
        _ => "Balanced",
    }
}

pub fn guid(s: &str) -> Option<GUID> {
    GUID::try_from(s).ok()
}

pub fn active_plan() -> Option<String> {
    let mut p: *mut GUID = std::ptr::null_mut();
    unsafe {
        if !PowerGetActiveScheme(None, &mut p).is_ok() || p.is_null() {
            return None;
        }
        let g = *p;
        let _ = LocalFree(Some(HLOCAL(p as *mut _)));
        Some(format!("{g:?}"))
    }
}

/// The power modes exist only in the Balanced plan, so it has to be the active one.
pub fn to_balanced() -> bool {
    active_plan().is_some_and(|p| p.eq_ignore_ascii_case(BALANCED)) || pc(&["/setactive", BALANCED])
}

/// Battery value of a setting in the Balanced plan.
fn read_dc(sub: &str, setting: &str) -> Option<u32> {
    let (plan, sub, setting) = (guid(BALANCED)?, guid(sub)?, guid(setting)?);
    let mut v = 0u32;
    let r = unsafe { PowerReadDCValueIndex(None, Some(&plan), Some(&sub), Some(&setting), &mut v) };
    (r == 0).then_some(v)
}

/// The same on the charger.
fn read_ac(sub: &str, setting: &str) -> Option<u32> {
    let (plan, sub, setting) = (guid(BALANCED)?, guid(sub)?, guid(setting)?);
    let mut v = 0u32;
    let r = unsafe { PowerReadACValueIndex(None, Some(&plan), Some(&sub), Some(&setting), &mut v) };
    r.is_ok().then_some(v)
}

fn write_ac(sub: &str, setting: &str, v: u32) -> bool {
    pc(&["/setacvalueindex", BALANCED, sub, setting, &v.to_string()])
}

fn write_dc(sub: &str, setting: &str, v: u32) -> bool {
    pc(&["/setdcvalueindex", BALANCED, sub, setting, &v.to_string()])
}

fn power_modes() -> (Option<String>, Option<String>) {
    let (mut ac, mut dc) = (GUID::zeroed(), GUID::zeroed());
    let (a, d) = unsafe { (PowerGetUserConfiguredACPowerMode(&mut ac), PowerGetUserConfiguredDCPowerMode(&mut dc)) };
    ((a == 0).then(|| format!("{ac:?}")), (d == 0).then(|| format!("{dc:?}")))
}

/// Set the power mode for the charger and the battery; None leaves it as it is.
pub fn set_power_modes(ac: Option<&str>, dc: Option<&str>) -> bool {
    let mut ok = true;
    if let Some(g) = ac.and_then(guid) {
        ok &= unsafe { PowerSetUserConfiguredACPowerMode(&g) } == 0;
    }
    if let Some(g) = dc.and_then(guid) {
        ok &= unsafe { PowerSetUserConfiguredDCPowerMode(&g) } == 0;
    }
    ok
}

fn powershell(script: &str) -> Option<String> {
    let o = Command::new("powershell").args(["-NoProfile", "-Command", script]).creation_flags(NO_WINDOW).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn brightness() -> Option<u32> {
    powershell("(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightness -ErrorAction Stop).CurrentBrightness")?
        .lines()
        .next()?
        .trim()
        .parse()
        .ok()
}

pub fn set_brightness(v: u32) -> bool {
    powershell(&format!(
        "$ErrorActionPreference='Stop'; Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods | Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=[uint32]0; Brightness=[byte]{}}} | Out-Null",
        v.min(100)
    ))
    .is_some()
}

/// Windows keeps a brightness for the charger and one for the battery. Setting it on the screen
/// changes both, but only when the screen really changes, so they are written here as well.
fn set_both(v: u32) -> bool {
    let v = v.min(100);
    write_ac(SUB_VIDEO, LEVEL, v);
    write_dc(SUB_VIDEO, LEVEL, v);
    set_brightness(v)
}

/// Brightness the user has set, read from the active power plan. Quick, unlike `brightness`, so it
/// can be read before a mode changes anything: with the energy saver on, Windows dims the screen itself.
pub fn chosen_brightness(ac: bool) -> Option<u32> {
    let (plan, sub, setting) = (guid(&active_plan()?)?, guid(SUB_VIDEO)?, guid(LEVEL)?);
    let mut v = 0u32;
    let ok = unsafe {
        if ac {
            PowerReadACValueIndex(None, Some(&plan), Some(&sub), Some(&setting), &mut v).is_ok()
        } else {
            PowerReadDCValueIndex(None, Some(&plan), Some(&sub), Some(&setting), &mut v) == 0
        }
    };
    (ok && v <= 100).then_some(v)
}

/// Setting the brightness goes through PowerShell, which takes up to a second or more, so it is
/// done on its own thread, one job after another.
pub enum Job {
    Dim,
    Restore(u32),
    /// the same for the blackout: set to 0, put back
    Black,
    Unblack(u32),
}

pub enum Done {
    Dimmed(bool),
    Restored(bool),
    Blacked(bool),
    Unblacked(bool),
}

pub struct Screen {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

impl Screen {
    pub fn start() -> Self {
        let (jobs, rx) = channel();
        let (tx, done) = channel();
        std::thread::spawn(move || {
            // brightness just put back: Windows may still change it while the energy saver turns off
            let mut check: Option<(u32, u32)> = None;
            loop {
                let job = match check {
                    None => rx.recv().ok(),
                    Some((v, left)) => match rx.recv_timeout(Duration::from_millis(2500)) {
                        Ok(j) => Some(j),
                        Err(RecvTimeoutError::Disconnected) => None,
                        Err(RecvTimeoutError::Timeout) => {
                            let now = brightness();
                            if now.is_some_and(|n| n != v) {
                                crate::trace(&format!("brightness: {now:?} instead of {v}, set again"));
                                set_brightness(v);
                            }
                            check = (left > 1).then_some((v, left - 1));
                            continue;
                        }
                    },
                };
                let Some(job) = job else { break };
                check = match job {
                    Job::Restore(v) | Job::Unblack(v) => Some((v, 2)),
                    _ => None,
                };
                let r = match job {
                    Job::Dim => Done::Dimmed(set_both(SCREEN)),
                    Job::Restore(v) => Done::Restored(set_both(v)),
                    Job::Black => Done::Blacked(set_brightness(0)),
                    Job::Unblack(v) => Done::Unblacked(set_both(v)),
                };
                if tx.send(r).is_err() {
                    break;
                }
            }
        });
        Screen { jobs, done }
    }

    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    pub fn poll(&self) -> Vec<Done> {
        self.done.try_iter().collect()
    }
}

/// What is set now, to put back when the mode is turned off. What `old` still holds was not
/// put back last time, so it wins. `light`: the brightness the user had.
pub fn snapshot(old: SaverBefore, light: Option<u32>) -> SaverBefore {
    let (mode_ac, mode_dc) = power_modes();
    charger_limits(SaverBefore {
        plan: old.plan.or_else(active_plan),
        mode_ac: old.mode_ac.or(mode_ac),
        mode_dc: old.mode_dc.or(mode_dc),
        saver_level: old.saver_level.or_else(|| read_dc(SUB_SAVER, SAVER_LEVEL)),
        cpu_max: old.cpu_max.or_else(|| read_dc(SUB_PROC, PROC_MAX)),
        cpu_max_p: old.cpu_max_p.or_else(|| read_dc(SUB_PROC, PROC_MAX_P)),
        boost: old.boost.or_else(|| read_dc(SUB_PROC, BOOST)),
        brightness: old.brightness.or(light),
        ..old
    })
}

/// Add the charger limits if missing: a snapshot made by an older version has none.
pub fn charger_limits(b: SaverBefore) -> SaverBefore {
    SaverBefore {
        cpu_max_ac: b.cpu_max_ac.or_else(|| read_ac(SUB_PROC, PROC_MAX)),
        cpu_max_p_ac: b.cpu_max_p_ac.or_else(|| read_ac(SUB_PROC, PROC_MAX_P)),
        boost_ac: b.boost_ac.or_else(|| read_ac(SUB_PROC, BOOST)),
        ..b
    }
}

/// Turn the mode on (all but the brightness). Returns what could not be changed.
pub fn enable(cpu_max: u32, boost: u32) -> Vec<&'static str> {
    let mut bad = Vec::new();
    let cpu = cpu_max.clamp(5, CPU_TOP);
    let mut ok = true;
    for write in [write_dc as fn(&str, &str, u32) -> bool, write_ac] {
        ok &= write(SUB_PROC, PROC_MAX, cpu);
        ok &= write(SUB_PROC, PROC_MAX_P, cpu);
        ok &= write(SUB_PROC, BOOST, boost.min(4));
    }
    if !ok {
        bad.push("частоту ядер");
    }
    if !write_dc(SUB_SAVER, SAVER_LEVEL, 100) {
        bad.push("заощадження заряду Windows");
    }
    if !pc(&["/setactive", BALANCED]) {
        bad.push("план живлення");
    }
    // power modes work only with the Balanced plan, so after it
    if !set_power_modes(Some(EFFICIENT), Some(EFFICIENT)) {
        bad.push("режим живлення Windows");
    }
    bad
}

/// Put back what `snapshot` saw, all but the brightness. What was put back is cleared in `b`,
/// so the rest can be tried again. Returns what could not be changed.
pub fn restore(b: &mut SaverBefore) -> Vec<&'static str> {
    let mut bad = Vec::new();
    let put = |v: &mut Option<u32>, write: fn(&str, &str, u32) -> bool, sub: &str, setting: &str| {
        if v.is_some_and(|x| write(sub, setting, x)) {
            *v = None;
        }
        v.is_none()
    };
    let mut ok = put(&mut b.cpu_max, write_dc, SUB_PROC, PROC_MAX);
    ok &= put(&mut b.cpu_max_p, write_dc, SUB_PROC, PROC_MAX_P);
    ok &= put(&mut b.boost, write_dc, SUB_PROC, BOOST);
    ok &= put(&mut b.cpu_max_ac, write_ac, SUB_PROC, PROC_MAX);
    ok &= put(&mut b.cpu_max_p_ac, write_ac, SUB_PROC, PROC_MAX_P);
    ok &= put(&mut b.boost_ac, write_ac, SUB_PROC, BOOST);
    if !ok {
        bad.push("частоту ядер");
    }
    if !put(&mut b.saver_level, write_dc, SUB_SAVER, SAVER_LEVEL) {
        bad.push("заощадження заряду Windows");
    }
    if set_power_modes(b.mode_ac.as_deref(), None) {
        b.mode_ac = None;
    }
    if set_power_modes(None, b.mode_dc.as_deref()) {
        b.mode_dc = None;
    }
    if b.mode_ac.is_some() || b.mode_dc.is_some() {
        bad.push("режим живлення Windows");
    }
    if pc(&["/setactive", b.plan.as_deref().unwrap_or("SCHEME_CURRENT")]) {
        b.plan = None;
    } else {
        bad.push("план живлення");
    }
    bad
}
