//! Updates itself from the main branch on GitHub: a private clone next to the program is pulled
//! with the user's own git sign-in, built with the local Rust, checked, and put in place of the
//! running exe. Nothing is replaced until the new build has started once without an error.
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const REPO: &str = "https://github.com/devillionner/zenbook-control.git";
const EXE: &str = "zenbook-control.exe";
/// no console window
const NO_WINDOW: u32 = 0x0800_0000;
/// idle priority, inherited by the compiler, so a build does not slow anything else down
const IDLE: u32 = 0x0000_0040;
/// Commit this exe was built from; None when built by hand without git.
const COMMIT: Option<&str> = option_env!("ZC_COMMIT");
/// Start the exe only to see that it runs.
pub const CHECK: &str = "--check";
/// Wait for the old copy (process id follows) to close first.
pub const AFTER: &str = "--after";

#[derive(Clone, PartialEq)]
pub enum State {
    Idle,
    Checking,
    Latest,
    /// a new version waits: the battery is almost empty and there is no charger
    WaitCharger,
    Building,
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
    pub fn check(&self, at_start: bool, enough_power: fn() -> bool) {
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
            let end = run(&set, if at_start { 10 } else { 1 }, enough_power).unwrap_or_else(State::Failed);
            if let State::Failed(e) = &end {
                crate::trace(&format!("update: {e}"));
            }
            set(end);
            busy.store(false, Ordering::SeqCst);
        });
    }
}

/// %LOCALAPPDATA%\ZenbookControl
fn home() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("ZenbookControl"))
}

fn run(set: &dyn Fn(State), tries: u32, enough_power: fn() -> bool) -> Result<State, String> {
    let home = home().ok_or("немає папки LOCALAPPDATA")?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    // a copy started from the build folder is being worked on: leave it alone
    if !me.parent().is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(home.as_os_str())) {
        return Err("оновлюється лише встановлена програма (install-app.ps1)".into());
    }
    let mut left = tries;
    let head = loop {
        match remote_head() {
            Ok(h) => break h,
            Err(e) if left <= 1 => return Err(e),
            Err(_) => {}
        }
        left -= 1;
        std::thread::sleep(Duration::from_secs(30));
    };
    if COMMIT == Some(head.as_str()) {
        return Ok(State::Latest);
    }
    while !enough_power() {
        set(State::WaitCharger);
        std::thread::sleep(Duration::from_secs(20));
    }
    set(State::Building);
    let src = home.join("src");
    let commit = pull(&src)?;
    if COMMIT == Some(commit.as_str()) {
        return Ok(State::Latest);
    }
    let new = build(&src, &commit, &home.join("update.log"))?;
    install(&new, &me)?;
    crate::trace(&format!("update: installed {commit}"));
    Ok(State::Ready)
}

fn command(exe: &str) -> Command {
    let mut c = Command::new(exe);
    c.creation_flags(NO_WINDOW | IDLE).stdin(Stdio::null());
    c
}

/// Never opens a sign-in window: it uses the sign-in git already has, or fails.
fn git(args: &[&str]) -> Result<String, String> {
    let o: Output = command("git")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .output()
        .map_err(|_| "не знайдено git".to_string())?;
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).trim().to_string());
    }
    let e = String::from_utf8_lossy(&o.stderr);
    crate::trace(&format!("update: git {}: {}", args.first().unwrap_or(&""), e.trim()));
    let l = e.to_lowercase();
    Err(if l.contains("resolve host") || l.contains("connect") || l.contains("timed out") {
        "немає зв'язку з GitHub".into()
    } else if ["authentication", "username", "credential", "not found", "403"].iter().any(|w| l.contains(w)) {
        "git на цьому ноутбуці не має доступу до репозиторію, увійди в GitHub".into()
    } else {
        "git повернув помилку, подробиці в zenbook-control.log".into()
    })
}

fn remote_head() -> Result<String, String> {
    let s = git(&["ls-remote", REPO, "refs/heads/main"])?;
    let h = s.split_whitespace().next().unwrap_or("");
    if h.len() == 40 { Ok(h.to_string()) } else { Err("на GitHub немає гілки main".into()) }
}

/// Newest main in `src`; returns its commit.
fn pull(src: &Path) -> Result<String, String> {
    let dir = src.to_string_lossy();
    if git(&["-C", &dir, "rev-parse", "--verify", "HEAD"]).is_err() {
        // missing, or a clone cut short
        if src.exists() {
            std::fs::remove_dir_all(src).map_err(|e| e.to_string())?;
        }
        git(&["clone", "--quiet", "--depth", "1", "--branch", "main", REPO, &dir])?;
    } else {
        git(&["-C", &dir, "fetch", "--quiet", "--depth", "1", REPO, "main"])?;
        git(&["-C", &dir, "reset", "--quiet", "--hard", "FETCH_HEAD"])?;
    }
    git(&["-C", &dir, "rev-parse", "HEAD"])
}

fn build(src: &Path, commit: &str, log: &Path) -> Result<PathBuf, String> {
    let out = std::fs::File::create(log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let cargo = std::env::var_os("USERPROFILE")
        .map(|u| PathBuf::from(u).join(".cargo").join("bin").join("cargo.exe"))
        .filter(|p| p.exists())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "cargo".into());
    let target = src.join("target");
    let ok = command(&cargo)
        .args(["build", "--release", "--locked"])
        .current_dir(src)
        .env("ZC_COMMIT", commit)
        .env("CARGO_TARGET_DIR", &target)
        .stdout(out)
        .stderr(err)
        .status()
        .map_err(|_| "не знайдено cargo (Rust)".to_string())?
        .success();
    if !ok {
        return Err("нова версія не зібралася, подробиці в update.log".into());
    }
    let exe = target.join("release").join(EXE);
    let runs = command(&exe.to_string_lossy()).arg(CHECK).status().is_ok_and(|s| s.success());
    if runs { Ok(exe) } else { Err("нова версія не запускається, лишив стару".into()) }
}

/// Windows lets a running exe be renamed, not overwritten: the old one steps aside.
fn install(new: &Path, me: &Path) -> Result<(), String> {
    let (next, old) = (me.with_extension("new"), me.with_extension("old"));
    let e = |e: std::io::Error| format!("не вдалося замінити файл програми: {e}");
    std::fs::copy(new, &next).map_err(e)?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(me, &old).map_err(e)?;
    if let Err(x) = std::fs::rename(&next, me) {
        let _ = std::fs::rename(&old, me);
        return Err(e(x));
    }
    Ok(())
}

/// Start the new version; it waits until this one has closed.
pub fn start_new(minimized: bool) -> bool {
    let Some(exe) = home().map(|h| h.join(EXE)) else { return false };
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
