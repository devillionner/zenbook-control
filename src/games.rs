//! Finds a running game: an exe from a game library folder (Steam, Epic, GOG, Xbox)
//! or one the user listed by name. Scans in a background thread every few seconds.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

const LIBRARIES: [&str; 5] = [
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\gog galaxy\\games\\",
    "\\xboxgames\\",
    "\\riot games\\",
];
/// Helpers that live in game folders but are not the game itself.
const SKIP_DIRS: [&str; 6] = [
    "\\steamworks shared\\", "\\xboxgames\\gamesave\\", "\\_commonredist\\", "\\wallpaper_engine\\", "\\lossless scaling\\", "\\launcher\\",
];
const SKIP_FILES: [&str; 13] = [
    "crash", "report", "unins", "redist", "setup", "install", "anticheat", "helper", "update", "vc_", "launcher", "subprocess", "cefsharp",
];

pub struct Watcher {
    pub extra: Arc<Mutex<Vec<String>>>,
    pub found: Arc<Mutex<Option<String>>>,
    /// The game whose frames are limited: `found`, or else Roblox. Roblox stays running after its
    /// window is closed, so it gets no game mode and no report.
    pub limited: Arc<Mutex<Option<String>>>,
}

impl Watcher {
    pub fn start(extra: Vec<String>) -> Self {
        let extra = Arc::new(Mutex::new(extra));
        let found = Arc::new(Mutex::new(None));
        let limited = Arc::new(Mutex::new(None));
        let (e, f, l) = (extra.clone(), found.clone(), limited.clone());
        std::thread::spawn(move || {
            let mut cache: HashMap<u32, Option<String>> = HashMap::new();
            let mut prev: Vec<String> = Vec::new();
            loop {
                let list = e.lock().map(|v| v.clone()).unwrap_or_default();
                if list != prev {
                    cache.clear();
                    prev = list.clone();
                }
                let g = scan(&list, &mut cache);
                let (g, roblox) = g.unwrap_or_default();
                if let Ok(mut s) = l.lock() {
                    *s = g.clone().or(roblox.then(|| "RobloxPlayerBeta.exe".to_string()));
                }
                if let Ok(mut s) = f.lock() {
                    *s = g;
                }
                std::thread::sleep(Duration::from_secs(3));
            }
        });
        Watcher { extra, found, limited }
    }
}

fn wide_to_string(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}

fn image_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Is this exe a game? Returns its file name if so.
fn judge(path: &str, extra: &[String]) -> Option<String> {
    let low = path.to_lowercase();
    let file = low.rsplit('\\').next().unwrap_or(&low).to_string();
    let name = path.rsplit('\\').next().unwrap_or(path).to_string();
    if extra.iter().any(|x| x.trim().to_lowercase() == file) {
        return Some(name);
    }
    if !file.ends_with(".exe") || !LIBRARIES.iter().any(|l| low.contains(l)) {
        return None;
    }
    if SKIP_DIRS.iter().any(|d| low.contains(d)) || SKIP_FILES.iter().any(|w| file.contains(w)) {
        return None;
    }
    Some(name)
}

fn scan(extra: &[String], cache: &mut HashMap<u32, Option<String>>) -> Option<(Option<String>, bool)> {
    let mut roblox = false;
    let mut seen = Vec::new();
    let mut hit = None;
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let pid = e.th32ProcessID;
            seen.push(pid);
            let exe = wide_to_string(&e.szExeFile);
            roblox |= exe.eq_ignore_ascii_case("RobloxPlayerBeta.exe");
            let v = cache
                .entry(pid)
                .or_insert_with(|| image_path(pid).and_then(|p| judge(&p, extra)).or_else(|| {
                    // no access to the path: still match the user's own list by name
                    extra.iter().any(|x| x.trim().eq_ignore_ascii_case(&exe)).then(|| exe.clone())
                }));
            if hit.is_none() {
                hit = v.clone();
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    cache.retain(|pid, _| seen.contains(pid));
    Some((hit, roblox))
}

/// Turn the text the user typed into exe names.
pub fn parse_list(s: &str) -> Vec<String> {
    s.split([',', ';', '\n'])
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .map(|x| if x.to_lowercase().ends_with(".exe") { x } else { format!("{x}.exe") })
        .collect()
}
