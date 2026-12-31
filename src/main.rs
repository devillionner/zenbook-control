#![windows_subsystem = "windows"]
mod arc;
mod tray;
mod theme;
mod backdrop;
mod atk;
mod autostart;
mod battery;
mod blackout;
mod config;
mod display;
mod fps;
mod games;
mod lid;
mod plan;
mod saver;
mod sensors;
mod single;
mod sound;
mod update;

use eframe::egui;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, GetSystemPowerStatus, SYSTEM_POWER_STATUS, SetThreadExecutionState};

struct App {
    cfg: config::Config,
    /// lid action of the active plan, read once a second
    lid_now: Option<(u32, u32)>,
    /// why the lid setting could not be changed
    lid_err: Option<&'static str>,
    atk: Option<atk::Atk>,
    sens: sensors::Sensors,
    last: sensors::Reading,
    hist: VecDeque<sensors::Reading>,
    tick: Instant,
    fan: Option<u32>,
    mode_raw: Option<u32>,
    /// seconds in a row that the laptop has been in another fan mode than the chosen one
    drift: u32,
    /// frame limit last given to the graphics driver
    fps_set: Option<arc::Endurance>,
    status: String,
    batt: Option<battery::Battery>,
    batt_w: Option<f64>,
    batt_state: u32,
    psr_reg: Option<bool>,
    last_save: Instant,
    measure: Option<Measure>,
    games: games::Watcher,
    /// game that switched the mode, the mode to go back to, and when the game was last seen
    game: Option<String>,
    before_game: Option<usize>,
    game_gone: Option<Instant>,
    games_text: String,
    autostart: bool,
    start_minimized: bool,
    /// set by «Вийти» in the tray menu: then the window's X really closes
    quitting: bool,
    hidden: bool,
    test_hide: Option<std::time::Instant>,
    test_step: u8,
    tab: u8,
    status_seen: String,
    status_since: Instant,
    shot: Option<ShotPlan>,
    tray: Option<tray::Tray>,
    look: Option<theme::Look>,
    /// look shown now (the saved one, or another while taking pictures)
    view_theme: usize,
    /// the game running now and what it has used so far
    run: Option<GameRun>,
    /// sample report, only while taking pictures of the window; never saved
    demo: Option<config::GameReport>,
    /// window handle, for the see-through glass of Hyperglass
    hwnd: isize,
    /// look for which the glass backdrop was last set
    backdrop_for: Option<usize>,
    /// scroll position forced while taking pictures
    shot_scroll: Option<f32>,
    /// the full description of the mode is open
    mode_more: bool,
    /// frames of the running game, from PresentMon
    frames: fps::Counter,
    single: single::Single,
    screen: saver::Screen,
    blackout: blackout::Blackout,
    /// no new blackout before this time, while a mode change still sets the brightness
    blackout_after: Instant,
    /// charger plugged in and Windows uptime (ms) at the last sensor tick
    ac_was: bool,
    tick_ms: u64,
    /// when to set the mode again after a charger change or sleep
    reapply_at: Option<Instant>,
    updater: update::Updater,
    /// the "new version is ready" message was shown
    update_told: bool,
}

struct GameRun {
    name: String,
    n: u64,
    pkg: f64,
    cpu: f64,
    gpu: f64,
    gpu_max: f64,
    temp: f64,
    temp_max: f64,
    util: f64,
    fps: f64,
    fps_n: u64,
    throttle: u64,
    short: u64,
    unplugged: u64,
    modes: Vec<u64>,
    gone: Option<Instant>,
}

impl GameRun {
    fn new(name: String, modes: usize) -> Self {
        let name = name.trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
        GameRun {
            name, n: 0, pkg: 0.0, cpu: 0.0, gpu: 0.0, gpu_max: 0.0, temp: 0.0, temp_max: 0.0,
            util: 0.0, fps: 0.0, fps_n: 0, throttle: 0, short: 0, unplugged: 0, modes: vec![0; modes.max(1)], gone: None,
        }
    }

    fn add(&mut self, r: &sensors::Reading, ac: bool, draining: bool, mode: usize) {
        self.n += 1;
        self.pkg += r.pkg_w;
        self.cpu += r.cpu_w;
        self.gpu += r.gpu_w;
        self.gpu_max = self.gpu_max.max(r.gpu_w);
        self.temp += r.temp_c;
        self.temp_max = self.temp_max.max(r.temp_c);
        self.util += r.gpu_util;
        if r.passive < 99.5 {
            self.throttle += 1;
        }
        if !ac {
            self.unplugged += 1;
        } else if draining {
            self.short += 1;
        }
        if let Some(m) = self.modes.get_mut(mode) {
            *m += 1;
        }
    }

    fn report(&self, profiles: &[config::Profile]) -> config::GameReport {
        let n = self.n.max(1) as f64;
        let top = self.modes.iter().enumerate().max_by_key(|(_, c)| **c).map(|(i, _)| i).unwrap_or(0);
        config::GameReport {
            name: self.name.clone(),
            ended: now_text(),
            secs: self.n,
            mode: profiles.get(top).map(|p| p.name.clone()).unwrap_or_default(),
            pkg: self.pkg / n,
            cpu: self.cpu / n,
            gpu: self.gpu / n,
            gpu_max: self.gpu_max,
            temp: self.temp / n,
            temp_max: self.temp_max,
            util: self.util / n,
            throttle_secs: self.throttle,
            short_secs: self.short,
            unplugged_secs: self.unplugged,
            fps: if self.fps_n > 0 { self.fps / self.fps_n as f64 } else { 0.0 },
        }
    }
}

/// Local date and time, e.g. "18.12 о 21:40".
fn now_text() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}.{:02} о {:02}:{:02}", t.wDay, t.wMonth, t.wHour, t.wMinute)
}

/// "1 год 12 хв" or "35 хв".
fn dur(secs: u64) -> String {
    let m = (secs + 30) / 60;
    if m >= 60 { format!("{} год {} хв", m / 60, m % 60) } else { format!("{m} хв") }
}

struct Measure {
    start: Instant,
    profile: usize,
    stop: Arc<AtomicBool>,
    samples: Vec<f64>,
}

/// Startup trace in %TEMP%\zenbook-control.log (helps when the window does not open).
pub fn trace(msg: &str) {
    use std::io::Write;
    let p = std::env::temp_dir().join("zenbook-control.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{msg}");
    }
}

/// Time since Windows started, sleep included.
fn uptime_ms() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}

/// Name of a game as it is kept in the settings: small letters, no .exe.
fn game_key(name: &str) -> String {
    let low = name.to_lowercase();
    low.strip_suffix(".exe").unwrap_or(&low).to_string()
}

fn power_status() -> (bool, u8) {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe {
        let _ = GetSystemPowerStatus(&mut s);
    }
    (s.ACLineStatus == 1, s.BatteryLifePercent)
}

impl App {
    fn new(single: single::Single) -> Self {
        trace("new: config");
        let cfg = config::load();
        trace("new: atk");
        let atk = atk::Atk::open();
        trace("new: sensors");
        let sens = sensors::Sensors::new();
        trace("new: battery");
        let batt = battery::Battery::open();
        trace("new: psr");
        let psr_reg = display::psr_enabled();
        trace("new: done");
        let mut a = App {
            lid_now: lid::now(),
            lid_err: None,
            atk,
            sens,
            last: Default::default(),
            hist: VecDeque::new(),
            tick: Instant::now() - Duration::from_secs(5),
            fan: None,
            mode_raw: None,
            drift: 0,
            fps_set: None,
            status: String::new(),
            batt,
            batt_w: None,
            batt_state: 0,
            psr_reg,
            last_save: Instant::now(),
            measure: None,
            games: games::Watcher::start(cfg.game_exes.clone()),
            game: None,
            before_game: None,
            game_gone: None,
            games_text: cfg.game_exes.join(", "),
            autostart: autostart::enabled(),
            start_minimized: std::env::args().any(|a| a == autostart::FLAG),
            quitting: false,
            hidden: false,
            test_hide: std::env::var_os("ZC_TEST_HIDE").map(|_| std::time::Instant::now()),
            test_step: 0,
            tab: 0,
            status_seen: String::new(),
            status_since: Instant::now(),
            shot: std::env::var_os("ZC_SHOT_DIR").map(|d| ShotPlan::new(d.into())),
            shot_scroll: None,
            mode_more: false,
            frames: fps::Counter::new(),
            single,
            screen: saver::Screen::start(),
            blackout: Default::default(),
            blackout_after: Instant::now(),
            ac_was: power_status().0,
            tick_ms: uptime_ms(),
            reapply_at: None,
            updater: update::Updater::new(),
            update_told: false,
            hwnd: 0,
            backdrop_for: None,
            tray: None,
            look: None,
            view_theme: 0,
            run: None,
            demo: None,
            cfg,
        };
        a.view_theme = a.cfg.theme;
        if a.shot.is_some() && a.cfg.last_game.is_none() {
            a.demo = Some(config::GameReport {
                name: "PathOfExileSteam".into(), ended: now_text(), secs: 3720, mode: "Максимум".into(),
                pkg: 27.4, cpu: 13.1, gpu: 12.2, gpu_max: 16.8, temp: 88.0, temp_max: 96.0, util: 97.0,
                throttle_secs: 410, short_secs: 95, unplugged_secs: 0, fps: 41.0,
            });
        }
        // left dark by a crash or a shutdown during the blackout
        if let Some(v) = a.cfg.dim_saved {
            a.screen.send(saver::Job::Unblack(v));
        }
        if a.cfg.apply_on_start {
            a.apply(a.cfg.active);
            a.apply_battery();
        } else if let Some(v) = a.atk.as_ref().and_then(|x| x.get(atk::DEV_BATTERY_LIMIT)) {
            // show the limit the laptop really has now (0 = no limit set)
            a.cfg.battery_limit = if (40..=100).contains(&v) { v } else { 100 };
        }
        if !a.cfg.apply_on_start && a.saver_on() {
            // the energy-saving mode stays on after a restart until it is turned off
        } else if !a.cfg.apply_on_start {
            // highlight the mode the laptop is really in now
            if let Some(m) = a.atk.as_ref().and_then(|x| x.get(atk::DEV_MODE)) {
                if let Some(i) = a.cfg.profiles.iter().position(|p| p.asus_mode == m && p.name != config::SAVER) {
                    a.cfg.active = i;
                }
            }
        }
        // the charger was plugged in or pulled while the app was closed
        let follow = a.cfg.auto_saver || a.cfg.saver_auto;
        if !follow || a.cfg.last_ac.is_none() {
            a.cfg.last_ac = Some(a.ac_was);
        } else if a.cfg.last_ac != Some(a.ac_was) {
            a.reapply_at = Some(Instant::now() + Duration::from_secs(3));
        }
        if a.cfg.auto_update && a.shot.is_none() {
            a.updater.check(true);
        }
        a.lid_follow();
        // remember which PSR setting was active when Windows started
        let now_min = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 60).unwrap_or(0);
        let up_min = uptime_ms() / 60_000;
        let boot = now_min.saturating_sub(up_min);
        if boot.abs_diff(a.cfg.boot_min) > 2 {
            a.cfg.boot_min = boot;
            a.cfg.psr_at_boot = a.psr_reg;
            config::save(&a.cfg);
        }
        a
    }

    fn apply(&mut self, i: usize) {
        self.apply_mode(i, true);
    }

    /// `light`: the brightness may change too (not when only setting the same mode again).
    fn apply_mode(&mut self, i: usize, light: bool) {
        let Some(p) = self.cfg.profiles.get(i).cloned() else { return };
        if self.measure.is_some() {
            self.stop_measure(false);
        }
        // the mode sets its own brightness: wake first, so the two do not mix
        if self.blackout.dark() {
            self.unblack();
            self.blackout_after = Instant::now() + Duration::from_secs(15);
        }
        let saver = self.saver_mode() == Some(i);
        let first = saver && !self.saver_on();
        let mut bad = Vec::new();
        if saver {
            let old = self.cfg.saver.take().unwrap_or_default();
            // on disk before anything changes, so it can be put back even after a crash
            self.cfg.saver = Some(if first { saver::snapshot(old) } else { saver::charger_limits(old) });
            self.cfg.active = i;
            config::save(&self.cfg);
        } else if let Some(mut b) = self.cfg.saver.take() {
            // leaving the energy-saving mode: first put back what it changed;
            // what fails stays in the config and is tried again with the next mode change
            bad = saver::restore(&mut b);
            if let Some(v) = b.brightness.filter(|_| light) {
                // cleared when the screen thread reports it is done
                self.screen.send(saver::Job::Restore(v));
            }
            self.cfg.saver = (b != Default::default()).then_some(b);
        }
        self.cfg.active = i;
        if first && light {
            let known = self.cfg.saver.as_ref().is_some_and(|b| b.brightness.is_some());
            self.screen.send(if known { saver::Job::Dim } else { saver::Job::Read });
        }
        let asus = self.atk.as_ref().map(|a| a.set(atk::DEV_MODE, p.asus_mode)).unwrap_or(false);
        let win = if saver {
            bad = saver::enable(p.cpu_max, p.boost);
            true
        } else {
            plan::apply(p.cpu_max, p.boost)
        };
        config::save(&self.cfg);
        // the mode may have switched the power plan
        self.lid_follow();
        self.status = match (asus, win) {
            (true, true) if !bad.is_empty() => format!("«{}»: не вдалося змінити {}.", p.name, bad.join(", ")),
            (true, true) => format!("Увімкнено режим «{}».", p.name),
            (false, _) => format!("«{}»: вентилятор ASUS не перемкнувся, перевір драйвер ASUS System Control Interface.", p.name),
            (true, false) => format!("«{}»: вентилятор перемкнувся, але план живлення Windows не змінився.", p.name),
        };
    }

    /// Checkbox on: the active power plan has to have the lid option too.
    /// Checkbox off: only try again to put back what could not be put back.
    fn lid_follow(&mut self) {
        if self.cfg.lid_on {
            if lid::now() != Some(lid::OPEN) {
                self.lid_open();
            }
        } else if !self.cfg.lid_saved.is_empty() {
            self.lid_restore();
        }
        self.lid_now = lid::now();
    }

    /// A click on the checkbox.
    fn set_lid(&mut self, on: bool) {
        self.cfg.lid_on = on && self.lid_open();
        if !self.cfg.lid_on {
            // after a failed turn on this undoes a half-done change and keeps its error
            let err = self.lid_err.filter(|_| on);
            self.lid_restore();
            self.lid_err = err.or(self.lid_err);
        }
        config::save(&self.cfg);
        self.lid_now = lid::now();
    }

    fn lid_open(&mut self) -> bool {
        self.lid_err = match lid::remember(&mut self.cfg.lid_saved) {
            Some((plan, _)) => {
                // on disk before anything changes, so it can be put back even after a crash
                config::save(&self.cfg);
                (!lid::open(&plan)).then_some("Не вдалося змінити дію кришки (powercfg). Ноутбук може заснути, коли її закриєш. Можливо, потрібні права адміністратора.")
            }
            None => Some("Не вдалося прочитати дію кришки в плані живлення, тому нічого не змінено."),
        };
        self.lid_err.is_none()
    }

    fn lid_restore(&mut self) {
        self.lid_err = (!lid::restore(&mut self.cfg.lid_saved))
            .then_some("Не вдалося повернути попередню дію кришки (powercfg). Можливо, потрібні права адміністратора.");
        config::save(&self.cfg);
    }

    /// Set the current mode and the charge limit again: Windows and the ASUS firmware may
    /// drop them when the charger changes or after sleep. The brightness stays as it is.
    fn reapply(&mut self) {
        let status = self.status.clone();
        self.apply_mode(self.cfg.active, false);
        self.apply_battery();
        if !is_problem(&self.status) {
            self.status = status;
        }
        self.fps_set = None;
        trace("power: mode set again");
    }

    /// The ASUS service keeps its own fan mode for the charger and for the battery and sets it on
    /// its own, for example after sleep. Put the chosen one back without asking the user.
    fn hold_fan_mode(&mut self) {
        let want = self.cfg.profiles.get(self.cfg.active).map(|p| p.asus_mode);
        let (Some(now), Some(want)) = (self.mode_raw, want) else { return };
        if now == want {
            self.drift = 0;
            return;
        }
        self.drift += 1;
        // the second reading in a row, not a switch still under way; then every 5 seconds
        if self.drift == 2 || self.drift % 5 == 0 {
            let ok = self.atk.as_ref().is_some_and(|a| a.set(atk::DEV_MODE, want));
            // not forever, the log is a plain file
            if self.drift <= 60 {
                trace(&format!("fan mode: {now} instead of {want}, set back: {ok}"));
            }
        }
    }

    /// Running game as a key of `game_fps`.
    fn limited_game(&self) -> Option<String> {
        self.games.limited.lock().ok()?.as_deref().map(game_key)
    }

    fn fps_level(&self, key: &str) -> i32 {
        self.cfg.game_fps.get(key).copied().unwrap_or(0)
    }

    /// Give the driver the limit of the running game, 60 frames without one.
    fn hold_games(&mut self) {
        if !self.cfg.battery_games || self.shot.is_some() {
            return;
        }
        let game = self.limited_game();
        let want = arc::on_battery(game.as_deref().map_or(0, |g| self.fps_level(g)));
        if self.fps_set != Some(want) {
            self.fps_set = Some(want);
            let ok = arc::set_endurance(want);
            trace(&format!("games on battery: {want:?} for {game:?}, set: {ok}"));
        }
    }

    /// The running game, the last one and those with their own limit: 60, 40 or 30 on battery.
    fn draw_game_fps(&mut self, ui: &mut egui::Ui) {
        let mut names: Vec<String> = self.limited_game().into_iter().collect();
        names.extend(self.cfg.last_game.as_ref().map(|g| game_key(&g.name)));
        names.extend(self.cfg.game_fps.keys().cloned());
        let mut seen = std::collections::HashSet::new();
        names.retain(|n| seen.insert(n.clone()));
        let mut pick = None;
        for n in names.iter().take(6) {
            let now = self.fps_level(n);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(22.0);
                ui.label(if n == "robloxplayerbeta" { "roblox" } else { n.as_str() });
                for (level, text) in [(0, "60"), (1, "40"), (2, "30")] {
                    if ui.selectable_label(now == level, text).clicked() && now != level {
                        pick = Some((n.clone(), level));
                    }
                }
            });
        }
        if let Some((n, level)) = pick {
            if level == 0 {
                self.cfg.game_fps.remove(&n);
            } else {
                self.cfg.game_fps.insert(n, level);
            }
            config::save(&self.cfg);
            self.hold_games();
            let ac = power_status().0;
            self.status = format!("Збережено: до {} кадрів від батареї.{}", [60, 40, 30][level as usize], if ac { " Зараз зарядка, тож без обмеження." } else { "" });
        }
    }

    /// The checkbox about games changed.
    fn set_battery_games(&mut self) {
        let want = if self.cfg.battery_games { arc::on_battery(self.limited_game().map_or(0, |g| self.fps_level(&g))) } else { arc::OFF };
        self.fps_set = Some(want);
        let done = arc::set_endurance(want);
        self.status = match (done, self.cfg.battery_games) {
            (false, _) => "Не вдалося змінити кадри в іграх: драйвер Intel цього не підтримує.".into(),
            (true, true) => "Ігри: до 60 кадрів від батареї, без обмеження від зарядки.".into(),
            (true, false) => "Ігри більше не обмежуються.".into(),
        };
        trace(&format!("games on battery: {:?}", arc::endurance()));
        config::save(&self.cfg);
    }

    /// Without the charger: the energy-saving mode. With it again: the mode from before.
    /// A mode picked by hand stays until the charger changes. True if the mode was switched.
    fn follow_charger(&mut self) -> bool {
        let ac = power_status().0;
        if self.cfg.last_ac.replace(ac) == Some(ac) {
            return false;
        }
        // back to the old mode even if the checkbox was cleared meanwhile
        let switched = (self.cfg.auto_saver || ac) && self.charger_changed(ac);
        config::save(&self.cfg);
        switched
    }

    fn charger_changed(&mut self, ac: bool) -> bool {
        let Some(s) = self.saver_mode() else { return false };
        let to = if ac {
            // turned on by hand: it stays
            if !std::mem::take(&mut self.cfg.saver_auto) {
                return false;
            }
            let back = self.saver_back();
            if self.before_game == Some(s) {
                // a game is running: change only the mode that comes back after it
                self.before_game = Some(back);
                return false;
            }
            if self.cfg.active != s {
                return false;
            }
            back
        } else {
            if self.game.is_some() {
                // do not slow a running game down: save energy after it
                if let Some(b) = self.before_game.filter(|b| *b != s) {
                    self.cfg.saver_return = b;
                    self.cfg.saver_auto = true;
                    self.before_game = Some(s);
                }
                return false;
            }
            if self.cfg.active == s {
                return false;
            }
            self.cfg.saver_return = self.cfg.active;
            self.cfg.saver_auto = true;
            s
        };
        self.apply(to);
        if !is_problem(&self.status) {
            let what = if ac { "Зарядку під'єднано: повернуто" } else { "Зарядку від'єднано: увімкнено" };
            self.status = format!("{what} «{}».", self.cfg.profiles[to].name);
        }
        trace(if ac { "power: charger on, mode put back" } else { "power: charger off, saver on" });
        true
    }

    /// Answers of the screen thread.
    fn check_screen(&mut self) {
        for d in self.screen.poll() {
            let on = self.saver_on();
            let ok = match d {
                saver::Done::Was(Some(v)) if on => {
                    // on disk before the screen is dimmed
                    if let Some(b) = self.cfg.saver.as_mut() {
                        b.brightness.get_or_insert(v);
                    }
                    config::save(&self.cfg);
                    self.screen.send(saver::Job::Dim);
                    true
                }
                // not known what to put back later, so the screen is left alone
                saver::Done::Was(v) => v.is_some() || !on,
                saver::Done::Dimmed(ok) => ok || !on,
                saver::Done::Restored(true) if !on => {
                    if let Some(mut b) = self.cfg.saver.take() {
                        b.brightness = None;
                        self.cfg.saver = (b != Default::default()).then_some(b);
                        config::save(&self.cfg);
                    }
                    true
                }
                saver::Done::Restored(ok) => ok || on,
                // woken before the answer came: the screen is left alone
                saver::Done::BlackWas(_) if !self.blackout.dark() => true,
                saver::Done::BlackWas(Some(v)) => {
                    // on disk before the screen goes dark; 0 does not replace a value not yet put back
                    if v > 0 || self.cfg.dim_saved.is_none() {
                        self.cfg.dim_saved = Some(v);
                        config::save(&self.cfg);
                    }
                    self.screen.send(saver::Job::Black);
                    true
                }
                saver::Done::BlackWas(None) => false,
                saver::Done::Blacked(ok) => ok,
                saver::Done::Unblacked(ok) => {
                    if ok && !self.blackout.dark() {
                        self.cfg.dim_saved = None;
                        config::save(&self.cfg);
                    }
                    ok
                }
            };
            if !ok {
                self.status = "Не вдалося змінити яскравість.".into();
            }
        }
    }

    fn check_blackout(&mut self) {
        match self.blackout.tick(self.cfg.screen_off && Instant::now() >= self.blackout_after) {
            Some(blackout::Change::Dark) => {
                trace("blackout: on");
                self.screen.send(saver::Job::BlackRead);
            }
            Some(blackout::Change::Woke) => self.unblack(),
            None => {}
        }
    }

    /// Close the black window, if shown, and put the brightness back.
    fn unblack(&mut self) {
        trace("blackout: off");
        self.blackout.close();
        if let Some(v) = self.cfg.dim_saved {
            self.screen.send(saver::Job::Unblack(v));
        }
    }

    /// The energy-saving mode is on (its snapshot may outlive it when something was not put back).
    fn saver_on(&self) -> bool {
        self.cfg.saver.is_some() && self.saver_mode() == Some(self.cfg.active)
    }

    /// Index of the energy-saving mode.
    fn saver_mode(&self) -> Option<usize> {
        self.cfg.profiles.iter().position(|p| p.name == config::SAVER)
    }

    /// Mode that comes back when the energy-saving mode is turned off.
    fn saver_back(&self) -> usize {
        let i = self.cfg.saver_return;
        if i < self.cfg.profiles.len() && self.saver_mode() != Some(i) { i } else { 0 }
    }

    /// A mode picked by hand. Picking the energy-saving mode again turns it off.
    fn pick(&mut self, i: usize) {
        // a mode picked by hand stays, even after the game closes
        let before = self.before_game.take().unwrap_or(self.cfg.active);
        self.cfg.saver_auto = false;
        if self.saver_mode() != Some(i) {
            self.apply(i);
        } else if self.cfg.active == i {
            self.apply(self.saver_back());
        } else {
            if before != i {
                self.cfg.saver_return = before;
            }
            self.apply(i);
        }
    }

    /// Index of the game mode: the one named "Гра", else the third.
    fn game_mode(&self) -> usize {
        self.cfg.profiles.iter().position(|p| p.name == "Гра").unwrap_or(2.min(self.cfg.profiles.len() - 1))
    }

    /// Switch to the game mode while a game runs and back 10 s after it closes.
    fn check_game(&mut self) {
        if !self.cfg.auto_game || self.measure.is_some() {
            return;
        }
        let found = self.games.found.lock().ok().and_then(|g| g.clone());
        let gm = self.game_mode();
        match found {
            Some(name) => {
                self.game_gone = None;
                if self.game.as_deref() != Some(name.as_str()) {
                    let first = self.game.is_none();
                    self.game = Some(name.clone());
                    if first && self.cfg.active != gm {
                        self.before_game = Some(self.cfg.active);
                        self.apply(gm);
                        self.status = format!("Запущено гру {name}: увімкнено «{}».", self.cfg.profiles[gm].name);
                    }
                }
            }
            None if self.game.is_some() => {
                let since = *self.game_gone.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_secs(10) {
                    let name = self.game.take().unwrap_or_default();
                    self.game_gone = None;
                    if let Some(b) = self.before_game.take() {
                        if self.cfg.active == gm {
                            self.apply(b);
                            self.status = format!("Гру {name} закрито: повернуто «{}».", self.cfg.profiles[b].name);
                        }
                    }
                }
            }
            None => {}
        }
    }

    fn apply_battery(&mut self) {
        if let Some(a) = &self.atk {
            a.set(atk::DEV_BATTERY_LIMIT, self.cfg.battery_limit.clamp(40, 100));
        }
    }

    /// Full CPU load for MEASURE_SECS to see how much power the current mode allows.
    #[allow(dead_code)]
    fn start_measure(&mut self) {
        let stop = Arc::new(AtomicBool::new(false));
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8);
        for _ in 0..n {
            let s = stop.clone();
            std::thread::spawn(move || {
                let mut x: u64 = 1;
                while !s.load(Ordering::Relaxed) {
                    for _ in 0..100_000 {
                        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    }
                    std::hint::black_box(x);
                }
            });
        }
        self.measure = Some(Measure { start: Instant::now(), profile: self.cfg.active, stop, samples: Vec::new() });
        self.status = "Тест іде: ядра навантажено повністю, вентилятор загуде. Це займе хвилину.".into();
    }

    fn stop_measure(&mut self, finished: bool) {
        let Some(m) = self.measure.take() else { return };
        m.stop.store(true, Ordering::Relaxed);
        if !finished || m.samples.len() < 30 {
            self.status = "Тест зупинено.".into();
            return;
        }
        let peak = m.samples.iter().cloned().fold(0.0, f64::max);
        let tail = &m.samples[m.samples.len() - 15..];
        let long = tail.iter().sum::<f64>() / tail.len() as f64;
        if let Some(p) = self.cfg.profiles.get_mut(m.profile) {
            p.limit_peak = Some(peak);
            p.limit_long = Some(long);
            self.status = format!("Тест «{}»: ядра брали до {:.0} Вт на початку і {:.0} Вт після хвилини.", p.name, peak, long);
        }
        config::save(&self.cfg);
    }

    /// Top of the power bars: the most the chip has taken in any mode, at least 30 W.
    fn scale(&self) -> f64 {
        let r = self.last.pkg_w;
        self.cfg.profiles.iter().fold(r.max(30.0), |m, p| m.max(p.peak_seen).max(p.limit_peak.unwrap_or(0.0)))
    }
}

const MEASURE_SECS: u64 = 60;

/// One line about a mode; the full text opens on «Детальніше».
fn short_about(name: &str, about: &str) -> String {
    match name {
        "Тихий" => "Найтихіше й найхолодніше: навчання, фільми, батарея.".into(),
        "Звичайний" => "Для щоденної роботи, як було з коробки.".into(),
        "Гра" => "Для ігор: ядра стримані, більше ват відеоядру.".into(),
        "Максимум" => "Важка робота процесора на зарядці. Найгучніше.".into(),
        config::SAVER => "Найдовше від батареї: тьмяніший екран, стримані ядра, тихо.".into(),
        _ => about.split_inclusive(". ").next().unwrap_or(about).trim().to_string(),
    }
}

/// The ASUS limit of the whole chip that holds for long (measured 18 Dec: 28 W, 42 W for a short while).
const CHIP_LIMIT_W: f64 = 28.0;

/// A reading like Path of Exile 2 in «Гра» on 19 Dec, only for pictures of the window.
fn demo_reading(i: usize) -> sensors::Reading {
    let t = i as f64;
    let wob = (t * 0.37).sin() * 0.8 + (t * 0.11).cos() * 0.6;
    sensors::Reading {
        pkg_w: 27.4 + wob * 0.5,
        cpu_w: 8.6 + wob * 0.4,
        gpu_w: 15.2 - wob * 0.3,
        temp_c: 70.0 + (t / 30.0).min(3.0) + wob,
        gpu_util: 97.0,
        cpu_util: 34.0,
        core_max: 71.0,
        passive: 100.0,
        ram_used: 14.2,
        ram_total: 31.5,
        gpu_mem: 3.9,
    }
}

const ASUS_FAN: [&str; 4] = ["звичайний", "тихий", "продуктивний", "повна швидкість"];
const TURBO: [&str; 3] = ["вимкнено", "увімкнено", "агресивне"];

/// Highest core limit that can be picked for a mode, percent.
fn cpu_top(name: &str) -> u32 {
    if name == config::SAVER { saver::CPU_TOP } else { 100 }
}

fn fan_name(v: u32) -> String {
    ASUS_FAN.get(v as usize).map(|s| s.to_string()).unwrap_or(format!("код {v}"))
}
fn turbo_name(v: u32) -> &'static str {
    TURBO[v.min(2) as usize]
}

const GOOD: egui::Color32 = theme::OK;
const WARN: egui::Color32 = theme::WARN;
const HOT: egui::Color32 = theme::HOT;

#[allow(dead_code)]
fn turbo_phrase(v: u32) -> &'static str {
    match v {
        0 => "без розгону",
        1 => "з розгоном",
        _ => "з агресивним розгоном",
    }
}

fn fan_word(rpm: u32) -> &'static str {
    match rpm {
        0..=2500 => "ледь чутно",
        2501..=4500 => "чутно",
        _ => "гучно",
    }
}

fn temp_word(t: f64, accent: egui::Color32) -> (&'static str, egui::Color32) {
    if t < 70.0 {
        ("прохолодно", GOOD)
    } else if t < 86.0 {
        ("тепло, це нормально", accent)
    } else if t < 96.0 {
        ("гаряче", WARN)
    } else {
        ("дуже гаряче", HOT)
    }
}

impl App {
    fn tick_sensors(&mut self) {
    if self.tick.elapsed() >= Duration::from_secs(1) {
        self.tick = Instant::now();
        self.last = self.sens.read();
        self.hist.push_back(self.last);
        if self.hist.len() > 120 {
            self.hist.pop_front();
        }
        self.fan = self.atk.as_ref().and_then(|a| a.fan_rpm());
        self.mode_raw = self.atk.as_ref().and_then(|a| a.get(atk::DEV_MODE));
        let st = self.batt.as_ref().and_then(|b| b.status());
        self.batt_state = st.map(|s| s.0).unwrap_or(0);
        self.batt_w = st.and_then(|s| s.1);
        let pkg = self.last.pkg_w;
        let act = self.cfg.active;
        if let Some(p) = self.cfg.profiles.get_mut(act) {
            // the mode really set in the laptop must match, otherwise the peak belongs to another mode
            if self.mode_raw.is_none_or(|m| m == p.asus_mode) && pkg > p.peak_seen && pkg < 120.0 {
                p.peak_seen = pkg;
            }
        }
        if let Some(m) = self.measure.as_mut() {
            m.samples.push(pkg);
        }
        if self.measure.as_ref().is_some_and(|m| m.start.elapsed() >= Duration::from_secs(MEASURE_SECS)) {
            self.stop_measure(true);
        }
        let now = lid::now();
        if now != self.lid_now {
            self.lid_follow();
        }
        // a long gap between ticks means the laptop slept; wait a little for the drivers
        let (ac, ms) = (power_status().0, uptime_ms());
        if ac != self.ac_was || ms.saturating_sub(self.tick_ms) > 15_000 {
            self.reapply_at = Some(Instant::now() + Duration::from_secs(3));
        }
        (self.ac_was, self.tick_ms) = (ac, ms);
        if self.measure.is_none() && self.reapply_at.is_some_and(|t| Instant::now() >= t) {
            self.reapply_at = None;
            if self.follow_charger() {
                self.apply_battery();
            } else {
                self.reapply();
            }
        }
        self.hold_fan_mode();
        self.hold_games();
        self.check_game();
        self.track_game();
        let found = self.games.found.lock().ok().and_then(|g| g.clone());
        self.frames.follow(found.as_deref());
        if let (Some(f), Some(g)) = (self.frames.read(), self.run.as_mut()) {
            g.fps += f.fps;
            g.fps_n += 1;
        }
        if let Some(on) = self.cfg.psr_at_boot {
            let st = &mut self.cfg.psr_stats[on as usize];
            st.pkg_sum += pkg;
            st.pkg_n += 1;
            if let Some(w) = self.batt_w.filter(|w| *w > 0.2) {
                st.batt_sum += w;
                st.batt_n += 1;
            }
        }
        if self.last_save.elapsed() >= Duration::from_secs(60) {
            self.last_save = Instant::now();
            config::save(&self.cfg);
        }
    }
    }
}

impl App {
    /// Collect what a running game uses, and keep a short report when it closes.
    fn track_game(&mut self) {
        let found = self.games.found.lock().ok().and_then(|g| g.clone());
        let (ac, _) = power_status();
        let draining = self.batt_w.is_some_and(|w| w > 0.3);
        let r = self.last;
        let active = self.cfg.active;
        match (found, self.run.as_mut()) {
            (Some(name), None) => {
                self.run = Some(GameRun::new(name, self.cfg.profiles.len()));
            }
            (Some(_), Some(g)) => {
                g.gone = None;
                g.add(&r, ac, draining, active);
            }
            (None, Some(g)) => {
                let since = *g.gone.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_secs(10) {
                    if let Some(g) = self.run.take() {
                        if g.n >= 60 {
                            self.cfg.last_game = Some(g.report(&self.cfg.profiles));
                            config::save(&self.cfg);
                            trace(&format!("game report: {} {} s", g.name, g.n));
                        }
                    }
                }
            }
            (None, None) => {}
        }
    }
}

/// Readable secondary text colour (the stock "weak" grey is too faint on the dark theme).
fn hint_color(ui: &egui::Ui) -> egui::Color32 {
    theme::pal(ui).ink2
}

/// A titled block with a frame around it.
fn section(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    theme::card(ui, title, body);
}

/// A label that wraps to the available width.
fn wrap(ui: &mut egui::Ui, text: egui::RichText) {
    ui.add(egui::Label::new(text).wrap());
}

/// Secondary text that is still easy to read.
fn hint(ui: &mut egui::Ui, text: &str) {
    let c = hint_color(ui);
    ui.add(egui::Label::new(egui::RichText::new(text).size(13.0).color(c)).wrap());
}

/// Width of the name column for bar rows.
fn label_w(ui: &egui::Ui) -> f32 {
    if ui.available_width() < 470.0 { 134.0 } else { 150.0 }
}

/// One labelled row: name on the left (with an explanation on hover), a bar with text on the right.
fn row(ui: &mut egui::Ui, label: &str, tip: &str, frac: f64, text: String, fill: Option<egui::Color32>) {
    let lw = label_w(ui);
    ui.horizontal(|ui| {
        let r = ui
            .allocate_ui_with_layout(egui::vec2(lw, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(lw);
                ui.add(egui::Label::new(label).truncate())
            })
            .inner;
        if !tip.is_empty() {
            r.on_hover_text(tip);
        }
        let w = (ui.available_width() - 4.0).max(90.0);
        theme::bar(ui, w, frac, &text, fill);
    });
}

/// Secondary text lined up under the bars.
fn note(ui: &mut egui::Ui, text: &str) {
    beside(ui, |ui| hint(ui, text));
}

/// Content lined up with the bars, kept inside the card's width (text wraps there).
fn beside(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    let lw = label_w(ui) + ui.spacing().item_spacing.x;
    let w = (ui.available_width() - lw).max(80.0);
    ui.horizontal_top(|ui| {
        ui.add_space(lw);
        ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_max_width(w);
            body(ui);
        });
    });
}

/// Draw `body` centred in a column of at most `max_w`.
fn centered(ui: &mut egui::Ui, max_w: f32, body: impl FnOnce(&mut egui::Ui)) {
    let full = ui.available_width();
    let w = full.min(max_w);
    let pad = ((full - w) / 2.0).floor();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(w);
            body(ui);
        });
    });
}

fn is_problem(s: &str) -> bool {
    let l = s.to_lowercase();
    l.contains("не вдалося") || l.contains("не перемкнувся") || l.contains("не змінився") || l.contains("потрібен дозвіл")
}

impl App {
    fn mode_line(&self) -> String {
        self.cfg.profiles.get(self.cfg.active).map(|p| format!("Режим «{}»", p.name)).unwrap_or_default()
    }

    /// Handle clicks on the icon next to the clock and keep it showing the current mode.
    fn hide(&mut self, ctx: &egui::Context) {
        self.hidden = true;
        trace("window: hide");
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        trace("window: show");
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// ZC_TEST_HIDE=1: hide and show the window a few times on a timer, to check
    /// that hiding next to the clock is stable on this graphics driver.
    fn run_test_hide(&mut self, ctx: &egui::Context) {
        let Some(t0) = self.test_hide else { return };
        let secs = t0.elapsed().as_secs();
        let due = [5u64, 10, 15, 20, 25, 30];
        if (self.test_step as usize) < due.len() && secs >= due[self.test_step as usize] {
            if self.test_step % 2 == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.show_window(ctx);
            }
            self.test_step += 1;
            trace(&format!("test-hide: step {}", self.test_step));
        }
    }

    /// A new version is in place: start it at once while the window is hidden and no game runs,
    /// otherwise wait for that or for the button in the settings.
    fn check_update(&mut self, ctx: &egui::Context) {
        if self.quitting || self.updater.state() != update::State::Ready {
            return;
        }
        if !self.update_told {
            self.update_told = true;
            self.status = "Нову версію встановлено. Запуститься, коли згорнеш програму в трей.".into();
        }
        let playing = self.game.is_some() || self.run.is_some();
        if self.hidden && !playing && self.measure.is_none() && !self.blackout.dark() {
            self.restart(ctx);
        }
    }

    fn restart(&mut self, ctx: &egui::Context) {
        config::save(&self.cfg);
        // either way not again: the new version also starts with the next launch
        self.quitting = update::start_new(self.hidden);
        if self.quitting {
            trace("update: restart");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn run_tray(&mut self, ctx: &egui::Context) {
        let msgs = self.tray.as_ref().map(|t| t.poll()).unwrap_or_default();
        for m in msgs {
            match m {
                tray::Msg::Mode(i) => self.pick(i),
                tray::Msg::Open => self.show_window(ctx),
                tray::Msg::Quit => {
                    self.quitting = true;
                    trace("tray: quit");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        let active = self.cfg.active;
        let name = self.cfg.profiles.get(active).map(|p| p.name.clone()).unwrap_or_default();
        let tip = format!("Zenbook Control: «{name}»\n{:.0} Вт · {:.0} °C", self.last.pkg_w, self.last.temp_c);
        if let Some(t) = self.tray.as_mut() {
            t.show(active, tip);
        }
    }

    fn draw_header(&mut self, ui: &mut egui::Ui, ac: bool, batt: u8) {
        let power = if ac {
            "від зарядки".to_string()
        } else {
            match self.batt_w {
                Some(w) if w > 0.0 => format!("від батареї, {w:.1} Вт"),
                _ => "від батареї".to_string(),
            }
        };
        let fan = match self.fan {
            Some(0) => "вентилятор стоїть".to_string(),
            Some(r) => format!("вентилятор {r} об/хв, {}", fan_word(r)),
            None => "вентилятор —".to_string(),
        };
        let line = format!("{}  ·  {power}  ·  батарея {batt}%  ·  {fan}", self.mode_line());
        let tabs = |ui: &mut egui::Ui, tab: &mut u8, rev: bool| {
            let order: [usize; 2] = if rev { [1, 0] } else { [0, 1] };
            let names = ["Головне", "Налаштування"];
            for i in order {
                let t = &names[i];
                let b = egui::Button::selectable(*tab == i as u8, egui::RichText::new(*t).size(15.0)).min_size(egui::vec2(0.0, 30.0));
                if ui.add(b).clicked() {
                    *tab = i as u8;
                }
            }
        };
        let heading = |ui: &mut egui::Ui| {
            let p = theme::pal(ui);
            if p.engraved {
                ui.label(egui::RichText::new("ZENBOOK CONTROL").size(20.0).extra_letter_spacing(3.0).color(p.accent));
            } else {
                ui.label(egui::RichText::new("Zenbook Control").size(22.0).color(p.ink));
            }
        };
        if ui.available_width() >= 560.0 {
            ui.horizontal(|ui| {
                heading(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // right-to-left: add in reverse so the order reads left to right
                    let mut t = self.tab;
                    tabs(ui, &mut t, true);
                    self.tab = t;
                });
            });
        } else {
            heading(ui);
            let mut t = self.tab;
            ui.horizontal(|ui| tabs(ui, &mut t, false));
            self.tab = t;
        }
        hint(ui, &line);
        if self.atk.is_none() {
            wrap(ui, egui::RichText::new("Немає доступу до драйвера ASUS System Control Interface: режими вентилятора й ліміт батареї не працюють.").color(WARN));
        }
        // a message that matters stays for 20 seconds; the plain "mode on" message is not shown
        if self.status != self.status_seen {
            self.status_seen = self.status.clone();
            self.status_since = Instant::now();
        }
        let fresh = self.status_since.elapsed() < Duration::from_secs(20) || self.measure.is_some();
        if fresh && !self.status.is_empty() && !self.status.starts_with("Увімкнено режим") {
            let c = if is_problem(&self.status) { WARN } else { theme::pal(ui).accent };
            wrap(ui, egui::RichText::new(&self.status).color(c));
        }
    }

    fn draw_mode(&mut self, ui: &mut egui::Ui) {
        section(ui, "Режим", |ui| {
            let n = self.cfg.profiles.len().max(1);
            let sp = ui.spacing().item_spacing.x;
            let avail = ui.available_width();
            // the energy-saving mode has a long name: it takes a row of its own under the others
            let cols = n.min(4);
            let per_row = if (avail - sp * (cols as f32 - 1.0)) / cols as f32 >= 96.0 { cols } else { 2 };
            let mut clicked = None;
            for chunk in (0..n).collect::<Vec<_>>().chunks(per_row) {
                let k = (if chunk.len() == 1 { 1 } else { per_row }) as f32;
                let bw = ((avail - sp * (k - 1.0)) / k).floor();
                ui.horizontal(|ui| {
                    for &i in chunk {
                        let Some(p) = self.cfg.profiles.get(i) else { continue };
                        let b = egui::Button::selectable(self.cfg.active == i, egui::RichText::new(&p.name).size(16.0));
                        if ui.add_sized([bw, 36.0], b).on_hover_text(&p.about).clicked() {
                            clicked = Some(i);
                        }
                    }
                });
            }
            if let Some(i) = clicked {
                self.pick(i);
            }
            if let Some(p) = self.cfg.profiles.get(self.cfg.active).cloned() {
                ui.add_space(4.0);
                let short = short_about(&p.name, &p.about);
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(&short));
                    if short != p.about {
                        let t = if self.mode_more { "Сховати" } else { "Детальніше" };
                        if ui.link(t).clicked() {
                            self.mode_more = !self.mode_more;
                        }
                    }
                });
                if self.mode_more && short != p.about {
                    hint(ui, &p.about);
                }
                if self.saver_on() {
                    let back = self.cfg.profiles.get(self.saver_back()).map(|p| p.name.as_str()).unwrap_or("");
                    hint(ui, &format!("Щоб вимкнути, натисни «{}» ще раз: повернеться «{back}» і попередні налаштування.", p.name));
                }
                // normally put back within two seconds, see hold_fan_mode
                if self.drift > 15 {
                    wrap(ui, egui::RichText::new(format!(
                        "Ноутбук не приймає вентиляторний режим «{}» і лишається в «{}». Програма пробує далі.",
                        fan_name(p.asus_mode), fan_name(self.mode_raw.unwrap_or(0)))).color(WARN));
                }
            }

            ui.add_space(4.0);
            ui.separator();
            let gm_name = self.cfg.profiles.get(self.game_mode()).map(|p| p.name.clone()).unwrap_or_default();
            let cb = ui.checkbox(&mut self.cfg.auto_game, format!("Вмикати «{gm_name}», коли запущено гру")).on_hover_text(
                "Гру впізнаю за папкою Steam, Epic, GOG, Xbox чи Riot. Працює, поки програма відкрита, хоч і згорнута. Якщо під час гри обереш режим сам, після гри він лишиться."
            );
            if cb.changed() {
                if !self.cfg.auto_game {
                    self.game = None;
                    self.before_game = None;
                }
                config::save(&self.cfg);
            }
            if let Some(s) = self.saver_mode() {
                let name = self.cfg.profiles[s].name.clone();
                let cs = ui.checkbox(&mut self.cfg.auto_saver, format!("Вмикати «{name}» без зарядки")).on_hover_text(
                    "Від'єднаєш зарядку, і за кілька секунд увімкнеться цей режим; під'єднаєш, і повернеться попередній. Під час гри режим не змінюється, лише після неї. Якщо обереш режим сам, він лишиться до наступної зміни зарядки. Працює, поки програма відкрита, хоч і згорнута в трей."
                );
                if cs.changed() {
                    config::save(&self.cfg);
                }
            }
            let cg = ui.checkbox(&mut self.cfg.battery_games, "Від батареї до 60 кадрів в іграх").on_hover_text(
                "Екран показує 60 кадрів на секунду, тож зайві лише їдять батарею. Нижче для окремої гри можна вибрати 40 або 30. Діє в усіх режимах, а від зарядки обмеження знімається. Це Intel Endurance Gaming: працює драйвер, не в усіх іграх."
            );
            if cg.changed() {
                self.set_battery_games();
            }
            if self.cfg.battery_games {
                self.draw_game_fps(ui);
            }
            let ka = ui.checkbox(&mut self.cfg.keep_awake, "Не вимикати екран").on_hover_text(
                "Поки увімкнено, екран не гасне і ноутбук сам не засинає. Працює, поки програма відкрита, хоч і згорнута в трей."
            );
            if ka.changed() {
                self.cfg.screen_off &= !self.cfg.keep_awake;
                keep_awake(self.cfg.keep_awake || self.cfg.screen_off);
                config::save(&self.cfg);
            }
            let so = ui.checkbox(&mut self.cfg.screen_off, "Не засинати, а екран гасити через 15 хв").on_hover_text(
                "Після 15 хв без миші й клавіатури екран стане чорним з яскравістю 0, а ноутбук працюватиме далі. Миша чи клавіша повертають його. Працює, поки програма відкрита, хоч і згорнута в трей."
            );
            if so.changed() {
                self.cfg.keep_awake &= !self.cfg.screen_off;
                keep_awake(self.cfg.keep_awake || self.cfg.screen_off);
                config::save(&self.cfg);
            }
            let mut lid_on = self.cfg.lid_on;
            let lc = ui.checkbox(&mut lid_on, "Не засинати із закритою кришкою").on_hover_text(
                "Дія закриття кришки стає «нічого не робити», на зарядці й від батареї. Діє, навіть коли програму закрито; зніми галочку, щоб повернути як було. Засинання від простою це не вимикає: для того галочка «Не засинати» вище."
            );
            if lc.changed() {
                self.set_lid(lid_on);
            }
            if let Some(e) = self.lid_err {
                wrap(ui, egui::RichText::new(e).color(WARN));
            }
            if self.cfg.lid_on {
                if self.lid_now == Some(lid::OPEN) {
                    hint(ui, "Із закритою кришкою ноутбук гріється: не клади його увімкненим у сумку.");
                } else {
                    wrap(ui, egui::RichText::new("Зараз Windows не тримає це налаштування: із закритою кришкою ноутбук може заснути.").color(WARN));
                }
            } else if self.lid_now == Some(lid::OPEN) {
                hint(ui, "Windows уже налаштована не засинати із закритою кришкою (так було й без цієї галочки).");
            } else if self.cfg.screen_off {
                hint(ui, "Кришку не закривай: із закритою кришкою ноутбук засне.");
            }
            if self.cfg.auto_game {
                match (&self.game, self.before_game) {
                    (Some(g), Some(b)) => wrap(ui, egui::RichText::new(format!(
                        "Зараз запущено {g}. Після гри повернеться «{}».",
                        self.cfg.profiles.get(b).map(|p| p.name.as_str()).unwrap_or("")
                    )).color(GOOD)),
                    (Some(g), None) => wrap(ui, egui::RichText::new(format!("Зараз запущено {g}. Після гри режим лишиться цей.")).color(GOOD)),
                    (None, _) => hint(ui, "Зараз ігор не запущено. Не впізнає гру? Додай її у вкладці «Налаштування»."),
                }
            }
        });
    }

    /// What the window shows: the live reading, or a sample from a game while taking pictures.
    fn shown(&self) -> sensors::Reading {
        if self.shot.is_some() {
            return demo_reading(0);
        }
        self.last
    }

    /// Frames of the running game (a sample while taking pictures).
    fn frames_shown(&self) -> Option<fps::Frames> {
        if self.shot.is_some() {
            return Some(fps::Frames { fps: 42.0, frame_ms: 23.8, cpu_ms: 9.6, gpu_ms: 22.7 });
        }
        self.frames.read()
    }

    /// Average of the last few seconds, so the verdict does not jump every second.
    fn recent(&self, secs: usize) -> sensors::Reading {
        if self.shot.is_some() {
            return demo_reading(0);
        }
        let n = self.hist.len().min(secs);
        if n == 0 {
            return self.last;
        }
        let mut r = sensors::Reading::default();
        for x in self.hist.iter().rev().take(n) {
            r.pkg_w += x.pkg_w / n as f64;
            r.cpu_w += x.cpu_w / n as f64;
            r.gpu_w += x.gpu_w / n as f64;
            r.gpu_util += x.gpu_util / n as f64;
            r.cpu_util += x.cpu_util / n as f64;
            r.core_max += x.core_max / n as f64;
        }
        r
    }

    fn draw_live(&mut self, ui: &mut egui::Ui) {
        section(ui, "Що відбувається зараз", |ui| {
            let r = self.shown();
            let scale = self.scale().max(r.pkg_w);
            let p = self.cfg.profiles.get(self.cfg.active).cloned();
            let seen = p.as_ref().map(|p| p.peak_seen).unwrap_or(0.0);
            let mname = p.as_ref().map(|p| p.name.clone()).unwrap_or_default();
            let pal = theme::pal(ui);

            // one bar for the whole chip: who took the watts
            let lw = label_w(ui);
            ui.horizontal(|ui| {
                let resp = ui
                    .allocate_ui_with_layout(egui::vec2(lw, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(lw);
                        ui.add(egui::Label::new("Вати чипа").truncate())
                    })
                    .inner;
                resp.on_hover_text("Ядра процесора й відеоядро Arc ділять одну межу чипа. Що взяли ядра, того не дістане відеоядро.");
                let w = (ui.available_width() - 4.0).max(90.0);
                theme::budget(ui, w, scale, r.cpu_w, r.gpu_w, r.pkg_w, CHIP_LIMIT_W);
            });
            let other = (r.pkg_w - r.cpu_w - r.gpu_w).max(0.0);
            beside(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    theme::key(ui, pal.c_cpu, &format!("Ядра {:.1} Вт", r.cpu_w));
                    theme::key(ui, pal.c_gpu, &format!("Відеоядро {:.1} Вт", r.gpu_w));
                    theme::key(ui, egui::Color32::from_gray(150), &format!("Решта чипа {other:.1} Вт"));
                });
            });
            note(ui, &format!("Разом {:.1} Вт. Межа {CHIP_LIMIT_W:.0} Вт тримається довго, до 42 Вт лише коротко.", r.pkg_w));
            if seen >= 1.0 {
                note(ui, &format!("Найбільше в режимі «{mname}»: {:.0} Вт.", seen.max(r.pkg_w)));
            }
            ui.add_space(6.0);
            self.draw_bottleneck(ui);
            if let Some(f) = self.frames_shown() {
                row(ui, "Кадри у грі", "Справжні кадри гри, з PresentMon від Intel. Смужка повна на 60 кадрах, частоті твого екрана.",
                    f.fps / 60.0, format!("{:.0} кадрів/с  ·  кадр {:.1} мс", f.fps, f.frame_ms), None);
            }
            ui.add_space(6.0);
            let busy = "Наскільки зайняте зараз. Якщо в грі відеоядро близько 100%, гра впирається у відеоядро, а не в процесор.";
            row(ui, "Робота процесора", busy, r.cpu_util / 100.0, format!("{:.0} %  ·  найзайнятіше ядро {:.0} %", r.cpu_util, r.core_max), None);
            row(ui, "Робота відеоядра", busy, r.gpu_util / 100.0, format!("{:.0} %", r.gpu_util), None);
            ui.add_space(4.0);
            let (word, col) = temp_word(r.temp_c, pal.accent);
            row(ui, "Температура", "До 85 °C під навантаженням це нормально. Біля 100 °C чип сам скидає частоти.", r.temp_c / 105.0, format!("{:.0} °C  ·  {word}", r.temp_c), Some(col));
            if r.passive < 99.5 {
                ui.horizontal(|ui| {
                    ui.add_space(lw + ui.spacing().item_spacing.x);
                    wrap(ui, egui::RichText::new(format!("Чип гальмує від нагріву: працює на {:.0}% швидкості.", r.passive)).color(WARN));
                });
            }
            if r.ram_total > 0.5 {
                ui.add_space(4.0);
                row(ui, "Пам'ять", "Скільки оперативної пам'яті зайнято зараз.", r.ram_used / r.ram_total,
                    format!("{:.1} з {:.0} ГБ", r.ram_used, r.ram_total.round()), None);
                let cap = r.ram_total / 2.0;
                row(ui, "Відеопам'ять",
                    "У відеоядра Arc немає своєї пам'яті: воно бере її з оперативної. Windows дає йому до половини.",
                    r.gpu_mem / cap, format!("{:.1} ГБ з {:.0} можливих", r.gpu_mem, cap.round()), None);
            }
            ui.add_space(10.0);
            self.draw_charts(ui);
        });
    }

    /// What holds the frames back during a game: the graphics, the processor, or nothing.
    fn draw_bottleneck(&self, ui: &mut egui::Ui) {
        let p = theme::pal(ui);
        let playing = self.shot.is_some() || self.run.is_some() || self.game.is_some();
        let (head, why, col) = if !playing {
            ("Покажу під час гри".to_string(), "Відеоядро, процесор чи межа ват.".to_string(), p.ink2)
        } else {
            let r = self.recent(5);
            let at_limit = r.pkg_w >= CHIP_LIMIT_W * 0.93;
            if let Some(f) = self.frames_shown() {
                let more = if at_limit { format!(" Чип на межі {CHIP_LIMIT_W:.0} Вт, тож більше ват теж додали б кадрів.") } else { String::new() };
                if f.gpu_ms >= f.frame_ms * 0.85 {
                    ("Відеоядро".to_string(), format!(
                        "Відеоядро малює кадр {:.0} мс із {:.0} мс, процесор готовий за {:.0} мс. Кадрів додадуть нижчі налаштування графіки.{more}",
                        f.gpu_ms, f.frame_ms, f.cpu_ms), p.c_gpu)
                } else if f.cpu_ms >= f.frame_ms * 0.85 {
                    ("Процесор".to_string(), format!(
                        "Процесор готує кадр {:.0} мс із {:.0} мс, а відеоядру вистачає {:.0} мс. Допоможе режим із вищою частотою ядер.",
                        f.cpu_ms, f.frame_ms, f.gpu_ms), p.c_cpu)
                } else {
                    ("Ніщо не впирається".to_string(), format!(
                        "Кадр готовий за {:.0} мс, а показується раз на {:.0} мс: гра чекає на VSync чи межу FPS.",
                        f.cpu_ms.max(f.gpu_ms), f.frame_ms), p.ink)
                }
            } else if r.gpu_util >= 90.0 {
                let why = if at_limit {
                    format!("Відеоядро зайняте на {:.0}%, а чип на межі {CHIP_LIMIT_W:.0} Вт. Кадрів додадуть нижчі налаштування графіки або більше ват.", r.gpu_util)
                } else {
                    format!("Відеоядро зайняте на {:.0}%. Кадрів додадуть нижчі налаштування графіки.", r.gpu_util)
                };
                ("Відеоядро".to_string(), why, p.c_gpu)
            } else if r.core_max >= 85.0 {
                ("Процесор".to_string(), format!(
                    "Одне з ядер зайняте на {:.0}%, а відеоядро лише на {:.0}% і чекає на нього. Допоможе режим із вищою частотою ядер.",
                    r.core_max, r.gpu_util), p.c_cpu)
            } else {
                ("Ніщо не впирається".to_string(), format!(
                    "Відеоядро зайняте на {:.0}%, ядра до {:.0}%. Найімовірніше, гра сама обмежує кадри: VSync чи межа FPS.",
                    r.gpu_util, r.core_max), p.ink)
            }
        };
        let lw = label_w(ui);
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(lw, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(lw);
                ui.add(egui::Label::new("Що гальмує гру").truncate())
            })
            .inner
            .on_hover_text("Рахую з часу на кадр у процесора й відеоядра (PresentMon), а якщо кадрів не видно, з того, наскільки вони зайняті за останні 5 секунд.");
            ui.label(egui::RichText::new(&head).size(15.5).color(col));
        });
        note(ui, &why);
    }

    fn draw_charts(&self, ui: &mut egui::Ui) {
        let demo: Vec<sensors::Reading>;
        let hist: Vec<sensors::Reading> = if self.shot.is_some() {
            demo = (0..120).map(demo_reading).collect();
            demo
        } else {
            self.hist.iter().cloned().collect()
        };
        let n = hist.len();
        if n < 2 {
            return;
        }
        let p = theme::pal(ui);
        let pkg: Vec<f64> = hist.iter().map(|r| r.pkg_w).collect();
        let cpu: Vec<f64> = hist.iter().map(|r| r.cpu_w).collect();
        let gpu: Vec<f64> = hist.iter().map(|r| r.gpu_w).collect();
        let temp: Vec<f64> = hist.iter().map(|r| r.temp_c).collect();
        let avg = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let span = 120;
        ui.label(egui::RichText::new("Вати").size(14.5).color(p.ink));
        ui.horizontal_wrapped(|ui| {
            theme::key(ui, p.ink, &format!("Увесь чип, середнє {:.1} Вт", avg(&pkg)));
            theme::key(ui, p.c_cpu, &format!("Ядра {:.1}", avg(&cpu)));
            theme::key(ui, p.c_gpu, &format!("Відеоядро {:.1}", avg(&gpu)));
        });
        let top = pkg.iter().cloned().fold(CHIP_LIMIT_W + 2.0, f64::max);
        let hi = (top / 10.0).ceil() * 10.0;
        let ticks = [0.0, hi / 2.0, hi];
        theme::chart(ui, 90.0, 0.0, hi, span, &[
            theme::Series { values: &pkg, color: p.ink, area: true },
            theme::Series { values: &cpu, color: p.c_cpu, area: false },
            theme::Series { values: &gpu, color: p.c_gpu, area: false },
        ], Some((CHIP_LIMIT_W, "межа чипа")), &ticks, "Вт");
        ui.add_space(8.0);
        let tmax = temp.iter().cloned().fold(0.0, f64::max);
        ui.label(egui::RichText::new("Температура").size(14.5).color(p.ink));
        theme::key(ui, p.accent, &format!("Чип, найбільше {tmax:.0} °C"));
        theme::chart(ui, 70.0, 30.0, 105.0, span, &[theme::Series { values: &temp, color: p.accent, area: true }],
            Some((95.0, "95 °C")), &[40.0, 70.0, 100.0], "°C");
        hint(ui, "Пунктир на 95 °C: біля цієї межі чип починає скидати частоти.");
    }

    fn draw_report(&self, ui: &mut egui::Ui) {
        section(ui, "Остання гра", |ui| {
            let p = theme::pal(ui);
            if let Some(g) = &self.run {
                hint(ui, &format!("Зараз іде {}, {}. Звіт з'явиться, коли закриєш гру.", g.name, dur(g.n)));
                ui.add_space(4.0);
            }
            let Some(g) = self.cfg.last_game.as_ref().or(self.demo.as_ref()) else {
                if self.run.is_none() {
                    hint(ui, "Після гри тут з'явиться короткий звіт: скільки ват мало відеоядро, як грівся чип і чи гальмував він.");
                }
                return;
            };
            wrap(ui, egui::RichText::new(format!("{}  ·  {}  ·  закінчилась {}", g.name, dur(g.secs), g.ended)).color(p.ink));
            ui.add_space(2.0);
            let share = if g.pkg > 0.5 { g.gpu / g.pkg * 100.0 } else { 0.0 };
            let thr = g.throttle_secs as f64 / g.secs.max(1) as f64;
            egui::Grid::new("report").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                let k = |ui: &mut egui::Ui, t: &str| {
                    ui.label(egui::RichText::new(t).color(p.ink2));
                };
                k(ui, "Режим");
                ui.label(format!("«{}»", g.mode));
                ui.end_row();
                k(ui, "Відеоядро");
                ui.label(format!("{:.1} Вт, до {:.0} Вт  ·  {:.0}% чипа", g.gpu, g.gpu_max, share));
                ui.end_row();
                k(ui, "Ядра");
                ui.label(format!("{:.1} Вт", g.cpu));
                ui.end_row();
                if g.fps > 0.5 {
                    k(ui, "Кадри");
                    ui.label(format!("{:.0} кадрів/с у середньому", g.fps));
                    ui.end_row();
                }
                k(ui, "Зайнятість");
                ui.label(format!("відеоядро {:.0}%", g.util));
                ui.end_row();
                k(ui, "Температура");
                ui.label(format!("{:.0} °C, до {:.0} °C", g.temp, g.temp_max));
                ui.end_row();
                k(ui, "Гальмування");
                if g.throttle_secs < 5 {
                    ui.label(egui::RichText::new("не було").color(GOOD));
                } else {
                    ui.label(egui::RichText::new(format!("{}, {:.0}% гри", dur(g.throttle_secs), thr * 100.0)).color(WARN));
                }
                ui.end_row();
                if g.short_secs >= 30 {
                    k(ui, "Зарядка");
                    ui.label(egui::RichText::new(format!("не встигала {}", dur(g.short_secs))).color(WARN));
                    ui.end_row();
                }
                if g.unplugged_secs >= 30 {
                    k(ui, "Без зарядки");
                    ui.label(dur(g.unplugged_secs));
                    ui.end_row();
                }
            });
            let tip = if thr >= 0.05 {
                if g.mode != "Гра" {
                    "Чип помітно гальмував від нагріву. Може допомогти підставка під ноутбук або режим «Гра»: у ньому ядра холодніші."
                } else {
                    "Чип помітно гальмував від нагріву. Може допомогти підставка під ноутбук."
                }
            } else if g.short_secs >= 60 {
                "Зарядка не встигала за грою, і батарея добирала енергію. Потужніша зарядка це прибирає."
            } else if g.util >= 90.0 {
                "Гра впиралась у відеоядро: кадрів додають більше ват відеоядру або нижчі налаштування графіки в грі."
            } else if g.util < 60.0 {
                "Відеоядро не було зайняте повністю: кадри, найімовірніше, тримав процесор або обмеження кадрів у грі."
            } else {
                ""
            };
            if !tip.is_empty() {
                ui.add_space(4.0);
                hint(ui, tip);
            }
        });
    }

    fn draw_look(&mut self, ui: &mut egui::Ui) {
        section(ui, "Вигляд", |ui| {
            let sp = ui.spacing().item_spacing.x;
            let avail = ui.available_width();
            let per = 2;
            let bw = ((avail - sp * (per as f32 - 1.0)) / per as f32).floor();
            let mut pick = None;
            for chunk in theme::ORDER.chunks(per) {
                ui.horizontal(|ui| {
                    for &k in chunk {
                        let pk = theme::palette(k);
                        let sel = self.view_theme == k;
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(bw, 80.0), egui::Sense::click());
                        let sw = egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 2.0), egui::vec2(bw - 4.0, 48.0));
                        theme::paint_swatch(ui, sw, k);
                        let p = theme::pal(ui);
                        if sel || resp.hovered() {
                            let c = if sel { p.ink } else { p.ink2 };
                            ui.painter().rect_stroke(sw.expand(2.0), 3.0, egui::Stroke::new(if sel { 2.0 } else { 1.0 }, c), egui::StrokeKind::Outside);
                        }
                        let text = if sel { format!("● {}", pk.name) } else { pk.name.to_string() };
                        ui.painter().text(
                            egui::pos2(sw.left(), sw.bottom() + 8.0), egui::Align2::LEFT_TOP, text,
                            egui::FontId::proportional(14.5), if sel { p.ink } else { p.ink2 },
                        );
                        let resp = resp.on_hover_text(pk.about).on_hover_cursor(egui::CursorIcon::PointingHand);
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, sel, pk.name));
                        if resp.clicked() {
                            pick = Some(k);
                        }
                    }
                });
            }
            if let Some(k) = pick {
                self.view_theme = k;
                self.cfg.theme = k;
                config::save(&self.cfg);
            }
            hint(ui, theme::palette(self.view_theme).about);
        });
    }

    fn draw_battery(&mut self, ui: &mut egui::Ui, ac: bool) {
        section(ui, "Батарея", |ui| {
            let mut set: Option<u32> = None;
            ui.horizontal_wrapped(|ui| {
                ui.label("Заряджати до");
                if ui.add(egui::Button::selectable(self.cfg.battery_limit == 80, "80% удома").min_size(egui::vec2(0.0, 28.0))).clicked() {
                    set = Some(80);
                }
                if ui.add(egui::Button::selectable(self.cfg.battery_limit == 100, "100% у дорогу").min_size(egui::vec2(0.0, 28.0))).clicked() {
                    set = Some(100);
                }
            });
            ui.horizontal(|ui| {
                ui.style_mut().spacing.slider_width = (ui.available_width() - 70.0).clamp(120.0, 360.0);
                let resp = ui.add(egui::Slider::new(&mut self.cfg.battery_limit, 40..=100).suffix("%"));
                if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                    set = Some(self.cfg.battery_limit);
                }
            });
            if let Some(v) = set {
                self.cfg.battery_limit = v;
                self.apply_battery();
                config::save(&self.cfg);
            }
            let online = self.batt_state & 1 != 0 || ac;
            let w = self.batt_w.unwrap_or(0.0);
            let (col, text) = if w > 0.3 && online {
                (WARN, format!("Розряджається від зарядки: ноутбук бере більше, ніж дає зарядка, батарея добирає {w:.1} Вт."))
            } else if w > 0.3 {
                (WARN, format!("Працює від батареї: вона віддає {w:.1} Вт."))
            } else if w < -0.3 || self.batt_state & 4 != 0 {
                (theme::pal(ui).accent, if w < -0.3 {
                    format!("Заряджається: +{:.1} Вт, до {}%.", -w, self.cfg.battery_limit)
                } else {
                    format!("Заряджається до {}%.", self.cfg.battery_limit)
                })
            } else if online {
                (GOOD, "Відпочиває: ноутбук живиться напряму від зарядки.".to_string())
            } else {
                (hint_color(ui), "Стан батареї невідомий.".to_string())
            };
            ui.add_space(2.0);
            wrap(ui, egui::RichText::new(format!("●  {text}")).color(col));
            hint(ui, "Батарея старіє найшвидше, коли довго стоїть повна. Якщо ноутбук майже завжди на зарядці, 80% зберігає ємність на роки довше.");
        });
    }

    fn draw_sound(&mut self, ui: &mut egui::Ui) {
        let Some(db) = sound::gain_db() else { return };
        section(ui, "Звук", |ui| {
            let on = db > 0.0;
            let mut want = on;
            if ui.checkbox(&mut want, "Підсилення гучності динаміків").changed() && !sound::set_boost(want) {
                self.status = "Не вдалося перемкнути підсилення: немає програми ASUS.".into();
            }
            let (col, text) = if on {
                (GOOD, format!("●  Зараз увімкнено: Dolby додає {db:.0} дБ."))
            } else {
                (hint_color(ui), "○  Зараз вимкнено: Dolby нічого не додає.".to_string())
            };
            wrap(ui, egui::RichText::new(text).color(col));
            hint(ui, "Те саме підсилення, що в MyASUS. Стан читається з налаштувань Dolby.");
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    }

    fn draw_program(&mut self, ui: &mut egui::Ui) {
        section(ui, "Програма", |ui| {
            if ui.checkbox(&mut self.autostart, "Запускати разом із Windows (згорнутою)").changed() && !autostart::set(self.autostart) {
                self.autostart = autostart::enabled();
                self.status = "Не вдалося змінити автозапуск.".into();
            }
            hint(ui, "Потрібно, щоб режим для гри вмикався сам, без відкривання програми.");
            if ui.checkbox(&mut self.cfg.apply_on_start, "Під час запуску вмикати останній режим і ліміт заряду").changed() {
                config::save(&self.cfg);
            }
            if ui.checkbox(&mut self.cfg.auto_update, "Оновлюватися під час запуску").on_hover_text(
                "Завантажує готову нову версію з GitHub, перевіряє, що вона запускається, і замінює стару."
            ).changed() {
                config::save(&self.cfg);
            }
            let st = self.updater.state();
            let (col, text) = match &st {
                update::State::Idle => (hint_color(ui), "Оновлення ще не перевірялися.".to_string()),
                update::State::Checking => (hint_color(ui), "Перевіряю оновлення…".to_string()),
                update::State::Latest => (GOOD, "●  Встановлено найновішу версію.".to_string()),
                update::State::Downloading => (hint_color(ui), "Завантажую нову версію…".to_string()),
                update::State::Ready => (GOOD, "●  Нову версію встановлено, лишилося перезапустити програму.".to_string()),
                update::State::Failed(e) => (WARN, format!("●  Не вдалося оновити: {e}.")),
            };
            wrap(ui, egui::RichText::new(text).color(col));
            if st == update::State::Ready {
                if ui.button("Перезапустити зараз").clicked() {
                    self.restart(ui.ctx());
                }
            } else if ui.add_enabled(!self.updater.busy(), egui::Button::new("Перевірити оновлення")).clicked() {
                self.updater.check(false);
            }
        });
    }

    fn draw_games(&mut self, ui: &mut egui::Ui) {
        section(ui, "Ігри, яких програма не впізнає", |ui| {
            hint(ui, "Впиши назви файлів гри через кому. Назву видно в Диспетчері завдань, вкладка «Подробиці».");
            let accent = theme::pal(ui).accent;
            ui.visuals_mut().selection.bg_fill = accent.gamma_multiply(0.45);
            ui.visuals_mut().selection.stroke = egui::Stroke::new(1.0, accent);
            let r = ui.add(egui::TextEdit::singleline(&mut self.games_text).hint_text("наприклад game.exe, other.exe").desired_width(f32::INFINITY));
            if r.lost_focus() {
                self.cfg.game_exes = games::parse_list(&self.games_text);
                self.games_text = self.cfg.game_exes.join(", ");
                if let Ok(mut e) = self.games.extra.lock() {
                    *e = self.cfg.game_exes.clone();
                }
                config::save(&self.cfg);
                self.status = if self.cfg.game_exes.is_empty() {
                    "Список доданих ігор порожній.".into()
                } else {
                    format!("Збережено: {}.", self.cfg.game_exes.join(", "))
                };
            }
        });
    }

    fn draw_screen(&mut self, ui: &mut egui::Ui) {
        section(ui, "Екран: енергозбереження", |ui| {
            wrap(ui, egui::RichText::new("Коли картинка не змінюється, екран сам тримає останній кадр (Panel Self Refresh). Трохи економить батарею, але курсор після паузи може рушати ривком."));
            match self.psr_reg {
                None => {
                    hint(ui, "Налаштування Intel для екрана не знайдено.");
                }
                Some(on) => {
                    let mut want = on;
                    if ui.checkbox(&mut want, "Увімкнути енергозбереження екрана").changed() {
                        self.status = if display::set_psr(want) {
                            "Енергозбереження екрана змінено. Запрацює після перезапуску ноутбука.".into()
                        } else {
                            "Не вдалося змінити: потрібен дозвіл адміністратора.".into()
                        };
                        self.psr_reg = display::psr_enabled();
                    }
                    if let Some(a) = self.cfg.psr_at_boot {
                        let s = if a { "увімкнено" } else { "вимкнено" };
                        hint(ui, &if a != on {
                            format!("Зараз діє: {s}. Зміна запрацює після перезапуску.")
                        } else {
                            format!("Зараз діє: {s}.")
                        });
                    }
                }
            }
            ui.add_space(4.0);
            let f = |v: Option<f64>| v.map(|w| format!("{w:.1} Вт")).unwrap_or("мало даних".into());
            let [off, on] = &self.cfg.psr_stats;
            egui::Grid::new("psr").striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                ui.label("");
                ui.strong("Увімкнено");
                ui.strong("Вимкнено");
                ui.end_row();
                ui.label("З батареї");
                ui.label(format!("{} · {} хв", f(on.batt()), on.batt_n / 60));
                ui.label(format!("{} · {} хв", f(off.batt()), off.batt_n / 60));
                ui.end_row();
                ui.label("Чип");
                ui.label(f(on.pkg()));
                ui.label(f(off.pkg()));
                ui.end_row();
            });
            hint(ui, "Менше ват означає довше від батареї. Порівнюй за схожої роботи.");
            if ui.button("Почати порівняння заново").clicked() {
                self.cfg.psr_stats = Default::default();
                config::save(&self.cfg);
            }
        });
    }

    fn draw_modes(&mut self, ui: &mut egui::Ui) {
        section(ui, "Що вмикає кожен режим", |ui| {
            hint(ui, "Вентилятор: вбудований режим ASUS (назви за звуком). Частота ядер: стеля частоти; менше означає холодніше й більше ват відеоядру. Розгін: короткий турбо-розгін ядер, швидше, але гарячіше.");
            ui.add_space(4.0);
            let mut changed = false;
            if ui.available_width() < 520.0 {
                // narrow: one block per mode, controls wrap instead of being cut off
                for (i, p) in self.cfg.profiles.iter_mut().enumerate() {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.allocate_ui_with_layout(egui::vec2(86.0, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_min_width(86.0);
                            ui.strong(&p.name);
                        });
                        egui::ComboBox::from_id_salt(("fan", i)).selected_text(fan_name(p.asus_mode)).show_ui(ui, |ui| {
                            for (v, n) in ASUS_FAN.iter().enumerate() {
                                changed |= ui.selectable_value(&mut p.asus_mode, v as u32, *n).changed();
                            }
                        }).response.on_hover_text("Вентилятор");
                        egui::ComboBox::from_id_salt(("turbo", i)).selected_text(format!("розгін: {}", turbo_name(p.boost))).show_ui(ui, |ui| {
                            for (v, n) in TURBO.iter().enumerate() {
                                changed |= ui.selectable_value(&mut p.boost, v as u32, *n).changed();
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        ui.label("Частота ядер до");
                        ui.spacing_mut().slider_width = (ui.available_width() - 70.0).clamp(90.0, 220.0);
                        changed |= ui.add(egui::Slider::new(&mut p.cpu_max, 20..=cpu_top(&p.name)).suffix("%")).changed();
                    });
                }
            } else {
                egui::ScrollArea::horizontal().id_salt("modes_scroll").show(ui, |ui| {
                    ui.spacing_mut().slider_width = 110.0;
                    egui::Grid::new("modes").striped(true).spacing([10.0, 8.0]).show(ui, |ui| {
                        ui.strong("Режим");
                        ui.strong("Вентилятор");
                        ui.strong("Частота ядер");
                        ui.strong("Розгін");
                        ui.end_row();
                        for (i, p) in self.cfg.profiles.iter_mut().enumerate() {
                            ui.label(&p.name);
                            egui::ComboBox::from_id_salt(("fan", i)).selected_text(fan_name(p.asus_mode)).show_ui(ui, |ui| {
                                for (v, n) in ASUS_FAN.iter().enumerate() {
                                    changed |= ui.selectable_value(&mut p.asus_mode, v as u32, *n).changed();
                                }
                            });
                            changed |= ui.add(egui::Slider::new(&mut p.cpu_max, 20..=cpu_top(&p.name)).suffix("%")).changed();
                            egui::ComboBox::from_id_salt(("turbo", i)).selected_text(turbo_name(p.boost)).show_ui(ui, |ui| {
                                for (v, n) in TURBO.iter().enumerate() {
                                    changed |= ui.selectable_value(&mut p.boost, v as u32, *n).changed();
                                }
                            });
                            ui.end_row();
                        }
                    });
                });
            }
            if changed {
                config::save(&self.cfg);
                let a = self.cfg.active;
                self.apply(a);
            }
            hint(ui, &format!(
                "Увесь чип програма не обмежує: межу 28 Вт тримає ASUS. Код вентиляторного режиму зараз {}.",
                self.mode_raw.map(|m| m.to_string()).unwrap_or("—".into())
            ));
            if ui.button("Забути, скільки ват бачили в кожному режимі")
                .on_hover_text("Скидає «Найбільше в режимі…» на головній вкладці.")
                .clicked()
            {
                for p in self.cfg.profiles.iter_mut() {
                    p.peak_seen = 0.0;
                    p.limit_peak = None;
                    p.limit_long = None;
                }
                config::save(&self.cfg);
                self.status = "Побачені вати забуто.".into();
            }
        });
    }

}

impl eframe::App for App {
    /// The window is see-through; every look paints its own background, Hyperglass lets Windows blur behind it.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    /// Runs before every frame and also while the window is hidden next to the clock,
    /// so sensors, the game auto-switch and the tray menu keep working.
    fn logic(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        if self.start_minimized {
            self.start_minimized = false;
            if self.tray.is_some() {
                self.hide(ctx);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide(ctx);
        }
        self.run_test_hide(ctx);
        if self.single.asked() {
            self.show_window(ctx);
        }
        self.check_screen();
        self.check_blackout();
        self.tick_sensors();
        self.run_tray(ctx);
        self.check_update(ctx);
        ctx.request_repaint_after(Duration::from_millis(if self.blackout.dark() { 100 } else { 500 }));
    }

    /// The screen thread dies with the program, so the brightness is put back right here.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.blackout.close();
        if let Some(v) = self.cfg.dim_saved {
            if saver::set_brightness(v) {
                self.cfg.dim_saved = None;
                config::save(&self.cfg);
            }
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _f: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.run_shots(&ctx);
        let (ac, batt) = power_status();
        if let Some(l) = self.look.as_mut() {
            l.set(&ctx, self.view_theme);
            if self.backdrop_for != Some(l.kind) {
                l.live = backdrop::set(self.hwnd, l.p.frost);
                trace(&format!("backdrop: look {} live {}", l.kind, l.live));
                self.backdrop_for = Some(l.kind);
            }
            l.paint(&ctx);
        }

        egui::CentralPanel::default().frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 14))).show(root, |ui| {
            let wide = ui.available_width() >= 900.0;
            let max_w = if wide { 1200.0 } else { 660.0 };
            centered(ui, max_w, |ui| self.draw_header(ui, ac, batt));
            ui.add_space(6.0);
            let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(y) = self.shot_scroll {
                sa = sa.vertical_scroll_offset(y);
            }
            sa.show(ui, |ui| {
                centered(ui, max_w, |ui| {
                    if self.tab == 0 {
                        if wide {
                            ui.columns(2, |c| {
                                let (l, r) = c.split_at_mut(1);
                                l[0].with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                    self.draw_mode(ui);
                                    self.draw_battery(ui, ac);
                                    self.draw_sound(ui);
                                });
                                r[0].with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                    self.draw_live(ui);
                                    self.draw_report(ui);
                                });
                            });
                        } else {
                            self.draw_mode(ui);
                            self.draw_live(ui);
                            self.draw_report(ui);
                            self.draw_battery(ui, ac);
                            self.draw_sound(ui);
                        }
                    } else if wide {
                        ui.columns(2, |c| {
                            let (l, r) = c.split_at_mut(1);
                            l[0].with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                self.draw_modes(ui);
                                self.draw_games(ui);
                                self.draw_program(ui);
                            });
                            r[0].with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                self.draw_look(ui);
                                self.draw_screen(ui);
                            });
                        });
                    } else {
                        self.draw_look(ui);
                        self.draw_modes(ui);
                        self.draw_games(ui);
                        self.draw_program(ui);
                        self.draw_screen(ui);
                    }
                });
            });
        });
    }
}

/// Developer aid: with ZC_SHOT_DIR set, the app resizes itself and saves pictures of its own window.
struct ShotPlan {
    dir: std::path::PathBuf,
    steps: Vec<(f32, f32, u8, usize, String)>,
    i: usize,
    started: bool,
    since: Instant,
    done: Arc<AtomicBool>,
    requested: bool,
}

impl ShotPlan {
    fn new(dir: std::path::PathBuf) -> Self {
        ShotPlan {
            dir,
            steps: {
                let mut v: Vec<(f32, f32, u8, usize, String)> =
                    theme::ORDER.iter().map(|&k| (1280.0, 820.0, 0u8, k, format!("wide-main-{k}"))).collect();
                v.push((1280.0, 820.0, 1, 2, "wide-settings-2".into()));
                v.push((460.0, 900.0, 0, 2, "narrow-main-2".into()));
                v.push((460.0, 900.0, 1, 3, "narrow-settings-3".into()));
                v.push((1280.0, 820.0, 0, 2, "wide-report-2".into()));
                v.push((460.0, 900.0, 0, 3, "narrow-report-3".into()));
                v
            },
            i: 0,
            started: false,
            since: Instant::now(),
            done: Arc::new(AtomicBool::new(false)),
            requested: false,
        }
    }
}

/// Save an image as a 32-bit top-down BMP.
fn write_bmp(path: &std::path::Path, img: &egui::ColorImage) {
    let [w, h] = img.resolution();
    let mut b = Vec::with_capacity(54 + w * h * 4);
    let size = (54 + w * h * 4) as u32;
    b.extend_from_slice(b"BM");
    b.extend_from_slice(&size.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&54u32.to_le_bytes());
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&(w as i32).to_le_bytes());
    b.extend_from_slice(&(-(h as i32)).to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(&[0u8; 24]);
    for c in img.pixels() {
        b.extend_from_slice(&[c.b(), c.g(), c.r(), 255]);
    }
    let _ = std::fs::write(path, b);
}

impl App {
    fn run_shots(&mut self, ctx: &egui::Context) {
        let Some(s) = self.shot.as_mut() else { return };
        ctx.request_repaint();
        if s.requested && s.done.load(Ordering::SeqCst) {
            s.i += 1;
            s.started = false;
            s.requested = false;
            s.done.store(false, Ordering::SeqCst);
        }
        let Some((w, h, tab, look, name)) = s.steps.get(s.i).cloned() else {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(620.0, 880.0)));
            self.tab = 0;
            self.shot = None;
            self.demo = None;
            self.shot_scroll = None;
            self.view_theme = self.cfg.theme;
            return;
        };
        if !s.started {
            // let the sensors fill in first
            if s.i == 0 && s.since.elapsed() < Duration::from_secs(5) {
                return;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
            s.started = true;
            s.since = Instant::now();
            self.tab = tab;
            self.view_theme = look;
            self.shot_scroll = if name.contains("report") { Some(if w > 900.0 { 420.0 } else { 900.0 }) } else { None };
        } else if !s.requested && s.since.elapsed() > Duration::from_millis(2500) {
            let path = s.dir.join(format!("{name}.bmp"));
            let done = s.done.clone();
            ctx.request_screenshot(move |img| {
                write_bmp(&path, &img);
                done.store(true, Ordering::SeqCst);
            });
            s.requested = true;
        }
    }
}

/// Bigger, easier-to-read text and roomier controls than egui's defaults.
fn setup_style(ctx: &egui::Context) {
    use egui::{FontFamily::Proportional, FontId, TextStyle};
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.text_styles.insert(TextStyle::Heading, FontId::new(22.0, Proportional));
        s.text_styles.insert(TextStyle::Body, FontId::new(14.5, Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(14.5, Proportional));
        s.text_styles.insert(TextStyle::Small, FontId::new(12.5, Proportional));
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.slider_width = 160.0;
    });
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.visuals.widgets.noninteractive.fg_stroke.color = egui::Color32::from_gray(225);
        s.visuals.widgets.inactive.fg_stroke.color = egui::Color32::from_gray(232);
    });
}

/// Keeps the screen on and the laptop awake. The state belongs to the thread that sets it,
/// so it is called only from the UI thread (startup and the checkbox).
fn keep_awake(on: bool) {
    let flags = if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
    unsafe { SetThreadExecutionState(flags) };
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == update::CHECK) {
        return Ok(());
    }
    trace("start");
    update::wait_for_old();
    let Some(single) = single::Single::take(!std::env::args().any(|a| a == autostart::FLAG)) else {
        trace("already running");
        return Ok(());
    };
    std::panic::set_hook(Box::new(|i| trace(&format!("PANIC: {i}"))));
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([620.0, 880.0]).with_min_inner_size([420.0, 480.0]).with_title("Zenbook Control").with_transparent(true)
            .with_icon(std::sync::Arc::new(egui::IconData { rgba: tray::icon_rgba(1, 64), width: 64, height: 64 })),
        ..Default::default()
    };
    eframe::run_native("Zenbook Control", opts, Box::new(|cc| {
        setup_style(&cc.egui_ctx);
        let mut app = App::new(single);
        if app.cfg.keep_awake || app.cfg.screen_off {
            keep_awake(true);
        }
        app.look = Some(theme::Look::new(&cc.egui_ctx, app.cfg.theme));
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    app.hwnd = w.hwnd.get();
                }
            }
        }
        let names: Vec<String> = app.cfg.profiles.iter().map(|p| p.name.clone()).collect();
        app.tray = tray::Tray::new(&names, cc.egui_ctx.clone());
        trace(if app.tray.is_some() { "tray: ok" } else { "tray: failed" });
        Ok(Box::new(app))
    }))
}
