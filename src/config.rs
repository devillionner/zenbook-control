use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
pub struct Profile {
    pub name: String,
    /// value written to the ASUS fan/performance mode device
    pub asus_mode: u32,
    pub cpu_max: u32,
    pub boost: u32,
    /// short plain-language note on what the mode is for
    #[serde(default)]
    pub about: String,
    /// highest chip power seen while this mode was on, W
    #[serde(default)]
    pub peak_seen: f64,
    /// highest fan speed seen in this mode, rounds per minute; 0 = not seen yet
    #[serde(default)]
    pub fan_seen: u32,
    /// measured with the built-in test: short peak and sustained power, W
    #[serde(default)]
    pub limit_peak: Option<f64>,
    #[serde(default)]
    pub limit_long: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Stat {
    pub batt_sum: f64,
    pub batt_n: u64,
    pub pkg_sum: f64,
    pub pkg_n: u64,
}

impl Stat {
    pub fn batt(&self) -> Option<f64> {
        (self.batt_n >= 60).then(|| self.batt_sum / self.batt_n as f64)
    }
    pub fn pkg(&self) -> Option<f64> {
        (self.pkg_n >= 60).then(|| self.pkg_sum / self.pkg_n as f64)
    }
}

/// Name of the built-in energy-saving mode.
pub const SAVER: &str = "Енергозбереження";

/// Windows settings from before the energy-saving mode, to put back after it.
/// Numbers are the values of the Balanced plan, on the battery unless named `_ac`.
/// None = could not be read, or is already put back.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
pub struct SaverBefore {
    /// active power plan
    pub plan: Option<String>,
    /// power mode on the charger and on the battery
    pub mode_ac: Option<String>,
    pub mode_dc: Option<String>,
    /// battery percent at which Windows energy saver turns on
    pub saver_level: Option<u32>,
    pub cpu_max: Option<u32>,
    /// the same for the performance cores
    pub cpu_max_p: Option<u32>,
    pub boost: Option<u32>,
    /// the same three on the charger
    pub cpu_max_ac: Option<u32>,
    pub cpu_max_p_ac: Option<u32>,
    pub boost_ac: Option<u32>,
    pub brightness: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Config {
    pub profiles: Vec<Profile>,
    pub active: usize,
    pub battery_limit: u32,
    /// not used any more, the picked mode always comes back; older versions need it in the file
    #[serde(default = "yes")]
    pub apply_on_start: bool,
    /// mode to go back to after the running game (survives a crash)
    #[serde(default)]
    pub before_game: Option<usize>,
    /// boot time (unix minutes) and the PSR setting that was active at that boot
    #[serde(default)]
    pub boot_min: u64,
    #[serde(default)]
    pub psr_at_boot: Option<bool>,
    /// [PSR off, PSR on]
    #[serde(default)]
    pub psr_stats: [Stat; 2],
    /// switch to the game mode while a game runs, then back
    #[serde(default)]
    pub auto_game: bool,
    /// keep the screen on and the laptop awake while the app runs
    #[serde(default)]
    pub keep_awake: bool,
    /// stay awake, but black out the screen after a while without input (excludes `keep_awake`)
    #[serde(default)]
    pub screen_off: bool,
    /// brightness from before the blackout, until it is put back (survives a crash)
    #[serde(default)]
    pub dim_saved: Option<u32>,
    /// the "stay awake with the lid closed" checkbox
    #[serde(default)]
    pub lid_on: bool,
    /// lid actions from before, per power plan; while the checkbox is off, what is still to be put back
    #[serde(default)]
    pub lid_saved: crate::lid::Saved,
    /// extra game exe names the user added
    #[serde(default)]
    pub game_exes: Vec<String>,
    /// look of the old window (build-5 and before), kept for going back to it
    #[serde(default)]
    pub theme: usize,
    /// colours and shape of the window, numbers from theme.rs and ui.rs
    #[serde(default)]
    pub palette: usize,
    /// watts the laptop takes on battery besides the chip (screen, memory, Wi-Fi), learned
    #[serde(default = "rest")]
    pub rest_w: f64,
    #[serde(default)]
    pub shape: u8,
    /// summary of the last game that ran at least a minute
    #[serde(default)]
    pub last_game: Option<GameReport>,
    /// Some while the energy-saving mode is on, and after it while something is still not put back
    #[serde(default)]
    pub saver: Option<SaverBefore>,
    /// mode to go back to when the energy-saving mode is turned off
    #[serde(default = "normal")]
    pub saver_return: usize,
    /// turn the energy-saving mode on without the charger, and back when it is plugged in
    #[serde(default)]
    pub auto_saver: bool,
    /// games run at up to 60 frames a second on battery, in every mode
    #[serde(default = "yes")]
    pub battery_games: bool,
    /// games with their own limit on battery: name without .exe, small letters -> 1 up to 40, 2 up to 30
    #[serde(default)]
    pub game_fps: BTreeMap<String, i32>,
    /// the energy-saving mode was turned on by the app, not by hand (survives a restart)
    #[serde(default)]
    pub saver_auto: bool,
    /// charger state already handled, so a change made while the app was closed is seen too
    #[serde(default)]
    pub last_ac: Option<bool>,
    /// the keyboard light goes out after a minute without a touch
    #[serde(default = "yes")]
    pub key_light_auto: bool,
    /// look for a new version on GitHub at start and install it
    #[serde(default = "yes")]
    pub auto_update: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct GameReport {
    pub name: String,
    /// when it ended, local time, e.g. "18.12 о 21:40"
    pub ended: String,
    pub secs: u64,
    /// the mode that was on most of the time
    pub mode: String,
    pub pkg: f64,
    pub cpu: f64,
    pub gpu: f64,
    pub gpu_max: f64,
    pub temp: f64,
    pub temp_max: f64,
    /// average graphics load, %
    pub util: f64,
    /// seconds slowed down by heat
    pub throttle_secs: u64,
    /// seconds the battery gave power while the charger was plugged in
    pub short_secs: u64,
    /// seconds without the charger
    pub unplugged_secs: u64,
    /// average frames per second (0 when PresentMon could not see the game)
    #[serde(default)]
    pub fps: f64,
}

fn yes() -> bool {
    true
}

fn rest() -> f64 {
    4.5
}

fn normal() -> usize {
    1
}

impl Default for Config {
    fn default() -> Self {
        let p = |n: &str, m, c, b, a: &str| Profile {
            name: n.into(),
            asus_mode: m,
            cpu_max: c,
            boost: b,
            about: a.into(),
            peak_seen: 0.0,
            fan_seen: 0,
            limit_peak: None,
            limit_long: None,
        };
        Config {
            profiles: vec![
                p("Тихий", 1, 60, 0, "Для навчання, фільмів і роботи від батареї. Найхолодніше й найтихіше."),
                p("Звичайний", 0, 100, 1, "Для повсякденної роботи, як було з коробки."),
                p("Гра", 2, 75, 0, "Для ігор. Обмежує лише ядра процесора: до 75% частоти й без розгону. Увесь чип не обмежено, тож вати, які не взяли ядра, дістаються відеоядру Arc. Вентилятор крутиться активніше."),
                p("Максимум", 3, 100, 2, "Для важкої роботи процесора на зарядці: архіви, рендер, компіляція. Ядра на 100% з агресивним розгоном. В іграх часто гірше за «Гру», бо ядра забирають вати у відеоядра. Найгучніше."),
                p(SAVER, 1, 60, 0, "Щоб якнайдовше працювати від батареї. Вмикає план Balanced, найкращу енергоефективність і заощадження заряду Windows, яскравість 30% і тихий вентилятор, а ядра тримає до 60% без розгону і від батареї, і на зарядці. Програм не закриває. Коли вимкнеш або обереш інший режим, попередні налаштування повернуться."),
            ],
            active: 1,
            battery_limit: 80,
            apply_on_start: true,
            before_game: None,
            boot_min: 0,
            psr_at_boot: None,
            psr_stats: Default::default(),
            auto_game: false,
            keep_awake: false,
            screen_off: false,
            dim_saved: None,
            lid_on: false,
            lid_saved: Default::default(),
            game_exes: Vec::new(),
            theme: 0,
            palette: 0,
            rest_w: rest(),
            shape: 0,
            last_game: None,
            saver: None,
            saver_return: normal(),
            auto_saver: false,
            battery_games: true,
            game_fps: BTreeMap::new(),
            saver_auto: false,
            last_ac: None,
            key_light_auto: true,
            auto_update: true,
        }
    }
}

pub fn path() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("ZenbookControl").join("config.json")
}

/// False only before the very first save.
pub fn exists() -> bool {
    path().exists()
}

pub fn load() -> Config {
    let text = std::fs::read_to_string(path()).ok();
    // a file saved by Notepad or PowerShell may start with a BOM; ignore it
    let parsed = text.as_deref().map(|s| serde_json::from_str::<Config>(s.trim_start_matches('\u{feff}')));
    let mut c: Config = match parsed {
        Some(Ok(c)) => c,
        Some(Err(_)) => {
            // keep the unreadable file instead of losing the settings in it
            let _ = std::fs::copy(path(), path().with_extension("bad.json"));
            Config::default()
        }
        None => Config::default(),
    };
    // built-in modes always get the current notes (they are not editable in the app)
    let d = Config::default();
    // settings from before the energy-saving mode existed: add it
    if !c.profiles.iter().any(|p| p.name == SAVER) {
        c.profiles.extend(d.profiles.iter().find(|p| p.name == SAVER).cloned());
    }
    for (p, q) in c.profiles.iter_mut().zip(d.profiles.iter()) {
        if p.name == q.name {
            p.about = q.about.clone();
        }
    }
    c
}

/// Written to a file next to it and renamed, so a crash never leaves half a config.
pub fn save(c: &Config) {
    let p = path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(s) = serde_json::to_string_pretty(c) {
        let tmp = p.with_extension("json.tmp");
        let done = write_synced(&tmp, &s).and_then(|_| std::fs::rename(&tmp, &p));
        if let Err(e) = done {
            crate::trace(&format!("config: not saved: {e}"));
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

fn write_synced(p: &std::path::Path, s: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(p)?;
    f.write_all(s.as_bytes())?;
    f.sync_all()
}
