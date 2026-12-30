//! Updates itself from GitHub: every change on main is built there into a release. A newer one is
//! downloaded, started once as a check, and put in place of the running exe.
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const REPO: &str = "https://github.com/devillionner/zenbook-control";
/// no console window
const NO_WINDOW: u32 = 0x0800_0000;
/// Commit this exe was built from; None when built by hand without git.
const COMMIT: Option<&str> = option_env!("ZC_COMMIT");
/// Built on GitHub, so it may replace itself wherever it lies.
const RELEASE: bool = option_env!("ZC_RELEASE").is_some();
/// Start the exe only to see that it runs.
pub const CHECK: &str = "--check";
/// Wait for the old copy (process id follows) to close first.
pub const AFTER: &str = "--after";

#[derive(Clone, PartialEq)]
pub enum State {
    Idle,
    Checking,
    Latest,
    Downloading,
    /// new exe is in place, the program has to start again
    Ready,
    Failed(String),
}

pub struct Updater {
    state: Arc<Mutex<State>>,
    busy: Arc<AtomicBool>,
}

impl Updater {
    pub fn new() -> Self {
        me();
        Updater { state: Arc::new(Mutex::new(State::Idle)), busy: Default::default() }
    }

    pub fn state(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or(State::Idle)
    }

    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// Look for a new version in the background. `at_start`: right after Windows starts there may
    /// be no network yet, so try for a few minutes.
    pub fn check(&self, at_start: bool) {
        if self.state() == State::Ready || self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let (state, busy) = (self.state.clone(), self.busy.clone());
        std::thread::spawn(move || {
            let set = |s: State| {
                if let Ok(mut g) = state.lock() {
                    *g = s;
                }
            };
            set(State::Checking);
            let end = run(&set, if at_start { 10 } else { 1 }).unwrap_or_else(State::Failed);
            if let State::Failed(e) = &end {
                crate::trace(&format!("update: {e}"));
            }
            set(end);
            busy.store(false, Ordering::SeqCst);
        });
    }
}

/// Path of this exe, remembered at start: later the file may have been renamed.
fn me() -> Option<&'static Path> {
    static ME: OnceLock<Option<PathBuf>> = OnceLock::new();
    ME.get_or_init(|| std::env::current_exe().ok()).as_deref()
}

/// Installed with install-app.ps1: %LOCALAPPDATA%\ZenbookControl
fn installed(exe: &Path) -> bool {
    let home = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("ZenbookControl"));
    home.is_some_and(|h| exe.parent().is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(h.as_os_str())))
}

fn run(set: &dyn Fn(State), tries: u32) -> Result<State, String> {
    let me = me().ok_or("невідомо, де лежить програма")?;
    // a copy started from the build folder is being worked on: leave it alone
    if !RELEASE && !installed(me) {
        return Err("ця копія зібрана вручну й не встановлена".into());
    }
    let mut left = tries;
    let (commit, tag) = loop {
        match newest() {
            Ok(v) => break v,
            Err(e) if left <= 1 => return Err(e),
            Err(_) => {}
        }
        left -= 1;
        std::thread::sleep(Duration::from_secs(30));
    };
    if COMMIT == Some(commit.as_str()) {
        return Ok(State::Latest);
    }
    set(State::Downloading);
    // next to the program, with an .exe name so that it can be started
    let new = me.with_file_name("zenbook-control-new.exe");
    curl(&format!("{REPO}/releases/download/{tag}/zenbook-control.exe"), Some(&new))?;
    let runs = Command::new(&new).arg(CHECK).creation_flags(NO_WINDOW).status().is_ok_and(|s| s.success());
    if !runs {
        let _ = std::fs::remove_file(&new);
        return Err("нова версія не запускається, лишив стару".into());
    }
    install(&new, me)?;
    crate::trace(&format!("update: installed {tag} {commit}"));
    Ok(State::Ready)
}

/// curl comes with Windows 10 and 11.
fn curl(url: &str, to: Option<&Path>) -> Result<String, String> {
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let mut c = Command::new(PathBuf::from(sys).join("System32").join("curl.exe"));
    c.creation_flags(NO_WINDOW).stdin(Stdio::null());
    c.args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "20", "--max-time", "600"]);
    if let Some(p) = to {
        c.arg("-o").arg(p);
    }
    let o = c.arg(url).output().map_err(|_| "не знайдено curl".to_string())?;
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).trim().to_string());
    }
    crate::trace(&format!("update: {url}: {}", String::from_utf8_lossy(&o.stderr).trim()));
    // 22: the server answered with an error, such as "no such file"
    Err(if o.status.code() == Some(22) { "на GitHub немає готової версії" } else { "немає зв'язку з GitHub" }.into())
}

/// Commit and tag of the newest release.
fn newest() -> Result<(String, String), String> {
    let s = curl(&format!("{REPO}/releases/latest/download/version.txt"), None)?;
    let mut w = s.split_whitespace();
    match (w.next(), w.next()) {
        (Some(c), Some(t)) if c.len() == 40 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => Ok((c.into(), t.into())),
        _ => Err("незрозуміла відповідь GitHub".into()),
    }
}

/// Windows lets a running exe be renamed, not overwritten: the old one steps aside.
fn install(new: &Path, me: &Path) -> Result<(), String> {
    let old = me.with_extension("old");
    let e = |e: std::io::Error| format!("не вдалося замінити файл програми: {e}");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(me, &old).map_err(e)?;
    if let Err(x) = std::fs::rename(new, me) {
        let _ = std::fs::rename(&old, me);
        return Err(e(x));
    }
    Ok(())
}

/// Start the new version; it waits until this one has closed.
pub fn start_new(minimized: bool) -> bool {
    let Some(exe) = me() else { return false };
    let mut c = Command::new(exe);
    c.arg(AFTER).arg(std::process::id().to_string());
    if minimized {
        c.arg(crate::autostart::FLAG);
    }
    c.spawn().is_ok()
}

/// Called first thing in the new version, see `start_new`.
pub fn wait_for_old() {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let mut args = std::env::args().skip_while(|a| a != AFTER).skip(1);
    let Some(pid) = args.next().and_then(|p| p.parse().ok()) else { return };
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, 30_000);
            let _ = CloseHandle(h);
        }
    }
}
