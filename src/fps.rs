//! Frames of the running game, read from Intel PresentMon (console version) when it sits next to
//! the app. PresentMon reads Windows frame events; the account must be in the Windows group
//! "Performance Log Users" (or the app run as administrator).
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the last two seconds of frames say.
#[derive(Default, Clone, Copy)]
pub struct Frames {
    pub fps: f64,
    /// time between frames, ms
    pub frame_ms: f64,
    /// how long the processor and the graphics worked on one frame, ms
    pub cpu_ms: f64,
    pub gpu_ms: f64,
}

#[derive(Default)]
struct Acc {
    /// arrival time, frame, processor busy, graphics busy
    rows: Vec<(Instant, f64, f64, f64)>,
}

pub struct Counter {
    child: Option<Child>,
    game: Option<String>,
    started: Option<Instant>,
    acc: Arc<Mutex<Acc>>,
}

/// PresentMon next to the installed app (newest by name), if any.
pub fn exe() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var("LOCALAPPDATA").ok()?).join("ZenbookControl");
    let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
            n.starts_with("presentmon") && n.ends_with(".exe")
        })
        .collect();
    found.sort();
    found.pop()
}

impl Counter {
    pub fn new() -> Self {
        Counter { child: None, game: None, started: None, acc: Arc::new(Mutex::new(Acc::default())) }
    }

    /// Follow the game that is running now (exe name), or stop when there is none.
    pub fn follow(&mut self, game: Option<&str>) {
        let same = self.game.as_deref() == game;
        let exited = self.child.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_some());
        if same && !exited {
            return;
        }
        if same && exited && self.started.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
            // PresentMon stopped on its own; try again a little later, not every second
            return;
        }
        self.stop();
        self.game = game.map(|s| s.to_string());
        let (Some(g), Some(pm)) = (game, exe()) else { return };
        let mut cmd = Command::new(pm);
        cmd.args([
            "--process_name", g, "--output_stdout", "--no_console_stats", "--v2_metrics",
            "--session_name", "ZenbookControl", "--stop_existing_session", "--terminate_on_proc_exit",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .creation_flags(0x0800_0000); // no console window
        self.started = Some(Instant::now());
        let Ok(mut child) = cmd.spawn() else { return };
        if let Some(out) = child.stdout.take() {
            let acc = self.acc.clone();
            std::thread::spawn(move || read_rows(out, acc));
        }
        self.child = Some(child);
    }

    pub fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Ok(mut a) = self.acc.lock() {
            a.rows.clear();
        }
    }

    /// Frames of the last two seconds; None when nothing came in.
    pub fn read(&self) -> Option<Frames> {
        let a = self.acc.lock().ok()?;
        let now = Instant::now();
        let recent: Vec<_> = a.rows.iter().filter(|r| now.duration_since(r.0) <= Duration::from_secs(2)).collect();
        if recent.len() < 5 {
            return None;
        }
        let n = recent.len() as f64;
        let frame = recent.iter().map(|r| r.1).sum::<f64>() / n;
        if frame <= 0.0 {
            return None;
        }
        Some(Frames {
            fps: 1000.0 / frame,
            frame_ms: frame,
            cpu_ms: recent.iter().map(|r| r.2).sum::<f64>() / n,
            gpu_ms: recent.iter().map(|r| r.3).sum::<f64>() / n,
        })
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_rows(out: std::process::ChildStdout, acc: Arc<Mutex<Acc>>) {
    let mut cols: Option<(usize, usize, usize)> = None;
    for line in BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        let f: Vec<&str> = line.split(',').collect();
        let Some((fi, ci, gi)) = cols else {
            let at = |name: &str| f.iter().position(|c| c.trim() == name);
            if let (Some(a), Some(b), Some(c)) = (at("FrameTime"), at("CPUBusy"), at("GPUBusy")) {
                cols = Some((a, b, c));
            }
            continue;
        };
        let num = |i: usize| f.get(i).and_then(|v| v.trim().parse::<f64>().ok());
        // the first frame of a swap chain has no time before it
        let (Some(fr), Some(c), Some(g)) = (num(fi), num(ci), num(gi)) else { continue };
        if !(0.5..=1000.0).contains(&fr) {
            continue;
        }
        let now = Instant::now();
        if let Ok(mut a) = acc.lock() {
            a.rows.push((now, fr, c, g));
            if a.rows.len() > 4000 {
                let cut = a.rows.len() - 2000;
                a.rows.drain(..cut);
            }
        }
    }
}
