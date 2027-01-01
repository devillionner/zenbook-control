//! Between the program and its window: what to show, and what each click does.
use crate::ui::{Act, Game, Mode, Opt, Report, View};
use crate::*;

fn on(list: &mut Vec<Opt>, o: Opt, yes: bool) {
    if yes {
        list.push(o);
    }
}

fn comma(x: f64) -> String {
    format!("{x:.1}").replace('.', ",")
}

/// Name of a game from the name of its file.
fn nice(file: &str) -> String {
    let low = file.to_lowercase();
    let known = [("robloxplayer", "Roblox"), ("civilizationvii", "Civilization VII"), ("civilizationvi", "Civilization VI"), ("civilizationv", "Civilization V"), ("pathofexile", "Path of Exile"), ("bg3", "Baldur's Gate 3")];
    if let Some((_, n)) = known.iter().find(|(k, _)| low.starts_with(k)) {
        return n.to_string();
    }
    // technical endings; the text is cut by letters, not bytes
    let end = ["_dx1", "-win64", "_win64", "-shipping", "_x64"].iter().filter_map(|t| low.find(t)).min();
    let short: String = file.chars().take(end.map_or(usize::MAX, |e| low[..e].chars().count())).collect();
    let mut c = short.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn note(name: &str) -> &'static str {
    match name {
        "Тихий" => "Майже без вентилятора",
        "Звичайний" => "На щодень",
        "Гра" => "Рівні кадри",
        "Максимум" => "Уся потужність",
        config::SAVER => "Найдовше від батареї",
        _ => "",
    }
}

/// What a mode does, in the same rows for each, from the values it really has now.
fn about(p: &config::Profile) -> Vec<(&'static str, String)> {
    let what = match p.name.as_str() {
        "Тихий" => "навчання, фільми, браузер",
        "Звичайний" => "щоденна робота",
        "Гра" => "ігри, більше ват відеоядру",
        "Максимум" => "рендер, архіви, компіляція",
        config::SAVER => "якнайдовше від батареї",
        _ => p.about.as_str(),
    };
    let fan = if p.fan_seen > 0 { format!("до {} об/хв", p.fan_seen) } else { "ще не виміряно".into() };
    let boost = ["без розгону", "з розгоном", "із сильним розгоном"][p.boost.min(2) as usize];
    let (ac, dc) = saver::modes_of(&p.name).map_or(("не змінює", "не змінює"), |m| (saver::windows_name(m.0), saver::windows_name(m.1)));
    let (back, light) = if p.name == config::SAVER { ("стримує від батареї", "30%") } else { ("не чіпає", "не змінює") };
    vec![
        ("Для чого", what.into()),
        ("Вентилятор", fan),
        ("Ядра", format!("до {}% частоти, {boost}", p.cpu_max)),
        ("Від батареї", dc.into()),
        ("На зарядці", ac.into()),
        ("Фонові програми", back.into()),
        ("Яскравість", light.into()),
    ]
}

fn tip(g: &config::GameReport) -> &'static str {
    let hot = g.throttle_secs as f64 / g.secs.max(1) as f64 >= 0.05;
    if hot && g.mode != "Гра" {
        "Чип помітно гальмував від нагріву. Може допомогти підставка під ноутбук або режим «Гра»: у ньому ядра холодніші."
    } else if hot {
        "Чип помітно гальмував від нагріву. Може допомогти підставка під ноутбук."
    } else if g.short_secs >= 60 {
        "Зарядка не встигала за грою, і батарея добирала енергію. Потужніша зарядка це прибирає."
    } else if g.util >= 90.0 {
        "Гра впиралась у відеоядро: кадрів додають більше ват відеоядру або нижчі налаштування графіки в грі."
    } else if g.util < 60.0 {
        "Відеоядро не було зайняте повністю: кадри, найімовірніше, тримав процесор або обмеження кадрів."
    } else {
        ""
    }
}

fn report(g: &config::GameReport) -> Report {
    let mut cells: Vec<(String, &str)> = Vec::new();
    if g.fps > 0.5 {
        cells.push((format!("{:.0}", g.fps), "кадрів/с"));
    }
    cells.push((format!("{} Вт", comma(g.pkg)), "чип"));
    cells.push((format!("{:.0} °C", g.temp_max), "найгарячіше"));
    cells.push((format!("{:.0}%", g.util), "відеоядро"));
    cells.push((format!("{} Вт", comma(g.gpu)), "відеоядро"));
    cells.push((format!("{} Вт", comma(g.cpu)), "ядра"));
    cells.push((if g.throttle_secs < 5 { "не було".into() } else { dur(g.throttle_secs) }, "гальмування"));
    if g.short_secs >= 30 {
        cells.push((dur(g.short_secs), "зарядки було мало"));
    }
    if g.unplugged_secs >= 30 {
        cells.push((dur(g.unplugged_secs), "без зарядки"));
    }
    Report {
        title: format!("{}, {}, режим «{}», {}", nice(&g.name), dur(g.secs), g.mode, g.ended),
        cells: cells.into_iter().map(|(a, b)| (a, b.to_string())).collect(),
        tip: tip(g).into(),
    }
}

impl App {
    fn label(&self, key: &str) -> String {
        // the report keeps the name as the game writes it
        let kept = self.cfg.last_game.as_ref().filter(|g| game_key(&g.name) == key);
        nice(kept.map_or(key, |g| g.name.as_str()))
    }

    fn game_view(&self, key: String) -> Game {
        Game { label: self.label(&key), level: self.fps_level(&key), key }
    }

    /// Short news and, apart from it, what is wrong right now.
    fn news(&mut self) -> (Option<String>, Option<String>) {
        if self.status != self.status_seen {
            self.status_seen = self.status.clone();
            self.status_since = Instant::now();
        }
        let bad = is_problem(&self.status);
        let long = if bad { 20 } else { 3 };
        if self.measure.is_none() && self.status_since.elapsed() > Duration::from_secs(long) {
            self.status.clear();
            self.status_seen.clear();
        }
        let now = (!self.status.is_empty()).then(|| self.status.trim_end_matches('.').to_string());
        let mode = self.cfg.profiles.get(self.cfg.active).map_or(0, |p| p.asus_mode);
        let stuck = if self.atk.is_none() {
            Some("Немає доступу до драйвера ASUS System Control Interface: режими вентилятора й ліміт батареї не працюють.".to_string())
        } else if self.drift > 15 {
            // normally put back within two seconds, see hold_fan_mode
            Some(format!("Ноутбук не приймає вентиляторний режим «{}» і лишається в «{}». Програма пробує далі.", fan_name(mode), fan_name(self.mode_raw.unwrap_or(0))))
        } else {
            None
        };
        if bad { (None, now) } else { (now, stuck) }
    }

    fn lid_note(&self) -> Option<(String, bool)> {
        if let Some(e) = self.lid_err {
            return Some((e.into(), true));
        }
        let open = self.lid_now == Some(lid::OPEN);
        let (t, bad) = match (self.cfg.lid_on, open) {
            (true, true) => ("Із закритою кришкою ноутбук гріється: не клади його увімкненим у сумку.", false),
            (true, false) => ("Зараз Windows не тримає це налаштування: із закритою кришкою ноутбук може заснути.", true),
            (false, true) => ("Windows уже налаштована не засинати із закритою кришкою (так було й без цього перемикача).", false),
            (false, false) if self.cfg.screen_off => ("Кришку не закривай: із закритою кришкою ноутбук засне.", false),
            _ => return None,
        };
        Some((t.into(), bad))
    }

    fn psr_lines(&self) -> Option<Vec<String>> {
        let on = self.psr_reg?;
        let mut out = Vec::new();
        if let Some(a) = self.cfg.psr_at_boot.filter(|a| *a != on) {
            out.push(format!("Зараз ще {}: зміна запрацює після перезапуску ноутбука.", if a { "увімкнено" } else { "вимкнено" }));
        }
        let [off, with] = &self.cfg.psr_stats;
        let w = |v: Option<f64>| v.map_or("мало даних".into(), |w| format!("{} Вт", comma(w)));
        for (t, s) in [("Увімкнено", with), ("Вимкнено", off)] {
            out.push(format!("{t}: з батареї {} ({} хв), чип {}", w(s.batt()), s.batt_n / 60, w(s.pkg())));
        }
        out.push("Менше ват означає довше від батареї. Порівнюй за схожої роботи.".into());
        Some(out)
    }

    pub fn view(&mut self) -> View {
        let (toast, problem) = self.news();
        let (ac, percent) = power_status();
        let c = &self.cfg;
        let r = self.calm;
        let forecast = self.forecast.get().filter(|_| !ac);
        let to_limit = match (self.stored, self.batt_w) {
            (Some(wh), Some(w)) if w < -0.3 && percent > 0 && percent <= 100 => {
                let full = wh / percent as f64 * 100.0;
                Some((c.battery_limit as f64 / 100.0 * full - wh) / -w * 60.0)
            }
            _ => None,
        };
        let saver = self.saver_mode();
        let mode = |i: usize| {
            let p = &c.profiles[i];
            let mut hint = String::new();
            if saver == Some(i) && self.saver_on() {
                let back = c.profiles.get(self.saver_back()).map(|p| p.name.as_str()).unwrap_or("");
                hint = format!("Натисни ще раз, щоб повернути «{back}».");
            }
            Mode {
                name: p.name.clone(),
                note: note(&p.name),
                battery: saver == Some(i) || p.name == "Тихий",
                about: about(p),
                hint,
                fan: p.asus_mode,
                boost: p.boost,
                cpu: p.cpu_max,
                cpu_top: cpu_top(&p.name),
                peak: p.peak_seen,
                fan_seen: p.fan_seen,
            }
        };
        let modes = (0..c.profiles.len()).map(mode).collect();

        let running = self.limited_game();
        let mut keys: Vec<String> = running.iter().cloned().collect();
        keys.extend(c.last_game.as_ref().map(|g| game_key(&g.name)));
        keys.extend(c.game_fps.keys().cloned());
        let mut seen = std::collections::HashSet::new();
        keys.retain(|k| seen.insert(k.clone()));
        keys.truncate(8);

        let key_light = display::key_light_auto();
        let mut set = Vec::new();
        for (o, yes) in [
            (Opt::BatteryGames, c.battery_games),
            (Opt::AutoGame, c.auto_game),
            (Opt::AutoSaver, c.auto_saver),
            (Opt::KeepAwake, c.keep_awake),
            (Opt::ScreenOff, c.screen_off),
            (Opt::Lid, c.lid_on),
            (Opt::KeyLight, key_light == Some(true)),
            (Opt::Sound, self.boost.is_some_and(|d| d > 0.0)),
            (Opt::Autostart, self.autostart),
            (Opt::ApplyOnStart, c.apply_on_start),
            (Opt::AutoUpdate, c.auto_update),
            (Opt::Psr, self.psr_reg == Some(true)),
        ] {
            on(&mut set, o, yes);
        }
        let st = self.updater.state();
        let update = match &st {
            update::State::Idle => "Оновлення ще не перевірялися.".to_string(),
            update::State::Checking => "Перевіряю оновлення…".into(),
            update::State::Latest => "Встановлено найновішу версію.".into(),
            update::State::Downloading => "Завантажую нову версію…".into(),
            update::State::Ready => "Нову версію встановлено, лишилося перезапустити програму.".into(),
            update::State::Failed(e) => format!("Не вдалося оновити: {e}."),
        };
        View {
            key_light: key_light.is_some(),
            ac,
            percent,
            left: forecast.map(|f| f.0),
            battery_w: if ac { self.batt_w } else { forecast.map(|f| f.1) },
            counting: !ac && self.batt.is_some() && forecast.is_none(),
            foot: self.foot_now,
            to_limit,
            limit: c.battery_limit,
            fan: self.fan,
            temp: r.temp_c,
            chip: r.pkg_w,
            cores: r.cpu_w,
            graphics: r.gpu_w,
            cpu: r.cpu_util,
            core_max: r.core_max,
            gpu: r.gpu_util,
            ram: (r.ram_used, r.ram_total),
            vram: r.gpu_mem,
            passive: r.passive,
            fps: self.fps_now,
            playing: self.run.is_some(),
            neck: self.neck_now.clone(),
            chip_hist: self.hist.iter().map(|r| r.pkg_w as f32).collect(),
            temp_hist: self.hist.iter().map(|r| r.temp_c as f32).collect(),
            scale: self.scale(),
            hold: CHIP_LIMIT_W,
            modes,
            active: c.active,
            game: running.map(|k| self.game_view(k)),
            games: keys.into_iter().map(|k| self.game_view(k)).collect(),
            extra: c.game_exes.clone(),
            on: set,
            game_mode: c.profiles.get(self.game_mode()).map(|p| p.name.clone()).unwrap_or_default(),
            lid_note: self.lid_note(),
            boost_db: self.boost,
            psr: self.psr_lines(),
            update,
            update_ready: st == update::State::Ready,
            updating: self.updater.busy(),
            report: c.last_game.as_ref().map(report),
            theme: c.palette.min(theme::COUNT - 1),
            shape: c.shape.min(2),
            toast,
            problem,
        }
    }

    pub fn act(&mut self, a: Act, ctx: &egui::Context) {
        match a {
            Act::Mode(i) => return self.pick(i),
            Act::Limit(v) => {
                self.cfg.battery_limit = v;
                self.apply_battery();
                self.status = format!("Заряджати до {v}%.");
            }
            Act::Set(o, yes) => return self.set(o, yes),
            Act::Fps(k, l) => return self.set_game_fps(k, l),
            Act::AddGame(t) => {
                for g in games::parse_list(&t) {
                    if !self.cfg.game_exes.contains(&g) {
                        self.cfg.game_exes.push(g);
                    }
                }
                self.share_games();
            }
            Act::DropGame(g) => {
                self.cfg.game_exes.retain(|x| *x != g);
                self.share_games();
            }
            Act::Theme(i) => {
                self.cfg.palette = i;
                self.status = format!("Тема «{}».", theme::name(i));
            }
            Act::Shape(s) => self.cfg.shape = s,
            Act::Update => return self.updater.check(false),
            Act::Restart => return self.restart(ctx),
            Act::Tune(i, fan, boost, cpu) => {
                let Some(p) = self.cfg.profiles.get_mut(i) else { return };
                if p.asus_mode != fan {
                    p.fan_seen = 0;
                }
                (p.asus_mode, p.boost, p.cpu_max) = (fan, boost, cpu);
                self.apply(self.cfg.active);
            }
            Act::ForgetPeaks => {
                for p in self.cfg.profiles.iter_mut() {
                    (p.peak_seen, p.fan_seen, p.limit_peak, p.limit_long) = (0.0, 0, None, None);
                }
                self.status = "Побачені вати й оберти забуто.".into();
            }
            Act::PsrReset => self.cfg.psr_stats = Default::default(),
            Act::Hide => {
                if self.tray.is_some() {
                    self.hide(ctx);
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                return;
            }
        }
        config::save(&self.cfg);
    }

    fn share_games(&mut self) {
        if let Ok(mut e) = self.games.extra.lock() {
            *e = self.cfg.game_exes.clone();
        }
        self.status = "Список ігор збережено.".into();
    }

    fn set(&mut self, o: Opt, yes: bool) {
        match o {
            Opt::BatteryGames => {
                self.cfg.battery_games = yes;
                self.set_battery_games();
            }
            Opt::AutoGame => {
                self.cfg.auto_game = yes;
                if !yes {
                    self.game = None;
                    self.before_game = None;
                }
            }
            Opt::AutoSaver => self.cfg.auto_saver = yes,
            Opt::KeepAwake | Opt::ScreenOff => {
                // only one of the two
                self.cfg.keep_awake = yes && o == Opt::KeepAwake;
                self.cfg.screen_off = yes && o == Opt::ScreenOff;
                keep_awake(yes);
            }
            Opt::Lid => self.set_lid(yes),
            Opt::KeyLight => {
                display::set_key_light_auto(yes);
                self.status = "Підтвердь зміну у вікні Windows.".into();
            }
            Opt::Sound => {
                if sound::set_boost(yes) {
                    self.status = if yes { "Підсилення звуку увімкнено.".into() } else { "Підсилення звуку вимкнено.".into() };
                } else {
                    self.status = "Не вдалося перемкнути підсилення: немає програми ASUS.".into();
                }
            }
            Opt::Autostart => {
                let ok = autostart::set(yes);
                self.autostart = autostart::enabled();
                if !ok {
                    self.status = "Не вдалося змінити автозапуск.".into();
                }
            }
            Opt::ApplyOnStart => self.cfg.apply_on_start = yes,
            Opt::AutoUpdate => self.cfg.auto_update = yes,
            Opt::Psr => {
                self.status = if display::set_psr(yes) {
                    "Запрацює після перезапуску ноутбука.".into()
                } else {
                    "Не вдалося змінити: потрібен дозвіл адміністратора.".into()
                };
                self.psr_reg = display::psr_enabled();
            }
        }
        config::save(&self.cfg);
    }
}
