#![windows_subsystem = "windows"]
mod arc;
mod tray;
mod theme;
mod atk;
mod autostart;
mod battery;
mod blackout;
mod calm;
mod config;
mod display;
mod fps;
mod frame;
mod games;
mod keylight;
mod lid;
mod plan;
mod saver;
mod sensors;
mod single;
mod sound;
mod ui;
mod update;
mod view;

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
    /// seconds since the charge limit was last compared with the picked one
    limit_age: u32,
    limit_drift: u32,
    /// frame limit last given to the graphics driver
    fps_set: Option<arc::Endurance>,
    status: String,
    batt: Option<battery::Battery>,
    batt_w: Option<f64>,
    psr_reg: Option<bool>,
    last_save: Instant,
    measure: Option<Measure>,
    games: games::Watcher,
    /// game that switched the mode, the mode to go back to, and when the game was last seen
    game: Option<String>,
    game_gone: Option<Instant>,
    autostart: bool,
    start_minimized: bool,
    /// set by «Вийти» in the tray menu: then the window's X really closes
    quitting: bool,
    hidden: bool,
    test_hide: Option<std::time::Instant>,
    test_step: u8,
    status_seen: String,
    status_since: Instant,
    tray: Option<tray::Tray>,
    /// the game running now and what it has used so far
    run: Option<GameRun>,
    win: ui::Ui2,
    /// speaker boost, read once a second
    boost: Option<f32>,
    /// energy left in the battery, Wh
    stored: Option<f64>,
    forecast: calm::Forecast,
    /// what the window shows: an average, renewed every few seconds
    calm: sensors::Reading,
    calm_age: u32,
    /// fan, temperature and watts in the bottom row
    foot: [calm::Steady; 3],
    foot_now: [f64; 3],
    fps: calm::Steady,
    fps_now: Option<f64>,
    /// what holds the game back, for the readings page
    neck_now: Option<(String, String)>,
    /// mode and seconds in it, so the fan has settled before its speed is remembered
    settled: (usize, u32),
    /// frames of the running game, from PresentMon
    frames: fps::Counter,
    single: single::Single,
    screen: saver::Screen,
    key_light: keylight::KeyLight,
    /// the laptop has a keyboard light we can set
    has_key_light: bool,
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
        let has_key_light = atk.as_ref().is_some_and(|a| a.key_light().is_some());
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
            limit_age: 0,
            limit_drift: 0,
            fps_set: None,
            status: String::new(),
            batt,
            batt_w: None,
            psr_reg,
            last_save: Instant::now(),
            measure: None,
            games: games::Watcher::start(cfg.game_exes.clone()),
            game: None,
            game_gone: None,
            autostart: autostart::enabled(),
            start_minimized: std::env::args().any(|a| a == autostart::FLAG),
            quitting: false,
            hidden: false,
            test_hide: std::env::var_os("ZC_TEST_HIDE").map(|_| std::time::Instant::now()),
            test_step: 0,
            status_seen: String::new(),
            status_since: Instant::now(),
            win: ui::Ui2::new(),
            boost: sound::gain_db(),
            stored: None,
            forecast: Default::default(),
            calm: Default::default(),
            calm_age: 0,
            foot: Default::default(),
            foot_now: Default::default(),
            fps: Default::default(),
            fps_now: None,
            neck_now: None,
            settled: (0, 0),
            frames: fps::Counter::new(),
            single,
            screen: saver::Screen::start(),
            key_light: Default::default(),
            has_key_light,
            blackout: Default::default(),
            blackout_after: Instant::now(),
            ac_was: power_status().0,
            tick_ms: uptime_ms(),
            reapply_at: None,
            updater: update::Updater::new(),
            update_told: false,
            tray: None,
            run: None,
            cfg,
        };
        // left dark by a crash or a shutdown during the blackout
        if let Some(v) = a.cfg.dim_saved {
            a.screen.send(saver::Job::Unblack(v));
            // let the brightness come back first, otherwise the next blackout remembers 0
            a.blackout_after = Instant::now() + Duration::from_secs(20);
        }
        if config::exists() {
            // the picked mode and limit win over what the laptop woke up with:
            // a crash or a power reset drops them to the ASUS defaults
            if let Some(b) = a.cfg.before_game.take().filter(|b| *b < a.cfg.profiles.len()) {
                // closed while a game was running: the mode from before it
                a.cfg.active = b;
            }
            a.apply(a.cfg.active);
            a.apply_battery();
        } else if let Some(x) = a.atk.as_ref() {
            // the very first start: take over what the laptop has now (0 = no limit set)
            if let Some(v) = x.get(atk::DEV_BATTERY_LIMIT) {
                a.cfg.battery_limit = if (40..=100).contains(&v) { v } else { 100 };
            }
            if let Some(i) = x.get(atk::DEV_MODE).and_then(|m| a.cfg.profiles.iter().position(|p| p.asus_mode == m && p.name != config::SAVER)) {
                a.cfg.active = i;
            }
        }
        // the charger was plugged in or pulled while the app was closed
        let follow = a.cfg.auto_saver || a.cfg.saver_auto;
        if !follow || a.cfg.last_ac.is_none() {
            a.cfg.last_ac = Some(a.ac_was);
        } else if a.cfg.last_ac != Some(a.ac_was) {
            a.reapply_at = Some(Instant::now() + Duration::from_secs(3));
        }
        if a.cfg.auto_update {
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
        // before anything changes; while the screen is blacked out, what it had before that
        let had = self.cfg.dim_saved.or_else(|| saver::chosen_brightness(power_status().0)).filter(|v| *v > 0);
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
            self.cfg.saver = Some(if first { saver::snapshot(old, had) } else { saver::charger_limits(old) });
            self.cfg.active = i;
            config::save(&self.cfg);
        } else if let Some(mut b) = self.cfg.saver.take() {
            // leaving the energy-saving mode: first put back what it changed;
            // what fails stays in the config and is tried again with the next mode change
            bad = saver::restore(&mut b);
            if let Some(v) = b.brightness.filter(|_| light) {
                // cleared when the screen thread reports it is done
                trace(&format!("brightness: back to {v}"));
                self.screen.send(saver::Job::Restore(v));
            }
            self.cfg.saver = (b != Default::default()).then_some(b);
        }
        self.cfg.active = i;
        if first && light {
            let kept = self.cfg.saver.as_ref().and_then(|b| b.brightness);
            trace(&format!("brightness: {kept:?} is kept while saving energy"));
            // not known what to put back later: the screen is left alone
            if kept.is_some() {
                self.screen.send(saver::Job::Dim);
            }
        }
        let asus = self.atk.as_ref().map(|a| a.set(atk::DEV_MODE, p.asus_mode)).unwrap_or(false);
        let win = if saver {
            bad = saver::enable(p.cpu_max, p.boost);
            true
        } else {
            let modes = saver::modes_of(&p.name);
            // first the plan, the core limits below go into the active one
            if modes.is_some() && !saver::to_balanced() {
                bad.push("план живлення");
            }
            let ok = plan::apply(p.cpu_max, p.boost);
            if !saver::set_power_modes(modes.map(|m| m.0), modes.map(|m| m.1)) {
                bad.push("режим живлення Windows");
            }
            ok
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

    /// The ASUS service can also set its own charge limit after the app has started.
    fn hold_limit(&mut self) {
        self.limit_age += 1;
        if self.limit_age < 30 {
            return;
        }
        self.limit_age = 0;
        let want = self.cfg.battery_limit.clamp(40, 100);
        let Some(now) = self.atk.as_ref().and_then(|a| a.get(atk::DEV_BATTERY_LIMIT)) else { return };
        // 0 = no limit set
        if (if now == 0 { 100 } else { now }) != want {
            self.limit_drift += 1;
            // not forever, the log is a plain file
            if self.limit_drift <= 20 {
                trace(&format!("charge limit: {now} instead of {want}, set back"));
            }
            self.apply_battery();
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
        if !self.cfg.battery_games {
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

    /// Limit on battery picked for one game.
    fn set_game_fps(&mut self, key: String, level: i32) {
        if level == 0 {
            self.cfg.game_fps.remove(&key);
        } else {
            self.cfg.game_fps.insert(key, level);
        }
        config::save(&self.cfg);
        self.hold_games();
        let n = [60, 40, 30][level.clamp(0, 2) as usize];
        self.status = if power_status().0 { format!("До {n} кадрів почне діяти від батареї.") } else { format!("Збережено: до {n} кадрів.") };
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
            if self.cfg.before_game == Some(s) {
                // a game is running: change only the mode that comes back after it
                self.cfg.before_game = Some(back);
                return false;
            }
            if self.cfg.active != s {
                return false;
            }
            back
        } else {
            if self.game.is_some() {
                // do not slow a running game down: save energy after it
                if let Some(b) = self.cfg.before_game.filter(|b| *b != s) {
                    self.cfg.saver_return = b;
                    self.cfg.saver_auto = true;
                    self.cfg.before_game = Some(s);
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

    fn check_key_light(&mut self) {
        let (Some(a), true, Some((_, ms))) = (&self.atk, self.has_key_light, blackout::last_input()) else { return };
        // nothing to do until a touch, so the laptop is not asked ten times a second
        if self.key_light.dark() && self.cfg.key_light_auto && ms >= keylight::AFTER * 1000 {
            return;
        }
        let Some(now) = a.key_light() else { return };
        let was = self.key_light.dark();
        if let Some(v) = self.key_light.step(now, ms / 1000, self.cfg.key_light_auto) {
            let ok = a.set_key_light(v);
            if !ok || was != self.key_light.dark() {
                trace(&format!("key light: {now} -> {v}, {ok}"));
            }
        }
    }

    fn check_blackout(&mut self) {
        match self.blackout.tick(self.cfg.screen_off && Instant::now() >= self.blackout_after) {
            Some(blackout::Change::Dark) => {
                trace("blackout: on");
                // on disk before the screen goes dark; 0 does not replace a value not yet put back
                match saver::chosen_brightness(power_status().0) {
                    Some(v) if v > 0 || self.cfg.dim_saved.is_none() => self.cfg.dim_saved = Some(v),
                    _ => {}
                }
                config::save(&self.cfg);
                if self.cfg.dim_saved.is_some() {
                    self.screen.send(saver::Job::Black);
                }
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
        let before = self.cfg.before_game.take().unwrap_or(self.cfg.active);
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
                        self.cfg.before_game = Some(self.cfg.active);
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
                    if let Some(b) = self.cfg.before_game.take() {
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

/// The ASUS limit of the whole chip that holds for long (measured 18 Dec: 28 W, 42 W for a short while).
const CHIP_LIMIT_W: f64 = 28.0;

const ASUS_FAN: [&str; 4] = ["звичайний", "тихий", "продуктивний", "повна швидкість"];
/// Highest core limit that can be picked for a mode, percent.
fn cpu_top(name: &str) -> u32 {
    if name == config::SAVER { saver::CPU_TOP } else { 100 }
}

fn fan_name(v: u32) -> String {
    ASUS_FAN.get(v as usize).map(|s| s.to_string()).unwrap_or(format!("код {v}"))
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
        self.batt_w = st.and_then(|s| s.1);
        self.stored = st.and_then(|s| s.2);
        if st.is_none() && self.hist.len() % 10 == 0 {
            // Windows gave the battery a new number, for example after sleep
            self.batt = battery::Battery::open();
        }
        if power_status().0 {
            self.forecast.reset();
        } else if let Some(left) = self.stored {
            let chip = self.recent(5).pkg_w;
            self.forecast.guess(chip + self.cfg.rest_w, left);
            if let Some(w) = self.batt_w.filter(|w| *w > 0.2) {
                self.forecast.add(w, left);
                self.cfg.rest_w += ((w - chip).clamp(1.0, 20.0) - self.cfg.rest_w) * 0.01;
            }
        }
        self.calm_age += 1;
        if self.calm_age >= 3 || self.hist.len() < 3 {
            self.calm_age = 0;
            self.calm = self.recent(5);
            let fan = self.fan.unwrap_or(0) as f64;
            // stopped is stopped, not "about 100"
            let fan = if fan < 300.0 { 0.0 } else { self.foot[0].show(fan, 100.0) };
            self.neck_now = self.neck();
            self.fps_now = self.frames.read().map(|f| self.fps.show(f.fps, 1.0));
            self.foot_now = [fan, self.foot[1].show(self.calm.temp_c, 1.0), self.foot[2].show(self.calm.pkg_w, 1.0)];
        }
        if !self.hidden {
            self.boost = sound::gain_db();
        }
        let pkg = self.last.pkg_w;
        let act = self.cfg.active;
        if let Some(p) = self.cfg.profiles.get_mut(act) {
            // the mode really set in the laptop must match, otherwise the peak belongs to another mode
            if self.mode_raw.is_none_or(|m| m == p.asus_mode) && pkg > p.peak_seen && pkg < 120.0 {
                p.peak_seen = pkg;
            }
        }
        // the fan needs a while to slow down after a faster mode
        let same = self.settled.0 == act && self.cfg.profiles.get(act).is_some_and(|p| self.mode_raw == Some(p.asus_mode));
        self.settled = (act, if same { self.settled.1 + 1 } else { 0 });
        if let (Some(p), Some(f), true) = (self.cfg.profiles.get_mut(act), self.fan, self.settled.1 >= 30) {
            // above this it is a wrong reading
            if f > p.fan_seen && f < 12_000 {
                p.fan_seen = f;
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
        self.hold_limit();
        self.hold_games();
        self.check_game();
        self.track_game();
        let found = self.games.found.lock().ok().and_then(|g| g.clone());
        // Roblox is counted only while the window is open: it stays running after its window is closed
        let seen = if self.hidden { found } else { found.or_else(|| self.games.limited.lock().ok().and_then(|g| g.clone())) };
        self.frames.follow(seen.as_deref());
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

fn is_problem(s: &str) -> bool {
    let l = s.to_lowercase();
    l.contains("не вдалося") || l.contains("не перемкнувся") || l.contains("не змінився") || l.contains("не встановлено") || l.contains("потрібен дозвіл")
}

impl App {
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
            self.status = "Нова версія готова: запуститься, коли закриєш вікно.".into();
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

    /// Handle clicks on the icon next to the clock and keep it showing the current mode.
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

    /// Average of the last few seconds, so the verdict does not jump every second.
    fn recent(&self, secs: usize) -> sensors::Reading {
        let n = self.hist.len().min(secs);
        if n == 0 {
            return self.last;
        }
        // what is not averaged below is the newest value
        let mut r = sensors::Reading { pkg_w: 0.0, cpu_w: 0.0, gpu_w: 0.0, temp_c: 0.0, gpu_util: 0.0, cpu_util: 0.0, core_max: 0.0, ..self.last };
        for x in self.hist.iter().rev().take(n) {
            r.pkg_w += x.pkg_w / n as f64;
            r.cpu_w += x.cpu_w / n as f64;
            r.gpu_w += x.gpu_w / n as f64;
            r.temp_c += x.temp_c / n as f64;
            r.gpu_util += x.gpu_util / n as f64;
            r.cpu_util += x.cpu_util / n as f64;
            r.core_max += x.core_max / n as f64;
        }
        r
    }

    /// What holds the frames back during a game: the graphics, the processor, or nothing.
    fn neck(&self) -> Option<(String, String)> {
        if self.run.is_none() && self.game.is_none() {
            return None;
        }
        let r = self.recent(5);
        // (graphics is the slow one, processor is the slow one, share of time left over)
        let (gpu, cpu, spare) = match self.frames.read() {
            Some(f) => (f.gpu_ms >= f.frame_ms * 0.85, f.cpu_ms >= f.frame_ms * 0.85, 1.0 - f.gpu_ms.max(f.cpu_ms) / f.frame_ms),
            None => (r.gpu_util >= 90.0, r.core_max >= 85.0, 1.0 - r.gpu_util.max(r.core_max) / 100.0),
        };
        let (head, why) = if gpu {
            let mut t = "Відеоядро працює на повну і швидше малювати не може. Щоб кадрів стало більше, знизь у грі графіку або роздільність.".to_string();
            if r.pkg_w >= CHIP_LIMIT_W * 0.93 {
                t += &format!(" Чип уже бере свої {CHIP_LIMIT_W:.0} Вт, більше ноутбук довго не дасть.");
            }
            ("Гру стримує відеоядро", t)
        } else if cpu {
            ("Гру стримує процесор", "Він не встигає готувати кадри, а відеоядро на нього чекає. Нижча графіка тут не допоможе. Спробуй режим «Звичайний» або «Максимум»: у них ядра швидші.".to_string())
        } else {
            let level = self.limited_game().map_or(0, |g| self.fps_level(&g)).clamp(0, 2) as usize;
            let cap = [60.0, 40.0, 30.0][level];
            let fps = self.frames.read().map_or(0.0, |f| f.fps);
            let limited = self.cfg.battery_games && !power_status().0;
            let by = if limited && level > 0 && (fps - cap).abs() < 4.0 {
                format!("Вище {cap:.0} кадрів не пускає ліміт, який ти поставив для цієї гри.")
            } else if (56.0..=64.0).contains(&fps) {
                "Більше 60 кадрів твій екран однаково не покаже.".into()
            } else {
                "Кадри, найімовірніше, обмежує сама гра.".into()
            };
            ("Потужності вистачає", format!("Ноутбук малює кадри із запасом, вільно приблизно {:.0}%. {by}", ((spare * 10.0).round() * 10.0).clamp(10.0, 90.0)))
        };
        Some((head.into(), why))
    }
}

impl eframe::App for App {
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
        self.check_key_light();
        self.tick_sensors();
        self.run_tray(ctx);
        self.check_update(ctx);
        // the sensors are read once a second; more often only where a touch must be noticed at once
        let fast = self.blackout.dark() || (self.key_light.dark() && self.cfg.key_light_auto);
        let wait = if fast { 100 } else if !self.hidden && ctx.input(|i| i.focused) { 500 } else { 1000 };
        ctx.request_repaint_after(Duration::from_millis(wait));
    }

    /// The screen thread dies with the program, so the brightness is put back right here.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.blackout.close();
        if let (Some(v), Some(a)) = (self.key_light.leave(), &self.atk) {
            a.set_key_light(v);
        }
        if let Some(v) = self.cfg.dim_saved {
            if saver::set_brightness(v) {
                self.cfg.dim_saved = None;
                config::save(&self.cfg);
            }
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _f: &mut eframe::Frame) {
        let v = self.view();
        let acts = self.win.show(root, &v);
        for a in acts {
            self.act(a, root.ctx());
        }
    }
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
        viewport: egui::ViewportBuilder::default().with_inner_size([560.0, 730.0]).with_min_inner_size([420.0, 600.0]).with_title("Zenbook Control").with_decorations(false)
            .with_icon(std::sync::Arc::new(egui::IconData { rgba: tray::APP.to_vec(), width: 64, height: 64 })),
        ..Default::default()
    };
    eframe::run_native("Zenbook Control", opts, Box::new(|cc| {
        theme::setup(&cc.egui_ctx);
        let mut app = App::new(single);
        if app.cfg.keep_awake || app.cfg.screen_off {
            keep_awake(true);
        }
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    frame::round(w.hwnd.get());
                }
            }
        }
        let names: Vec<String> = app.cfg.profiles.iter().map(|p| p.name.clone()).collect();
        app.tray = tray::Tray::new(&names, cc.egui_ctx.clone());
        trace(if app.tray.is_some() { "tray: ok" } else { "tray: failed" });
        Ok(Box::new(app))
    }))
}
