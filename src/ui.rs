//! The window: draws a `View`, gives back what was clicked. Nothing about Windows or the laptop
//! here, so it can be started and looked at on any system.
use crate::theme::{self, CPU, DIM, GPU, HOT, INK, KNOB, Pal, REST, WARN, bold, font, mix};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

#[derive(Clone, Default)]
pub struct Mode {
    pub name: String,
    pub note: &'static str,
    /// drawn on the battery half
    pub battery: bool,
    /// the same rows for every mode: what, and its value
    pub about: Vec<(&'static str, String)>,
    /// a line under them, only when there is something to add
    pub hint: String,
    pub fan: u32,
    pub boost: u32,
    pub cpu: u32,
    pub cpu_top: u32,
    pub peak: f64,
    /// highest fan speed seen, rounds per minute
    pub fan_seen: u32,
}

#[derive(Clone, Default)]
pub struct Game {
    pub key: String,
    pub label: String,
    /// 0 up to 60 frames, 1 up to 40, 2 up to 30
    pub level: i32,
}

#[derive(Clone, Default)]
pub struct Report {
    pub title: String,
    pub cells: Vec<(String, String)>,
    pub tip: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Opt {
    BatteryGames,
    AutoGame,
    AutoSaver,
    KeepAwake,
    ScreenOff,
    Lid,
    KeyLight,
    Sound,
    Autostart,
    ApplyOnStart,
    AutoUpdate,
    Psr,
}

#[derive(Clone, Default)]
pub struct View {
    /// the laptop lets us change when the keyboard light goes off
    pub key_light: bool,
    pub ac: bool,
    pub percent: u8,
    /// hours left on battery
    pub left: Option<f64>,
    /// watts out of the battery, negative while it charges
    pub battery_w: Option<f64>,
    /// the time left is not known yet, but will be in some seconds
    pub counting: bool,
    /// fan, temperature and watts for the bottom row, already rounded
    pub foot: [f64; 3],
    /// minutes until the charge limit
    pub to_limit: Option<f64>,
    pub limit: u32,
    pub fan: Option<u32>,
    pub temp: f64,
    pub chip: f64,
    pub cores: f64,
    pub graphics: f64,
    pub cpu: f64,
    pub core_max: f64,
    pub gpu: f64,
    pub ram: (f64, f64),
    pub vram: f64,
    /// speed the chip is held to by heat, percent
    pub passive: f64,
    pub fps: Option<f64>,
    pub playing: bool,
    /// what holds the frames back: short answer and why
    pub neck: Option<(String, String)>,
    pub chip_hist: Vec<f32>,
    pub temp_hist: Vec<f32>,
    /// watts at the right end of the power bar, and what the chip can hold for long
    pub scale: f64,
    pub hold: f64,
    pub modes: Vec<Mode>,
    pub active: usize,
    pub game: Option<Game>,
    pub games: Vec<Game>,
    pub extra: Vec<String>,
    pub on: Vec<Opt>,
    pub game_mode: String,
    pub lid_note: Option<(String, bool)>,
    /// speaker boost, dB; None when there is no Dolby
    pub boost_db: Option<f32>,
    pub psr: Option<Vec<String>>,
    pub update: String,
    pub update_ready: bool,
    pub updating: bool,
    pub report: Option<Report>,
    pub theme: usize,
    pub shape: u8,
    /// short news for the title bar
    pub toast: Option<String>,
    /// something is wrong: a line of its own above the footer
    pub problem: Option<String>,
}

impl View {
    fn is(&self, o: Opt) -> bool {
        self.on.contains(&o)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    Mode(usize),
    Limit(u32),
    Set(Opt, bool),
    Fps(String, i32),
    AddGame(String),
    DropGame(String),
    Theme(usize),
    Shape(u8),
    Update,
    Restart,
    /// mode, fan, boost, highest core clock
    Tune(usize, u32, u32, u32),
    ForgetPeaks,
    PsrReset,
    Hide,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Main,
    Stats,
    Settings,
}

/// Sections of the settings, each on a screen of its own.
#[derive(Clone, Copy, PartialEq, Hash, Debug)]
pub enum Sec {
    Battery,
    Games,
    Modes,
    /// one mode, from the list in `Modes`
    Mode(usize),
    Sleep,
    Sound,
    Look,
    App,
}

/// What the window remembers between frames; mostly positions of moving things.
pub struct Ui2 {
    pub page: Page,
    drawn: Page,
    slide: f32,
    pal: Option<Pal>,
    pal_to: Option<Pal>,
    lit: f32,
    sel: Vec<f32>,
    from: Vec<Vec2>,
    chip: f32,
    rpm: f32,
    say: f32,
    said: String,
    turn: f32,
    wave: f32,
    limit_drag: Option<u32>,
    tune_drag: Option<(usize, u32)>,
    new_game: String,
    /// open section of the settings; None is the list of them
    pub sec: Option<Sec>,
    /// a new screen of the settings comes in: how far, and from which side
    enter: f32,
    side: f32,
    moved: f64,
    news: bool,
    pub scroll: Option<f32>,
}

const BAR: f32 = 40.0;

fn rad(r: f32) -> CornerRadius {
    CornerRadius::same(r as u8)
}

fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

/// Ease out: quick start, soft end.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn num(x: f64) -> String {
    format!("{x:.1}").replace('.', ",")
}

fn hours(h: f64) -> String {
    let m = (h.max(0.0) * 60.0).round() as u64;
    format!("{}:{:02}", m / 60, m % 60)
}

/// Text on one line, cut with … when it does not fit.
fn line(p: &Painter, at: Pos2, al: Align2, s: &str, f: FontId, c: Color32, w: f32) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(s.into(), f, c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(10.0));
    let g = p.layout_job(job);
    let r = al.anchor_size(at, g.size());
    p.galley(r.min, g, c);
    r
}

/// The biggest font of `f`'s family, not above its size, in which `s` fits `w`.
fn fit(p: &Painter, s: &str, f: FontId, w: f32) -> FontId {
    let have = p.layout_no_wrap(s.into(), f.clone(), INK).size().x;
    if have <= w { f } else { FontId::new((f.size * w / have).max(9.0), f.family) }
}

fn named(r: Response, name: &str) -> Response {
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// How much the pointer rests on it (0..1) and a slight shrink while it is pressed.
fn feel(ui: &Ui, r: &Response) -> (f32, f32) {
    let h = ui.ctx().animate_bool_with_time(r.id.with("h"), r.hovered(), 0.12);
    let d = ui.ctx().animate_bool_with_time(r.id.with("d"), r.is_pointer_button_down_on(), 0.09);
    (h, d)
}

fn focus_ring(ui: &Ui, r: &Response, rect: Rect, radius: f32, c: Color32) {
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), rad(radius + 2.0), Stroke::new(2.0, c), StrokeKind::Outside);
    }
}

/// The one look of all buttons: filled, label in the middle.
fn button(ui: &mut Ui, rect: Rect, id: Id, pal: &Pal, text: &str, on: bool, size: f32) -> Response {
    let r = named(ui.interact(rect, id, Sense::click()), text);
    let (h, d) = feel(ui, &r);
    let t = ui.ctx().animate_bool_with_time(id.with("on"), on, 0.18);
    let q = rect.shrink(d * 1.5);
    let bg = mix(mix(pal.btn(), pal.hover(), h), pal.accent(), t);
    ui.painter().rect_filled(q, rad(14.0), bg);
    let f = fit(ui.painter(), text, font(size), q.width() - 12.0);
    ui.painter().text(q.center(), Align2::CENTER_CENTER, text, f, mix(INK, pal.night(), t));
    focus_ring(ui, &r, q, 14.0, pal.accent());
    r
}

/// Buttons of the same width in one row.
fn row_of(ui: &mut Ui, pal: &Pal, id: &str, items: &[(&str, bool)], h: f32) -> Option<usize> {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let n = items.len() as f32;
    let bw = (w - 8.0 * (n - 1.0)) / n;
    let mut hit = None;
    for (i, (t, on)) in items.iter().enumerate() {
        let q = Rect::from_min_size(rect.min + vec2(i as f32 * (bw + 8.0), 0.0), vec2(bw, h));
        if button(ui, q, ui.scope_id().with((id, i)), pal, t, *on, 15.0).clicked() {
            hit = Some(i);
        }
    }
    hit
}

/// A choice of a few in one frame, like 60 | 40 | 30.
fn segments(ui: &mut Ui, rect: Rect, id: Id, pal: &Pal, items: &[&str], now: usize, size: f32) -> Option<usize> {
    ui.painter().rect_filled(rect, rad(13.0), pal.track());
    let inner = rect.shrink(3.0);
    let w = inner.width() / items.len() as f32;
    let x = ui.ctx().animate_value_with_time(id.with("x"), now as f32, 0.16);
    let knob = Rect::from_min_size(inner.min + vec2(x * w, 0.0), vec2(w, inner.height()));
    ui.painter().rect_filled(knob, rad(10.0), pal.accent());
    let mut hit = None;
    for (i, t) in items.iter().enumerate() {
        let q = Rect::from_min_size(inner.min + vec2(i as f32 * w, 0.0), vec2(w, inner.height()));
        let r = named(ui.interact(q, id.with(i), Sense::click()), t);
        let near = 1.0 - (x - i as f32).abs().min(1.0);
        if r.hovered() && i != now {
            ui.painter().rect_filled(q, rad(10.0), alpha(INK, 0.07));
        }
        let f = fit(ui.painter(), t, font(size), w - 6.0);
        ui.painter().text(q.center(), Align2::CENTER_CENTER, *t, f, mix(INK, pal.night(), near));
        focus_ring(ui, &r, q, 10.0, pal.accent());
        if r.clicked() && i != now {
            hit = Some(i);
        }
    }
    hit
}

fn head(ui: &mut Ui, text: &str) {
    ui.add_space(30.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    line(ui.painter(), r.left_center(), Align2::LEFT_CENTER, text, bold(19.0), INK, r.width());
    ui.add_space(4.0);
}

fn para(ui: &mut Ui, text: &str, size: f32, c: Color32) {
    let g = ui.painter().layout(text.into(), font(size), c, ui.available_width());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, c);
}

/// A line with a switch; the whole line can be clicked. Some(new value) after a click.
fn switch(ui: &mut Ui, pal: &Pal, title: &str, note: &str, on: bool) -> Option<bool> {
    let w = ui.available_width();
    let tw = w - 72.0;
    let a = ui.painter().layout(title.into(), font(16.0), INK, tw);
    let b = (!note.is_empty()).then(|| ui.painter().layout(note.into(), font(14.0), DIM, tw));
    let th = a.size().y + b.as_ref().map_or(0.0, |b| b.size().y + 2.0);
    let (rect, r) = ui.allocate_exact_size(vec2(w, (th + 20.0).max(56.0)), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, title));
    let r = r.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let y = rect.center().y - th / 2.0;
    let ah = a.size().y;
    p.galley(pos2(rect.left(), y), a, INK);
    if let Some(b) = b {
        p.galley(pos2(rect.left(), y + ah + 2.0), b, DIM);
    }
    p.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, pal.line()));
    let t = ease(ui.ctx().animate_bool_with_time(r.id.with("t"), on, 0.2));
    let s = Rect::from_center_size(pos2(rect.right() - 27.0, rect.center().y), vec2(54.0, 32.0));
    p.rect_filled(s, rad(16.0), mix(pal.switch(), pal.accent(), t));
    let squash = if r.is_pointer_button_down_on() { 4.0 } else { 0.0 };
    let k = Rect::from_center_size(pos2(s.left() + 16.0 + 22.0 * t + squash * (0.5 - t), s.center().y), vec2(24.0 + squash, 24.0));
    p.rect_filled(k, rad(12.0), mix(KNOB, pal.night(), t));
    focus_ring(ui, &r, s, 16.0, pal.accent());
    r.clicked().then_some(!on)
}

/// A slider in whole numbers. Gives the value while dragging and whether it was let go.
fn slider(ui: &mut Ui, rect: Rect, id: Id, pal: &Pal, name: &str, v: u32, lo: u32, hi: u32) -> (u32, bool, bool) {
    let r = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    r.widget_info(|| egui::WidgetInfo::slider(true, v as f64, name));
    let x0 = rect.left() + 13.0;
    let w = rect.width() - 26.0;
    let mut out = v;
    if r.is_pointer_button_down_on() || r.dragged() || r.clicked() {
        if let Some(p) = r.interact_pointer_pos() {
            out = (lo as f32 + ((p.x - x0) / w).clamp(0.0, 1.0) * (hi - lo) as f32).round() as u32;
        }
    }
    let mut key = false;
    if r.has_focus() {
        let d = ui.input(|i| i.key_pressed(egui::Key::ArrowRight) as i32 - i.key_pressed(egui::Key::ArrowLeft) as i32);
        if d != 0 {
            out = (v as i32 + d).clamp(lo as i32, hi as i32) as u32;
            key = true;
        }
    }
    let t = (out.clamp(lo, hi) - lo) as f32 / (hi - lo).max(1) as f32;
    let y = rect.center().y;
    let p = ui.painter();
    let full = Rect::from_min_max(pos2(rect.left(), y - 6.0), pos2(rect.right(), y + 6.0));
    p.rect_filled(full, rad(6.0), pal.switch());
    p.rect_filled(full.with_max_x(x0 + w * t), rad(6.0), pal.accent());
    let (h, _) = feel(ui, &r);
    p.circle_filled(pos2(x0 + w * t, y), 12.0 + h, Color32::WHITE);
    focus_ring(ui, &r, full, 6.0, pal.accent());
    (out, r.is_pointer_button_down_on() || r.dragged(), r.drag_stopped() || r.clicked() || key)
}

/// Filled part of a rounded bar.
fn bar(p: &Painter, rect: Rect, t: f32, back: Color32, front: Color32) {
    let r = rect.height() / 2.0;
    p.rect_filled(rect, rad(r), back);
    let w = rect.width() * t.clamp(0.0, 1.0);
    if w > 0.5 {
        p.with_clip_rect(rect.with_max_x(rect.left() + w).intersect(p.clip_rect()))
            .rect_filled(rect.with_max_x(rect.left() + w.max(rect.height())), rad(r), front);
    }
}

/// A line with a soft fill over the last two minutes; the newest value is on the right.
fn chart(ui: &mut Ui, pal: &Pal, h: f32, v: &[f32], lo: f32, hi: f32, mark: Option<(f32, &str)>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, rad(14.0), pal.track());
    let q = rect.shrink2(vec2(0.0, 10.0));
    let y = |x: f32| q.bottom() - ((x - lo) / (hi - lo)).clamp(0.0, 1.0) * q.height();
    if let Some((m, t)) = mark {
        p.extend(Shape::dashed_line(&[pos2(rect.left(), y(m)), pos2(rect.right(), y(m))], Stroke::new(1.0, pal.edge()), 5.0, 5.0));
        p.text(pos2(rect.left() + 12.0, y(m) - 3.0), Align2::LEFT_BOTTOM, t, font(13.0), DIM);
    }
    if v.len() < 2 {
        return;
    }
    let step = rect.width() / 119.0;
    let pts: Vec<Pos2> = v.iter().rev().take(120).enumerate().map(|(i, x)| pos2(rect.right() - i as f32 * step, y(*x))).collect();
    let mut m = Mesh::default();
    let c = alpha(pal.accent(), 0.2);
    for (i, a) in pts.iter().enumerate() {
        m.colored_vertex(*a, c);
        m.colored_vertex(pos2(a.x, rect.bottom() - 1.0), alpha(pal.accent(), 0.05));
        if i > 0 {
            let k = 2 * i as u32;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    let p = p.with_clip_rect(rect.shrink(1.0).intersect(p.clip_rect()));
    p.add(Shape::mesh(m));
    p.add(Shape::line(pts, Stroke::new(2.5, pal.accent())));
}

fn fan_icon(p: &Painter, c: Pos2, r: f32, turn: f32, col: Color32) {
    for k in 0..5 {
        let (s, co) = (turn + k as f32 * std::f32::consts::TAU / 5.0).sin_cos();
        // a blade: a round petal leaning to one side
        let pts: Vec<Pos2> = [(0.0, -0.12), (-0.24, -0.38), (-0.27, -0.66), (-0.14, -0.88), (0.08, -0.95), (0.28, -0.84), (0.35, -0.62), (0.26, -0.34)]
            .iter()
            .map(|(x, y)| c + vec2(x * co - y * s, x * s + y * co) * r)
            .collect();
        p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    }
    p.circle_filled(c, r * 0.2, col);
}

fn chevron(p: &Painter, c: Pos2, down: bool, col: Color32) {
    let pts = if down { [vec2(-6.0, -3.0), vec2(0.0, 3.0), vec2(6.0, -3.0)] } else { [vec2(3.0, -6.0), vec2(-3.0, 0.0), vec2(3.0, 6.0)] };
    p.add(Shape::line(pts.iter().map(|d| c + *d).collect(), Stroke::new(2.2, col)));
}

impl Ui2 {
    pub fn new() -> Self {
        Ui2 {
            page: Page::Main, drawn: Page::Stats, slide: 0.0, pal: None, pal_to: None, lit: -1.0, sel: vec![], from: vec![],
            chip: 0.0, rpm: 0.0, say: 0.0, said: String::new(), turn: 0.0, wave: 0.0, limit_drag: None,
            tune_drag: None, new_game: String::new(), sec: None, enter: 1.0, side: 1.0, moved: -10.0, news: false, scroll: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, v: &View) -> Vec<Act> {
        let mut out = Vec::new();
        let pal = self.animate(ui.ctx(), v);
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, pal.night());
        self.title(ui, all.with_max_y(all.top() + BAR), v, &pal, &mut out);
        let body = all.with_min_y(all.top() + BAR);
        if self.slide < 1.0 {
            // under a page that slides over it, but not to be clicked through it
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("main"));
            c.set_clip_rect(body);
            if self.page != Page::Main {
                c.disable();
                c.set_opacity(1.0);
            }
            self.main(&mut c, body, v, &pal, &mut out);
        }
        if self.slide > 0.0 {
            let k = if self.page == Page::Main { self.slide } else { ease(self.slide) };
            let off = if self.drawn == Page::Stats { vec2(0.0, body.height() * (1.0 - k)) } else { vec2(body.width() * (1.0 - k), 0.0) };
            let at = body.translate(off);
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(at).id_salt("page"));
            c.set_clip_rect(body);
            c.interact(body, c.scope_id().with("cover"), Sense::click_and_drag());
            c.painter().rect_filled(at, 0.0, pal.night());
            self.page(&mut c, at, v, &pal, &mut out);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape) || i.pointer.button_clicked(egui::PointerButton::Extra1)) {
            self.back();
        }
        edges(ui, all);
        out
    }

    fn open(&mut self, sec: Option<Sec>, side: f32) {
        (self.sec, self.enter, self.side) = (sec, 0.0, side);
    }

    /// One screen back: a mode, the section, the settings, the main screen.
    fn back(&mut self) {
        match (self.page, self.sec) {
            (Page::Settings, Some(Sec::Mode(_))) => self.open(Some(Sec::Modes), -1.0),
            (Page::Settings, Some(_)) => self.open(None, -1.0),
            _ => self.page = Page::Main,
        }
    }

    /// Move everything that moves by one frame, and ask for the next frame only while needed.
    fn animate(&mut self, ctx: &egui::Context, v: &View) -> Pal {
        let (dt, now, moved, focus) = ctx.input(|i| (i.stable_dt.min(0.05), i.time, i.pointer.delta() != Vec2::ZERO || i.pointer.any_down(), i.focused));
        let moving = std::cell::Cell::new(false);
        let go = |x: &mut f32, to: f32, tau: f32, near: f32| {
            *x += (to - *x) * (1.0 - (-dt / tau).exp());
            if (*x - to).abs() < near { *x = to } else { moving.set(true) }
        };
        if self.lit < 0.0 {
            self.lit = v.ac as u8 as f32;
            (self.chip, self.rpm) = (v.chip as f32, v.fan.unwrap_or(0) as f32);
        }
        go(&mut self.lit, v.ac as u8 as f32, 0.17, 0.002);
        let mut busy = false;
        let n = v.modes.len();
        self.sel.resize(n, 0.0);
        self.from.resize(n, vec2(0.5, 0.5));
        for (i, s) in self.sel.iter_mut().enumerate() {
            let to = (i == v.active) as u8 as f32;
            let d = dt / 0.3;
            let n = if to > *s { (*s + d).min(to) } else { (*s - d).max(to) };
            busy |= n != *s || n != to;
            *s = n;
        }
        // sensors change all the time: nobody looks at a window without focus, so no smooth change
        // there, otherwise every new number costs the graphics a second of drawing at full speed
        if focus && now - self.moved < 30.0 {
            go(&mut self.chip, v.chip as f32, 0.25, 0.05);
        } else {
            self.chip = v.chip as f32;
        }
        // only how fast the fan turns; the next frame of the fan moves it on
        let rpm = v.fan.unwrap_or(0) as f32;
        self.rpm += (rpm - self.rpm) * if focus { 1.0 - (-dt / 0.4).exp() } else { 1.0 };
        let news = v.toast.is_some();
        if let Some(t) = &v.toast {
            self.said.clone_from(t);
        }
        go(&mut self.say, news as u8 as f32, 0.09, 0.005);
        self.news = news;
        // pages
        let to = (self.page != Page::Main) as u8 as f32;
        if self.page != Page::Main && self.drawn != self.page && self.slide <= 0.0 {
            self.drawn = self.page;
        }
        let s = if to > self.slide { (self.slide + dt / 0.32).min(to) } else { (self.slide - dt / 0.2).max(to) };
        busy |= s != to;
        self.slide = s;
        if self.enter < 1.0 {
            self.enter = (self.enter + dt / 0.22).min(1.0);
            busy = true;
        }
        // colours
        let want = Pal::new(v.theme, v.ac);
        let mut pal = self.pal.unwrap_or(want);
        busy |= !pal.step(&want, 1.0 - (-dt / 0.12).exp());
        if self.pal_to != Some(want) {
            self.pal_to = Some(want);
            theme::visuals(ctx, &want);
        }
        self.pal = Some(pal);
        // the fan and the waves go on for ever, so they only move while someone looks:
        // on battery every frame costs energy
        if moved {
            self.moved = now;
        }
        let watch = focus && now - self.moved < if v.ac { 10.0 } else { 5.0 };
        if watch {
            self.turn = (self.turn + self.rpm / 60.0 * dt * 0.45) % std::f32::consts::TAU;
            self.wave = (self.wave + dt / 7.0) % 1.0;
        }
        if busy || moving.get() {
            ctx.request_repaint();
        } else if watch && (self.rpm > 0.0 || v.shape == 1) {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
        pal
    }

    fn title(&mut self, ui: &mut Ui, rect: Rect, v: &View, pal: &Pal, out: &mut Vec<Act>) {
        let r = ui.interact(rect, Id::unique("title"), Sense::click_and_drag());
        if r.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if r.double_clicked() {
            let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        let p = ui.painter().with_clip_rect(rect);
        let (x, y, w) = (rect.left() + 16.0, rect.center().y, rect.width() - 16.0 - 100.0);
        let s = self.say;
        if s < 1.0 {
            line(&p, pos2(x, y - 26.0 * s), Align2::LEFT_CENTER, "Zenbook Control", font(14.0), alpha(DIM, 1.0 - s), w);
        }
        if s > 0.0 {
            let y = y + if self.news { 26.0 * (1.0 - s) } else { 0.0 };
            line(&p, pos2(x, y), Align2::LEFT_CENTER, &self.said, font(14.0), alpha(INK, s), w);
        }
        if let (Some(t), true) = (&v.toast, r.hovered()) {
            r.on_hover_text(t);
        }
        for (i, name) in ["Згорнути", "Закрити, програма лишиться біля годинника"].iter().enumerate() {
            let q = Rect::from_min_size(pos2(rect.right() - 96.0 + 48.0 * i as f32, rect.top()), vec2(48.0, BAR));
            let r = ui.interact(q, Id::unique(("win", i)), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *name));
            let (h, _) = feel(ui, &r);
            let hot = if i == 1 { Color32::from_rgb(200, 55, 31) } else { pal.btn() };
            let p = ui.painter();
            p.rect_filled(q, 0.0, alpha(hot, h));
            let (c, st) = (q.center(), Stroke::new(1.4, mix(DIM, Color32::WHITE, h)));
            if i == 0 {
                p.line_segment([c - vec2(6.0, 0.0), c + vec2(6.0, 0.0)], st);
            } else {
                p.line_segment([c - vec2(5.0, 5.0), c + vec2(5.0, 5.0)], st);
                p.line_segment([c - vec2(5.0, -5.0), c + vec2(5.0, -5.0)], st);
            }
            if r.clicked() {
                if i == 0 {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                } else {
                    out.push(Act::Hide);
                }
            }
        }
    }

    fn main(&mut self, ui: &mut Ui, body: Rect, v: &View, pal: &Pal, out: &mut Vec<Act>) {
        let small = body.width() < 480.0;
        let fh = if small { 64.0 } else { 74.0 };
        let mut area = body.with_max_y(body.bottom() - fh);
        if let Some(t) = &v.problem {
            // takes its own place, so nothing is covered
            let g = ui.painter().layout(t.clone(), font(14.0), WARN, body.width() - 48.0);
            let top = area.bottom() - g.size().y - 20.0;
            ui.painter().galley(pos2(body.left() + 24.0, top + 14.0), g, WARN);
            area.max.y = top;
        }
        let cards = v.shape == 2;
        let gap = if cards { 10.0 } else { 0.0 };
        if cards {
            area = area.shrink(10.0);
        }
        let h = area.height() - gap;
        let (wb, wm) = (1.0 + 1.35 * (1.0 - self.lit), 1.0 + 1.35 * self.lit);
        let hb = h * wb / (wb + wm);
        let top = area.with_max_y(area.top() + hb);
        let bottom = area.with_min_y(area.top() + hb + gap);
        self.half(ui, top, h, false, v, pal, out);
        self.half(ui, bottom, h, true, v, pal, out);
        self.footer(ui, body.with_min_y(body.bottom() - fh), v, pal, small);
    }

    fn half(&mut self, ui: &mut Ui, rect: Rect, both: f32, mains: bool, v: &View, pal: &Pal, out: &mut Vec<Act>) {
        let [on, ink_on, bar_c, off, ink_off] = pal.half(mains);
        let t = if mains { self.lit } else { 1.0 - self.lit };
        let (bg, ink) = (mix(off, on, t), mix(ink_off, ink_on, t));
        let round = if v.shape == 2 { 26.0 } else { 0.0 };
        let clip = rect.intersect(ui.clip_rect());
        let p = ui.painter().with_clip_rect(clip);
        p.rect_filled(rect, rad(round), bg);
        let percent = v.percent.min(100) as f32 / 100.0;
        if v.shape == 1 && t > 0.0 {
            // the field itself is the battery, filled as high as the charge
            let y = rect.bottom() - rect.height() * percent * ease(t);
            let mut m = Mesh::default();
            let c = alpha(bar_c, t);
            for i in 0..=48 {
                let x = rect.left() + rect.width() * i as f32 / 48.0;
                let k = std::f32::consts::TAU;
                let d = ((i as f32 / 24.0 + self.wave * 2.0) * k).sin() * 4.0 + ((i as f32 / 16.0 - self.wave * 3.0) * k).sin() * 2.0;
                m.colored_vertex(pos2(x, y + d), c);
                m.colored_vertex(pos2(x, rect.bottom()), c);
                if i > 0 {
                    let n = 2 * i as u32;
                    m.add_triangle(n - 2, n - 1, n);
                    m.add_triangle(n - 1, n, n + 1);
                }
            }
            p.add(Shape::mesh(m));
        }
        let pad = vec2((rect.width() * 0.054).clamp(18.0, 36.0), (both * 0.036).clamp(14.0, 28.0));
        let q = rect.shrink2(pad);
        let titled = p.text(q.left_top(), Align2::LEFT_TOP, if mains { "Від мережі" } else { "Від батареї" }, bold(21.0), ink);
        let state = match (mains, v.ac) {
            (true, true) | (false, false) => format!("працює зараз{}", if mains { String::new() } else { format!(" · {}%", v.percent) }),
            (false, true) => "зарядку під'єднано".into(),
            (true, false) => "зарядку від'єднано".into(),
        };
        line(&p, pos2(q.right(), titled.bottom() - 3.0), Align2::RIGHT_BOTTOM, &state, font(15.0), ink, q.width() - titled.width() - 12.0);

        // the buttons stay at the bottom of the half
        let resting = both / 3.35;
        let notes = q.width() >= 420.0 && resting > pad.y * 2.0 + 27.0 + 12.0 + 74.0;
        let mh = if notes { 76.0 } else { 60.0f32.min(resting - pad.y * 2.0 - 27.0 - 8.0).max(40.0) };
        let mut list: Vec<usize> = (0..v.modes.len()).filter(|i| v.modes[*i].battery != mains).collect();
        if !mains {
            // the energy-saving mode is the last in the settings, but the first choice here
            list.reverse();
        }
        let n = list.len().max(1) as f32;
        let gap = if notes { 12.0 } else { 8.0 };
        let mw = (q.width() - gap * (n - 1.0)) / n;
        let my = q.bottom() - mh;

        if t > 0.02 {
            let hp = p.with_clip_rect(clip.with_max_y(my.min(clip.bottom())));
            let hp = { let mut x = hp; x.set_opacity(((t - 0.35) / 0.65).clamp(0.0, 1.0) * ui.opacity()); x };
            // sized for the finished layout, so nothing grows while the halves move
            let room = both * 2.35 / 3.35 - pad.y * 2.0 - 27.0 - mh - 14.0;
            let liquid = v.shape == 1;
            let big = (room - 34.0 - if liquid { 0.0 } else { 40.0 }).clamp(44.0, 124.0) * 0.98;
            let (head, sub) = if mains { mains_text(v) } else { battery_text(v) };
            let y = titled.bottom() + (room * 0.03).clamp(0.0, 14.0) + 18.0 * (1.0 - ease(t));
            let f = fit(&hp, &head, bold(big), q.width());
            let r = hp.text(pos2(q.left() - big * 0.02, y - big * 0.06), Align2::LEFT_TOP, head, f, ink);
            let s = line(&hp, pos2(q.left(), r.bottom() - big * 0.03), Align2::LEFT_TOP, &sub, fit(&hp, &sub, font(18.0), q.width()), ink, q.width());
            if !liquid {
                let c = Rect::from_min_size(pos2(q.left(), s.bottom() + 12.0), vec2(q.width(), 20.0));
                hp.rect_filled(c, rad(10.0), bar_c);
                if mains && (v.percent as u32) < v.limit {
                    // how far it will charge, still and quiet
                    bar(&hp, c, v.limit as f32 / 100.0, Color32::TRANSPARENT, mix(bar_c, ink_on, 0.3));
                }
                bar(&hp, c, percent, Color32::TRANSPARENT, ink);
            }
        }
        for (k, &i) in list.iter().enumerate() {
            let m = &v.modes[i];
            let b = Rect::from_min_size(pos2(q.left() + k as f32 * (mw + gap), my), vec2(mw, mh));
            let r = named(ui.interact(b.intersect(clip), Id::unique(("mode", i)), Sense::click()), &m.name);
            let (h, d) = feel(ui, &r);
            let b = b.shrink(d * 2.0);
            let s = ease(self.sel[i]);
            p.rect_filled(b, rad(18.0), alpha(ink, 0.11 + 0.08 * h));
            if s > 0.0 {
                // grows from the place of the click
                let c = b.min + self.from[i] * b.size();
                let g = Rect::from_min_max(c + (b.min - c) * s, c + (b.max - c) * s);
                p.rect_filled(g, rad(18.0), alpha(ink, s.min(1.0)));
            }
            let c = mix(ink, bg, s);
            let f = fit(&p, &m.name, bold(if notes { 17.0 } else { 16.0 }), mw - 14.0);
            if notes {
                p.text(b.center() - vec2(0.0, 1.0), Align2::CENTER_BOTTOM, &m.name, f, c);
                line(&p, b.center() + vec2(0.0, 3.0), Align2::CENTER_TOP, m.note, fit(&p, m.note, font(14.0), mw - 12.0), c, mw - 8.0);
            } else {
                p.text(b.center(), Align2::CENTER_CENTER, &m.name, f, c);
            }
            focus_ring(ui, &r, b, 18.0, ink);
            if r.clicked() {
                self.from[i] = r.interact_pointer_pos().map_or(vec2(0.5, 0.5), |c| ((c - b.min) / b.size()).clamp(Vec2::ZERO, Vec2::splat(1.0)));
                out.push(Act::Mode(i));
            }
            r.on_hover_ui(|ui| {
                ui.set_max_width(460.0);
                egui::Frame::NONE.inner_margin(6.0).show(ui, |ui| {
                    ui.label(egui::RichText::new(&m.name).font(bold(16.0)));
                    ui.add_space(6.0);
                    egui::Grid::new(("about", i)).num_columns(2).spacing([16.0, 5.0]).show(ui, |ui| {
                        for (k, v) in &m.about {
                            ui.label(egui::RichText::new(*k).color(DIM));
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                    if !m.hint.is_empty() {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(&m.hint).color(pal.accent()));
                    }
                });
            });
        }
    }

    fn footer(&mut self, ui: &mut Ui, rect: Rect, v: &View, pal: &Pal, small: bool) {
        ui.painter().rect_filled(rect, 0.0, pal.night());
        let q = rect.shrink2(vec2(if small { 10.0 } else { 16.0 }, 11.0));
        let sw = if small { 122.0 } else { 146.0 };
        let a = q.with_max_x(q.right() - sw - 10.0);
        let r = named(ui.interact(a, Id::unique("stats"), Sense::click()), "Показники");
        let (h, d) = feel(ui, &r);
        let a = a.shrink(d * 1.5);
        let p = ui.painter();
        p.rect_filled(a, rad(14.0), mix(pal.btn(), pal.hover(), h));
        let [fan, temp, watts] = v.foot;
        let rpm = match v.fan {
            None => "—".to_string(),
            Some(_) if fan < 1.0 => "стоїть".into(),
            Some(_) => format!("{fan:.0} об/хв"),
        };
        let mut parts = vec![(rpm, INK), (format!("{temp:.0} °C"), if temp >= 95.0 { HOT } else { INK }), (format!("{watts:.0} Вт"), INK)];
        if let Some(f) = v.fps {
            parts.push((format!("{f:.0} FPS"), pal.accent()));
        }
        let size = if small { 14.0 } else { 15.0 };
        let icon = if small { 22.0 } else { 26.0 };
        // every number has a place of its own, so nothing moves when one gets longer
        let wide = |t: &str| p.layout_no_wrap(t.into(), font(size), INK).size().x;
        let mut w = vec![wide("0000 об/хв"), wide("00 °C"), wide("00 Вт")];
        if v.fps.is_some() {
            w.push(wide("000 FPS"));
        }
        let n = w.len() as f32;
        let gap = ((a.width() - 16.0 - icon - w.iter().sum::<f32>()) / n).clamp(3.0, 26.0);
        let mut x = a.center().x - (icon + n * gap + w.iter().sum::<f32>()) / 2.0;
        fan_icon(p, pos2(x + icon / 2.0, a.center().y), icon / 2.0, self.turn, INK);
        x += icon + gap * 0.7;
        for ((t, c), w) in parts.into_iter().zip(w) {
            p.text(pos2(x, a.center().y), Align2::LEFT_CENTER, t, font(size), c);
            x += w + gap;
        }
        focus_ring(ui, &r, a, 14.0, pal.accent());
        if r.clicked() {
            (self.page, self.drawn) = (Page::Stats, Page::Stats);
        }
        let b = q.with_min_x(q.right() - sw);
        if button(ui, b, Id::unique("settings"), pal, "Налаштування", false, size).clicked() {
            (self.page, self.drawn) = (Page::Settings, Page::Settings);
            (self.sec, self.enter) = (None, 1.0);
        }
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect, v: &View, pal: &Pal, out: &mut Vec<Act>) {
        let w = rect.width().min(720.0);
        let x = rect.center().x - w / 2.0;
        let pad = (w * 0.05).clamp(18.0, 36.0);
        let stats = self.drawn == Page::Stats;
        let title = match self.sec.filter(|_| !stats) {
            _ if stats => "Показники",
            None => "Налаштування",
            Some(Sec::Mode(i)) => v.modes.get(i).map_or("", |m| m.name.as_str()),
            Some(s) => sec_name(s),
        };
        let b = Rect::from_min_size(pos2(x + pad - 12.0, rect.top() + 9.0), vec2(46.0, 46.0));
        let r = named(ui.interact(b, Id::unique("back"), Sense::click()), "Назад");
        let (h, _) = feel(ui, &r);
        ui.painter().rect_filled(b, rad(14.0), alpha(pal.btn(), h));
        chevron(ui.painter(), b.center(), stats, INK);
        focus_ring(ui, &r, b, 14.0, pal.accent());
        if r.clicked() {
            self.back();
        }
        ui.painter().text(pos2(b.right() + 8.0, b.center().y), Align2::LEFT_CENTER, title, bold(22.0), INK);
        let area = rect.with_min_y(rect.top() + 64.0);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt(("scroll", stats, self.sec)));
        let come = if stats { 1.0 } else { ease(self.enter) };
        c.set_opacity(come);
        let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(y) = self.scroll {
            sa = sa.vertical_scroll_offset(y);
        }
        sa.show(&mut c, |ui| {
            let top = ui.max_rect().top();
            let inner = Rect::from_min_size(pos2(x + pad + self.side * 36.0 * (1.0 - come), top + 4.0), vec2(w - 2.0 * pad, 10.0));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            c.set_width(inner.width());
            if stats {
                self.stats(&mut c, v, pal, out);
            } else {
                self.settings(&mut c, v, pal, out);
            }
            let h = c.min_rect().height();
            ui.allocate_exact_size(vec2(10.0, h + 40.0), Sense::hover());
        });
    }

    /// Frames on battery for one game.
    fn game_row(&self, ui: &mut Ui, g: &Game, label: &str, pal: &Pal, out: &mut Vec<Act>) {
        let w = ui.available_width();
        let t = ui.painter().layout(label.into(), font(16.0), INK, w - 180.0);
        let (rect, _) = ui.allocate_exact_size(vec2(w, t.size().y.max(50.0)), Sense::hover());
        ui.painter().galley(pos2(rect.left(), rect.center().y - t.size().y / 2.0), t, INK);
        let s = Rect::from_center_size(pos2(rect.right() - 80.0, rect.center().y), vec2(160.0, 48.0));
        if let Some(i) = segments(ui, s, ui.scope_id().with(("fps", &g.key)), pal, &["60", "40", "30"], g.level.clamp(0, 2) as usize, 16.0) {
            out.push(Act::Fps(g.key.clone(), i as i32));
        }
        ui.add_space(8.0);
    }

    fn stats(&mut self, ui: &mut Ui, v: &View, pal: &Pal, out: &mut Vec<Act>) {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, 78.0), Sense::hover());
        let p = ui.painter();
        let b = p.text(r.left_top() - vec2(3.0, 8.0), Align2::LEFT_TOP, num(self.chip as f64), bold(72.0), pal.accent());
        p.text(pos2(b.right() + 10.0, r.bottom() - 13.0), Align2::LEFT_BOTTOM, "Вт бере чип", font(18.0), INK);
        ui.add_space(8.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, rad(8.0), pal.track());
        let rest = (v.chip - v.cores - v.graphics).max(0.0);
        let parts = [(v.cores, CPU, "Ядра"), (v.graphics, GPU, "Відеоядро"), (rest, REST, "Решта")];
        let px = |x: f64| (x / v.scale.max(1.0)).clamp(0.0, 1.0) as f32 * w;
        let mut x = 0.0;
        for (i, (n, c, _)) in parts.iter().enumerate() {
            let q = Rect::from_min_max(r.min + vec2(x, 0.0), pos2((r.left() + x + px(*n)).min(r.right()), r.bottom()));
            let cr = if i == 0 { CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 } } else { CornerRadius::ZERO };
            p.rect_filled(q, cr, *c);
            x += px(*n);
        }
        let hx = r.left() + px(v.hold);
        p.vline(hx, r.y_range(), Stroke::new(2.0, INK));
        ui.add_space(10.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
        let mut x = r.left();
        for (n, c, t) in parts {
            ui.painter().rect_filled(Rect::from_center_size(pos2(x + 6.0, r.center().y), Vec2::splat(11.0)), rad(3.0), c);
            let t = ui.painter().text(pos2(x + 18.0, r.center().y), Align2::LEFT_CENTER, format!("{t} {} Вт", num(n)), font(15.0), INK);
            x = t.right() + 20.0;
        }
        ui.add_space(4.0);
        para(ui, &format!("Біла риска: {:.0} Вт, стільки чип тримає довго.", v.hold), 14.0, DIM);
        ui.add_space(14.0);
        let top = v.chip_hist.iter().cloned().fold(v.hold as f32 + 4.0, f32::max);
        chart(ui, pal, 124.0, &v.chip_hist, 0.0, top, Some((v.hold as f32, &format!("{:.0} Вт", v.hold))));
        if let (Some(g), true) = (&v.game, v.is(Opt::BatteryGames)) {
            ui.add_space(12.0);
            let t = if v.ac { format!("{}: від зарядки без обмеження, від батареї", g.label) } else { format!("{}: кадри від батареї", g.label) };
            self.game_row(ui, g, &t, pal, out);
        }
        ui.add_space(12.0);
        let heat = if v.temp >= 95.0 { HOT } else if v.temp >= 86.0 { WARN } else { pal.accent() };
        let a = pal.accent();
        let mut rows = vec![
            ("Процесор", v.cpu / 100.0, format!("{:.0}%", v.cpu), a),
            ("Найзайнятіше ядро", v.core_max / 100.0, format!("{:.0}%", v.core_max), a),
            ("Відеоядро", v.gpu / 100.0, format!("{:.0}%", v.gpu), a),
            ("Температура", v.temp / 105.0, format!("{:.0} °C", v.temp), heat),
        ];
        if v.ram.1 > 0.5 {
            rows.push(("Пам'ять", v.ram.0 / v.ram.1, format!("{} ГБ", num(v.ram.0)), a));
            rows.push(("Відеопам'ять", v.vram / (v.ram.1 / 2.0), format!("{} ГБ", num(v.vram)), a));
        }
        rows.push(("Вентилятор", v.fan.unwrap_or(0) as f64 / 6000.0, v.fan.map_or("—".into(), |f| f.to_string()), a));
        rows.push(("Кадри у грі", v.fps.unwrap_or(0.0) / 60.0, v.fps.map_or(if v.playing { "не видно" } else { "немає гри" }.into(), |f| format!("{f:.0}")), a));
        for (n, t, s, c) in rows {
            let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
            let (lw, rw) = if w < 440.0 { (132.0, 82.0) } else { (170.0, 92.0) };
            let p = ui.painter();
            line(p, r.left_center(), Align2::LEFT_CENTER, n, fit(p, n, font(16.0), lw), INK, lw);
            let q = Rect::from_center_size(pos2((r.left() + lw + r.right() - rw) / 2.0 + 4.0, r.center().y), vec2(w - lw - rw - 14.0, 10.0));
            bar(p, q, t as f32, pal.track(), c);
            line(p, r.right_center(), Align2::RIGHT_CENTER, &s, font(16.0), INK, rw);
        }
        if v.passive < 99.5 {
            para(ui, &format!("Чип гальмує від нагріву: працює на {:.0}% швидкості.", v.passive), 15.0, WARN);
        }
        if let Some((a, why)) = &v.neck {
            head(ui, a);
            para(ui, why, 15.0, DIM);
        }
        head(ui, "Температура за 2 хвилини");
        ui.add_space(4.0);
        chart(ui, pal, 96.0, &v.temp_hist, 30.0, 105.0, Some((95.0, "95 °C, далі чип гальмує")));
        head(ui, "Остання гра");
        let Some(r) = &v.report else {
            para(ui, "Після гри тут з'явиться звіт: кадри, вати, нагрів і порада.", 15.0, DIM);
            return;
        };
        para(ui, &r.title, 16.0, INK);
        ui.add_space(12.0);
        let cw = w / 3.0;
        for c in r.cells.chunks(3) {
            let (q, _) = ui.allocate_exact_size(vec2(w, 62.0), Sense::hover());
            for (i, (a, b)) in c.iter().enumerate() {
                let at = q.min + vec2(i as f32 * cw, 0.0);
                line(ui.painter(), at, Align2::LEFT_TOP, a, fit(ui.painter(), a, bold(22.0), cw - 10.0), INK, cw - 8.0);
                line(ui.painter(), at + vec2(0.0, 29.0), Align2::LEFT_TOP, b, fit(ui.painter(), b, font(15.0), cw - 10.0), DIM, cw - 8.0);
            }
        }
        if !r.tip.is_empty() {
            ui.add_space(4.0);
            para(ui, &r.tip, 15.0, DIM);
        }
    }

    fn settings(&mut self, ui: &mut Ui, v: &View, pal: &Pal, out: &mut Vec<Act>) {
        match self.sec {
            None => self.sections(ui, v, pal),
            Some(Sec::Battery) => self.set_battery(ui, v, pal, out),
            Some(Sec::Games) => self.set_games(ui, v, pal, out),
            Some(Sec::Modes) => self.set_modes(ui, v, pal, out),
            Some(Sec::Mode(i)) => self.set_mode(ui, i, v, pal, out),
            Some(Sec::Sleep) => set_sleep(ui, v, pal, out),
            Some(Sec::Sound) => set_sound(ui, v, pal, out),
            Some(Sec::Look) => set_look(ui, v, pal, out),
            Some(Sec::App) => set_app(ui, v, pal, out),
        }
    }

    /// The first screen: every section with what is set there now.
    fn sections(&mut self, ui: &mut Ui, v: &View, pal: &Pal) {
        let games = if !v.is(Opt::BatteryGames) {
            "Без обмеження кадрів".into()
        } else {
            match v.games.iter().filter(|g| g.level > 0).count() {
                0 => "Від батареї до 60 кадрів".to_string(),
                1 => {
                    let g = v.games.iter().find(|g| g.level > 0).unwrap();
                    format!("До 60 кадрів, {}: до {}", g.label, [60, 40, 30][g.level.clamp(0, 2) as usize])
                }
                n => format!("До 60 кадрів, інакше для {n} ігор"),
            }
        };
        let modes = match (v.is(Opt::AutoGame), v.is(Opt::AutoSaver)) {
            (false, false) => "Перемикаєш лише ти".to_string(),
            (true, false) => format!("Сама вмикає «{}» разом із грою", v.game_mode),
            (false, true) => "Сама вмикає «Енергозбереження» без зарядки".into(),
            (true, true) => "Перемикається сама: гра і зарядка".into(),
        };
        let mut sleep = vec![if v.is(Opt::KeepAwake) {
            "Екран не гасне"
        } else if v.is(Opt::ScreenOff) {
            "Гасне через 15 хв без засинання"
        } else {
            "Як у Windows"
        }];
        if v.is(Opt::Lid) {
            sleep.push("не спить із закритою кришкою");
        }
        let shape = ["Половини", "Рівень заряду", "Картки"][v.shape.min(2) as usize];
        let mut rows = vec![
            (Sec::Battery, format!("Заряджати до {}%", v.limit)),
            (Sec::Games, games),
            (Sec::Modes, modes),
            (Sec::Sleep, sleep.join(", ")),
            (Sec::Look, format!("{}, {}", theme::name(v.theme), shape.to_lowercase())),
        ];
        if let Some(db) = v.boost_db {
            rows.push((Sec::Sound, if db > 0.0 { format!("Гучніше на {db:.0} дБ") } else { "Без підсилення".into() }));
        }
        rows.push((Sec::App, v.update.trim_end_matches('.').to_string()));
        for (sec, now) in rows {
            if entry(ui, pal, Some((sec, v)), sec_name(sec), &now) {
                self.open(Some(sec), 1.0);
            }
        }
    }

    fn set_battery(&mut self, ui: &mut Ui, v: &View, pal: &Pal, out: &mut Vec<Act>) {
        let w = ui.available_width();
        para(ui, "Заряджати до", 16.0, INK);
        ui.add_space(6.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 60.0), Sense::hover());
        let now = self.limit_drag.unwrap_or(v.limit);
        ui.painter().text(r.left_center() - vec2(2.0, 0.0), Align2::LEFT_CENTER, format!("{now}%"), bold(48.0), INK);
        let (x, held, done) = slider(ui, r.with_min_x(r.left() + 146.0), ui.scope_id().with("limit"), pal, "Заряджати до", now, 40, 100);
        self.limit_drag = held.then_some(x);
        if done && x != v.limit {
            out.push(Act::Limit(x));
        }
        ui.add_space(12.0);
        if let Some(i) = row_of(ui, pal, "limits", &[("80% удома", v.limit == 80), ("100% у дорогу", v.limit == 100)], 48.0) {
            out.push(Act::Limit([80, 100][i]));
        }
        ui.add_space(16.0);
        para(ui, "Батарея старіє найшвидше, коли довго стоїть повна. Якщо ноутбук майже завжди на зарядці, краще 80%.", 15.0, DIM);
        ui.add_space(10.0);
        para(ui, "Ліміт не розряджає батарею, він лише не дає заряджати далі.", 15.0, DIM);
    }

    fn set_games(&mut self, ui: &mut Ui, v: &View, pal: &Pal, out: &mut Vec<Act>) {
        let w = ui.available_width();
        opt(ui, v, pal, out, Opt::BatteryGames, "Від батареї до 60 кадрів", "Екран більше й не показує. На зарядці без обмеження");
        if v.is(Opt::BatteryGames) {
            head(ui, "Для окремої гри");
            para(ui, if v.games.is_empty() { "Запусти гру, і вона з'явиться тут." } else { "Менше кадрів: довше від батареї й рівніше, якщо скачуть." }, 14.0, DIM);
            ui.add_space(10.0);
            for g in &v.games {
                self.game_row(ui, g, &g.label, pal, out);
            }
        }
        head(ui, "Програма не впізнає гру?");
        para(ui, "Додай назву її файлу: Диспетчер завдань, вкладка «Подробиці».", 14.0, DIM);
        ui.add_space(10.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
        let f = r.with_max_x(r.right() - 108.0);
        ui.painter().rect_stroke(f, rad(14.0), Stroke::new(1.5, pal.edge()), StrokeKind::Inside);
        let e = ui.put(f.shrink2(vec2(14.0, 6.0)), egui::TextEdit::singleline(&mut self.new_game).id_salt("new-game").frame(egui::Frame::NONE)
            .font(font(16.0)).align(egui::Align2::LEFT_CENTER).hint_text(egui::RichText::new("game.exe").color(pal.edge())));
        let enter = e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if button(ui, r.with_min_x(r.right() - 100.0), ui.scope_id().with("add"), pal, "Додати", false, 15.0).clicked() || enter {
            let t = self.new_game.trim().to_string();
            if !t.is_empty() {
                out.push(Act::AddGame(t));
                self.new_game.clear();
            }
        }
        for g in &v.extra {
            ui.add_space(8.0);
            if row_of(ui, pal, g, &[(&format!("Прибрати {g}"), false)], 44.0).is_some() {
                out.push(Act::DropGame(g.clone()));
            }
        }
    }

    fn set_modes(&mut self, ui: &mut Ui, v: &View, pal: &Pal, out: &mut Vec<Act>) {
        opt(ui, v, pal, out, Opt::AutoGame, &format!("Вмикати «{}», коли запущено гру", v.game_mode), "Після гри повернеться попередній режим");
        opt(ui, v, pal, out, Opt::AutoSaver, "Вмикати «Енергозбереження» без зарядки", "Із зарядкою повернеться попередній режим");
        head(ui, "Що вмикає кожен режим");
        ui.add_space(6.0);
        for (i, m) in v.modes.iter().enumerate() {
            let now = format!("Вентилятор {}, ядра до {}%", FANS[m.fan.min(3) as usize], m.cpu);
            if entry(ui, pal, None, &m.name, &now) {
                self.open(Some(Sec::Mode(i)), 1.0);
            }
        }
    }

    fn set_mode(&mut self, ui: &mut Ui, i: usize, v: &View, pal: &Pal, out: &mut Vec<Act>) {
        let Some(m) = v.modes.get(i) else { return };
        let w = ui.available_width();
        let seen = if m.fan_seen > 0 { format!("Режим ASUS. Найбільше, що бачила програма: {} об/хв", m.fan_seen) } else { "Режим ASUS. Оберти програма ще не бачила".into() };
        para(ui, "Вентилятор", 17.0, INK);
        para(ui, &seen, 14.0, DIM);
        ui.add_space(10.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
        if let Some(f) = segments(ui, r, ui.scope_id().with(("fan", i)), pal, &FANS, m.fan.min(3) as usize, 15.0) {
            out.push(Act::Tune(i, f as u32, m.boost, m.cpu));
        }
        ui.add_space(26.0);
        para(ui, "Розгін ядер", 17.0, INK);
        para(ui, "Коротке прискорення під навантаженням: швидше, але гарячіше", 14.0, DIM);
        ui.add_space(10.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
        if let Some(b) = segments(ui, r, ui.scope_id().with(("boost", i)), pal, &["вимкнено", "увімкнено", "сильний"], m.boost.min(2) as usize, 15.0) {
            out.push(Act::Tune(i, m.fan, b as u32, m.cpu));
        }
        ui.add_space(26.0);
        para(ui, "Найвища частота ядер", 17.0, INK);
        para(ui, "Менше: холодніше, тихіше й більше ват відеоядру", 14.0, DIM);
        ui.add_space(6.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 52.0), Sense::hover());
        let now = self.tune_drag.filter(|d| d.0 == i).map_or(m.cpu, |d| d.1);
        ui.painter().text(r.left_center() - vec2(1.0, 0.0), Align2::LEFT_CENTER, format!("{now}%"), bold(30.0), INK);
        let (x, held, done) = slider(ui, r.with_min_x(r.left() + 100.0), ui.scope_id().with(("cpu", i)), pal, "Найвища частота ядер", now, 20, m.cpu_top);
        self.tune_drag = held.then_some((i, x));
        if done && x != m.cpu {
            out.push(Act::Tune(i, m.fan, m.boost, x));
        }
        if m.peak >= 1.0 || m.fan_seen > 0 {
            ui.add_space(24.0);
            para(ui, &format!("Чип у цьому режимі брав до {:.0} Вт.", m.peak), 14.0, DIM);
            ui.add_space(10.0);
            if row_of(ui, pal, "forget", &[("Забути вати й оберти всіх режимів", false)], 48.0).is_some() {
                out.push(Act::ForgetPeaks);
            }
        }
    }
}

const FANS: [&str; 4] = ["звичайний", "тихий", "жвавий", "повний"];

fn sec_name(s: Sec) -> &'static str {
    match s {
        Sec::Battery => "Батарея",
        Sec::Games => "Ігри",
        Sec::Modes | Sec::Mode(_) => "Режими",
        Sec::Sleep => "Екран, клавіатура й сон",
        Sec::Sound => "Звук",
        Sec::Look => "Вигляд",
        Sec::App => "Програма",
    }
}

/// A line of a list that opens a screen: name, what is set there now, an arrow.
fn entry(ui: &mut Ui, pal: &Pal, icon: Option<(Sec, &View)>, title: &str, now: &str) -> bool {
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(w, 66.0), Sense::click());
    let r = named(r, title);
    let (h, d) = feel(ui, &r);
    let q = rect.shrink(d * 1.5);
    let bg = mix(pal.btn(), pal.hover(), h);
    let p = ui.painter();
    p.rect_filled(q, rad(16.0), bg);
    let mut x = q.left() + 18.0;
    if let Some((sec, v)) = icon {
        section_icon(p, pos2(q.left() + 35.0, q.center().y), sec, v, pal, bg);
        x = q.left() + 68.0;
    }
    let tw = q.right() - 44.0 - x;
    line(p, pos2(x, q.center().y + 1.0), Align2::LEFT_BOTTOM, title, font(17.0), INK, tw);
    line(p, pos2(x, q.center().y + 3.0), Align2::LEFT_TOP, now, font(14.0), DIM, tw);
    let c = pos2(q.right() - 24.0 + h * 2.0, q.center().y);
    p.add(Shape::line(vec![c + vec2(-3.0, -6.0), c + vec2(3.0, 0.0), c + vec2(-3.0, 6.0)], Stroke::new(2.0, mix(DIM, INK, h))));
    focus_ring(ui, &r, q, 16.0, pal.accent());
    ui.add_space(8.0);
    r.clicked()
}

fn section_icon(p: &Painter, c: Pos2, sec: Sec, v: &View, pal: &Pal, bg: Color32) {
    let col = pal.accent();
    let st = Stroke::new(2.0, col);
    let stroke = |r: Rect, k: f32| p.rect_stroke(r, rad(k), st, StrokeKind::Middle);
    match sec {
        Sec::Battery => {
            let b = Rect::from_center_size(c - vec2(1.5, 0.0), vec2(26.0, 15.0));
            stroke(b, 4.0);
            p.rect_filled(Rect::from_center_size(pos2(b.right() + 3.5, c.y), vec2(3.0, 6.0)), rad(1.0), col);
            let i = b.shrink(4.0);
            p.rect_filled(i.with_max_x(i.left() + i.width() * v.percent.min(100) as f32 / 100.0), rad(1.0), col);
        }
        Sec::Games => {
            stroke(Rect::from_center_size(c, vec2(30.0, 19.0)), 9.0);
            let k = c - vec2(6.5, 0.0);
            p.line_segment([k - vec2(3.5, 0.0), k + vec2(3.5, 0.0)], st);
            p.line_segment([k - vec2(0.0, 3.5), k + vec2(0.0, 3.5)], st);
            p.circle_filled(c + vec2(5.0, 2.0), 1.8, col);
            p.circle_filled(c + vec2(9.0, -2.0), 1.8, col);
        }
        Sec::Modes | Sec::Mode(_) => {
            for (y, x) in [(-8.0, 5.0), (0.0, -5.0), (8.0, 2.0)] {
                p.line_segment([c + vec2(-13.0, y), c + vec2(13.0, y)], st);
                p.circle(c + vec2(x, y), 3.6, bg, st);
            }
        }
        Sec::Sleep => {
            p.circle_filled(c - vec2(1.0, 0.0), 11.0, col);
            p.circle_filled(c + vec2(4.5, -3.5), 9.5, bg);
        }
        Sec::Sound => {
            let k = c - vec2(5.0, 0.0);
            p.rect_filled(Rect::from_center_size(k - vec2(5.0, 0.0), vec2(6.0, 8.0)), rad(1.0), col);
            p.add(Shape::convex_polygon(vec![k + vec2(-4.0, -4.0), k + vec2(3.0, -10.0), k + vec2(3.0, 10.0), k + vec2(-4.0, 4.0)], col, Stroke::NONE));
            for r in [6.0, 11.0] {
                let arc = (-8..=8).map(|i| { let a = i as f32 * 0.11; k + vec2(3.0 + r * a.cos(), r * a.sin()) }).collect();
                p.add(Shape::line(arc, st));
            }
        }
        Sec::Look => {
            let (a, b) = theme::sample(v.theme);
            let q = Rect::from_center_size(c, vec2(24.0, 26.0));
            p.rect_filled(q.with_max_y(c.y), CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, a);
            p.rect_filled(q.with_min_y(c.y), CornerRadius { nw: 0, ne: 0, sw: 7, se: 7 }, b);
            stroke(q, 7.0);
        }
        Sec::App => {
            let q = Rect::from_center_size(c, vec2(28.0, 22.0));
            stroke(q, 5.0);
            p.line_segment([pos2(q.left(), q.top() + 7.0), pos2(q.right(), q.top() + 7.0)], st);
        }
    }
}

/// A switch for one option.
fn opt(ui: &mut Ui, v: &View, pal: &Pal, out: &mut Vec<Act>, o: Opt, title: &str, note: &str) {
    if let Some(x) = switch(ui, pal, title, note, v.is(o)) {
        out.push(Act::Set(o, x));
    }
}

fn set_sleep(ui: &mut Ui, v: &View, pal: &Pal, out: &mut Vec<Act>) {
    opt(ui, v, pal, out, Opt::KeepAwake, "Не вимикати екран", "І ноутбук не засинає");
    opt(ui, v, pal, out, Opt::ScreenOff, "Гасити екран через 15 хв, але не засинати", "Програми працюють далі");
    opt(ui, v, pal, out, Opt::Lid, "Не засинати із закритою кришкою", "");
    if let Some((t, bad)) = &v.lid_note {
        ui.add_space(10.0);
        para(ui, t, 14.0, if *bad { WARN } else { DIM });
    }
    if v.key_light {
        head(ui, "Клавіатура");
        opt(ui, v, pal, out, Opt::KeyLight, "Підсвітка гасне сама", "Через хвилину без дотику. Від дотику вмикається знову");
    }
    if let Some(lines) = &v.psr {
        head(ui, "Економія на нерухомій картинці");
        opt(ui, v, pal, out, Opt::Psr, "Panel Self Refresh", "Екран сам тримає картинку, яка не змінюється. Курсор після паузи може рушати ривком");
        ui.add_space(10.0);
        for l in lines {
            para(ui, l, 14.0, DIM);
            ui.add_space(3.0);
        }
        ui.add_space(8.0);
        if row_of(ui, pal, "psr", &[("Почати порівняння заново", false)], 46.0).is_some() {
            out.push(Act::PsrReset);
        }
    }
}

fn set_sound(ui: &mut Ui, v: &View, pal: &Pal, out: &mut Vec<Act>) {
    let w = ui.available_width();
    let db = v.boost_db.unwrap_or(0.0);
    opt(ui, v, pal, out, Opt::Sound, "Підсилення гучності динаміків", "Через Dolby, як у MyASUS");
    ui.add_space(16.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
    let t = if db > 0.0 { format!("+{db:.0} дБ") } else { "0 дБ".into() };
    ui.painter().text(r.left_center() - vec2(2.0, 0.0), Align2::LEFT_CENTER, t, bold(48.0), INK);
    let k = ui.ctx().animate_value_with_time(ui.scope_id().with("db"), db / 12.0, 0.4);
    bar(ui.painter(), Rect::from_min_max(pos2(r.left() + 178.0, r.center().y - 7.0), pos2(r.right(), r.center().y + 7.0)), k, pal.track(), pal.accent());
    ui.add_space(8.0);
    // +10 dB sounds about twice as loud
    let louder = if db >= 9.0 { "приблизно вдвічі" } else if db >= 5.0 { "приблизно в півтора раза" } else { "трохи" };
    para(ui, &if db > 0.0 { format!("На слух {louder} гучніше.") } else { "Динаміки грають без підсилення.".into() }, 15.0, DIM);
}

fn set_look(ui: &mut Ui, v: &View, pal: &Pal, out: &mut Vec<Act>) {
    let w = ui.available_width();
    if let Some(i) = row_of(ui, pal, "shape", &[("Половини", v.shape == 0), ("Рівень заряду", v.shape == 1), ("Картки", v.shape == 2)], 48.0) {
        out.push(Act::Shape(i as u8));
    }
    ui.add_space(20.0);
    let cols = if w >= 440.0 { 4 } else { 2 };
    let cw = (w - 12.0 * (cols as f32 - 1.0)) / cols as f32;
    for start in (0..theme::COUNT).step_by(cols) {
        let (r, _) = ui.allocate_exact_size(vec2(w, 146.0), Sense::hover());
        for (k, i) in (start..(start + cols).min(theme::COUNT)).enumerate() {
            let q = Rect::from_min_size(r.min + vec2(k as f32 * (cw + 12.0), 4.0), vec2(cw, 88.0));
            let s = named(ui.interact(q.with_max_y(r.bottom() - 4.0), ui.scope_id().with(("theme", i)), Sense::click()), theme::name(i));
            let (h, _) = feel(ui, &s);
            let on = ui.ctx().animate_bool_with_time(s.id.with("on"), i == v.theme, 0.18);
            let (a, b) = theme::sample(i);
            let p = ui.painter();
            let mid = q.top() + q.height() * 0.56;
            p.rect_filled(q.with_max_y(mid), CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 }, a);
            p.rect_filled(q.with_min_y(mid), CornerRadius { nw: 0, ne: 0, sw: 14, se: 14 }, b);
            p.rect_stroke(q, rad(14.0), Stroke::new(1.0, alpha(pal.edge(), 0.8 + 0.2 * h)), StrokeKind::Inside);
            if on > 0.0 {
                p.rect_stroke(q.expand(3.0), rad(17.0), Stroke::new(2.5, alpha(pal.accent(), on)), StrokeKind::Inside);
            }
            let g = p.layout(theme::name(i).into(), font(15.0), INK, cw);
            p.galley(pos2(q.left(), q.bottom() + 7.0), g, INK);
            if s.clicked() {
                out.push(Act::Theme(i));
            }
        }
    }
}

fn set_app(ui: &mut Ui, v: &View, pal: &Pal, out: &mut Vec<Act>) {
    opt(ui, v, pal, out, Opt::Autostart, "Запускати разом із Windows", "Згорнутою, біля годинника");
    opt(ui, v, pal, out, Opt::ApplyOnStart, "Повертати останній режим після запуску", "");
    opt(ui, v, pal, out, Opt::AutoUpdate, "Оновлюватися під час запуску", "");
    ui.add_space(20.0);
    para(ui, &v.update, 15.0, DIM);
    ui.add_space(10.0);
    let t = if v.update_ready { "Перезапустити зараз" } else if v.updating { "Зачекай…" } else { "Перевірити оновлення" };
    if row_of(ui, pal, "update", &[(t, v.update_ready)], 52.0).is_some() && !v.updating {
        out.push(if v.update_ready { Act::Restart } else { Act::Update });
    }
}

fn battery_text(v: &View) -> (String, String) {
    match (v.left, v.battery_w) {
        (Some(h), Some(w)) => (hours(h), format!("годин ще протримається, витрата {w:.0} Вт")),
        _ if v.counting => (format!("{}%", v.percent), "рахую, на скільки вистачить".into()),
        _ => (format!("{}%", v.percent), "час роботи невідомий".into()),
    }
}

fn mains_text(v: &View) -> (String, String) {
    let w = v.battery_w.unwrap_or(0.0);
    let s = if w > 0.3 {
        format!("Зарядки мало: батарея додає {} Вт", num(w))
    } else if w < -0.3 {
        match v.to_limit {
            Some(m) if m >= 1.0 => {
                let t = if m >= 60.0 { format!("{} год {:.0} хв", (m / 60.0) as u32, m % 60.0) } else { format!("{m:.0} хв") };
                format!("Заряджається +{:.0} Вт, до {}% ще {t}", -w, v.limit)
            }
            _ => format!("Заряджається +{:.0} Вт, до {}%", -w, v.limit),
        }
    } else if v.percent as u32 + 1 >= v.limit {
        format!("Не заряджається: ліміт {}%", v.limit)
    } else {
        "Живиться від зарядки".into()
    };
    (format!("{}%", v.percent), s)
}

/// The window has no system frame: its edges are caught here to change the size.
fn edges(ui: &mut Ui, all: Rect) {
    use egui::ResizeDirection as D;
    if ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let Some(p) = ui.input(|i| i.pointer.hover_pos()) else { return };
    let e = 5.0;
    let (l, r, t, b) = (p.x < all.left() + e, p.x > all.right() - e, p.y < all.top() + e, p.y > all.bottom() - e);
    let (d, c) = match (l, r, t, b) {
        (true, _, true, _) => (D::NorthWest, CursorIcon::ResizeNorthWest),
        (_, true, true, _) => (D::NorthEast, CursorIcon::ResizeNorthEast),
        (true, _, _, true) => (D::SouthWest, CursorIcon::ResizeSouthWest),
        (_, true, _, true) => (D::SouthEast, CursorIcon::ResizeSouthEast),
        (true, ..) => (D::West, CursorIcon::ResizeWest),
        (_, true, ..) => (D::East, CursorIcon::ResizeEast),
        (_, _, true, _) => (D::North, CursorIcon::ResizeNorth),
        (_, _, _, true) => (D::South, CursorIcon::ResizeSouth),
        _ => return,
    };
    // on top of what lies there, so a drag of the edge is not also a click
    let grab = ui.interact(all, Id::unique("edge"), Sense::click_and_drag());
    ui.ctx().set_cursor_icon(c);
    if grab.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
    }
}
