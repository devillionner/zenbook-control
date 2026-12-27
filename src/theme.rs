//! Looks of the app: a painted background (light in the dark), glass cards, bars and charts.
//! egui cannot blur what lies behind a panel, so the background itself is already soft
//! and the cards are translucent glass over it.
use eframe::egui::{self, pos2, vec2, Color32, Mesh, Pos2, Rect, Shape, Stroke, TextureHandle, Ui};
use std::sync::Arc;

#[derive(Clone, Copy)]
struct Glow {
    /// box as fractions of the window: left, top, width, height
    l: f32,
    t: f32,
    w: f32,
    h: f32,
    /// rotation in degrees (negative rises to the right)
    rot: f32,
    color: [u8; 3],
    /// softness in CSS pixels on a 1440 px wide screen
    blur: f32,
    op: f32,
}

#[allow(dead_code)]
const fn g(l: f32, t: f32, w: f32, h: f32, rot: f32, color: [u8; 3], blur: f32, op: f32) -> Glow {
    Glow { l, t, w, h, rot, color, blur, op }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    /// thin light line, a little brighter on top (Work OS glass)
    Line,
    /// glass catching light: bright top edge fading down
    Specular,
    /// iOS / macOS material: a hairline, a little brighter on top
    Glass,
}

#[derive(Clone)]
pub struct Palette {
    pub name: &'static str,
    pub about: &'static str,
    field: [u8; 3],
    glows: Vec<Glow>,
    vignette: f32,
    grain: f32,
    pub glass: Color32,
    pub track: Color32,
    pub line: Color32,
    pub edge: Edge,
    pub sheen: bool,
    pub shadow: bool,
    /// bar fill: top and bottom colour (same = flat)
    pub bar: (Color32, Color32),
    pub accent: Color32,
    pub ink: Color32,
    pub ink2: Color32,
    pub sel_bg: Color32,
    pub sel_fg: Color32,
    pub btn: Color32,
    pub btn_line: Color32,
    pub engraved: bool,
    pub radius: f32,
    /// second chart line
    pub line2: Color32,
    /// cards show a blurred copy of the background behind them (frosted glass)
    pub frost: bool,
    /// colours of the processor cores and the Arc graphics in the power budget and charts
    pub c_cpu: Color32,
    pub c_gpu: Color32,
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0).round() as u8)
}

/// Looks in the picker, by the number kept in the settings (2 and 3, so saved choices stay valid).
pub const ORDER: [usize; 2] = [3, 2];

pub fn palette(kind: usize) -> Palette {
    let ink = Color32::from_rgb(243, 243, 240);
    match kind {
        // Hyperglass: dark Windows 11 glass like Rusty Files: the desktop shows through as a soft
        // blur, panels are a little darker with a hairline edge, colour only on what is chosen
        2 => Palette {
            name: "Hyperglass",
            about: "Темне скло Windows 11, як у Rusty Files: позаду м'яко розмите те, що під вікном, тонкі рамки, синій лише на вибраному.",
            field: [30, 30, 34],
            glows: vec![],
            vignette: 0.0,
            grain: 0.0,
            glass: rgba(0, 0, 0, 0.22),
            track: rgba(255, 255, 255, 0.06),
            line: rgba(255, 255, 255, 0.08),
            edge: Edge::Glass,
            sheen: false,
            shadow: false,
            bar: (Color32::from_rgb(28, 92, 142), Color32::from_rgb(28, 92, 142)),
            accent: Color32::from_rgb(96, 205, 255),
            ink: Color32::WHITE,
            ink2: rgba(255, 255, 255, 0.60),
            sel_bg: rgba(255, 255, 255, 0.10),
            sel_fg: Color32::from_rgb(96, 205, 255),
            btn: rgba(255, 255, 255, 0.05),
            btn_line: rgba(255, 255, 255, 0.08),
            engraved: false,
            radius: 8.0,
            line2: Color32::from_rgb(170, 170, 180),
            frost: true,
            c_cpu: Color32::from_rgb(255, 180, 84),
            c_gpu: Color32::from_rgb(96, 205, 255),
        },
        // Чорна OLED: no light behind, black pixels are off on the OLED screen
        _ => Palette {
            name: "Чорна OLED",
            about: "Без світла позаду: чорні пікселі на OLED-екрані вимкнені, тож екран бере трохи менше енергії.",
            field: [0, 0, 0],
            glows: vec![],
            vignette: 0.0,
            grain: 0.0,
            glass: Color32::from_rgb(14, 14, 16),
            track: rgba(255, 255, 255, 0.05),
            line: rgba(255, 255, 255, 0.09),
            edge: Edge::Line,
            sheen: false,
            shadow: false,
            bar: (Color32::from_rgb(58, 74, 140), Color32::from_rgb(58, 74, 140)),
            accent: Color32::from_rgb(140, 160, 255),
            ink,
            ink2: Color32::from_rgb(170, 172, 178),
            sel_bg: Color32::from_rgb(236, 236, 232),
            sel_fg: Color32::from_rgb(10, 10, 11),
            btn: rgba(255, 255, 255, 0.06),
            btn_line: rgba(255, 255, 255, 0.10),
            engraved: false,
            radius: 14.0,
            line2: Color32::from_rgb(140, 160, 255),
            frost: false,
            c_cpu: Color32::from_rgb(232, 160, 70),
            c_gpu: Color32::from_rgb(120, 150, 255),
        },
    }
}

/// State colours (Work OS signals): only for state, never for decoration.
pub const OK: Color32 = Color32::from_rgb(34, 212, 122);
pub const WARN: Color32 = Color32::from_rgb(242, 226, 58);
pub const HOT: Color32 = Color32::from_rgb(255, 74, 28);

const PAL_ID: &str = "zc_palette";
const FROST_ID: &str = "zc_frost";
const LIVE_ID: &str = "zc_live";

pub fn pal(ui: &Ui) -> Arc<Palette> {
    ui.ctx()
        .data(|d| d.get_temp::<Arc<Palette>>(egui::Id::new(PAL_ID)))
        .unwrap_or_else(|| Arc::new(palette(3)))
}

/// Background textures for the chosen look; rebuilt when the theme or the window shape changes.
pub struct Look {
    pub kind: usize,
    pub p: Arc<Palette>,
    bg: Option<(TextureHandle, (usize, i32, i32))>,
    frost: Option<(TextureHandle, (usize, i32, i32))>,
    grain: Option<(TextureHandle, usize)>,
    fonts_glass: Option<bool>,
    /// Windows blurs what is behind the window (real glass); set by the app
    pub live: bool,
}

impl Look {
    pub fn new(ctx: &egui::Context, kind: usize) -> Self {
        let mut l = Look { kind: usize::MAX, p: Arc::new(palette(3)), bg: None, frost: None, grain: None, fonts_glass: None, live: false };
        l.set(ctx, kind);
        l
    }

    pub fn set(&mut self, ctx: &egui::Context, kind: usize) {
        let kind = if ORDER.contains(&kind) { kind } else { 3 };
        if kind == self.kind {
            return;
        }
        self.kind = kind;
        self.p = Arc::new(palette(kind));
        apply_visuals(ctx, &self.p);
        set_fonts(ctx, self.p.frost, &mut self.fonts_glass);
    }

    /// Paint the background layer and share the palette with the drawing helpers.
    pub fn paint(&mut self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(PAL_ID), self.p.clone()));
        let screen = ctx.viewport_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        let live = self.live && self.p.frost;
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(LIVE_ID), live));
        if live {
            // Windows already blurs what is behind; a light dark veil keeps the text readable
            painter.rect_filled(screen, 0.0, rgba(0, 0, 0, 0.18));
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(FROST_ID), None::<(egui::TextureId, Rect)>));
            return;
        }
        let f = self.p.field;
        painter.rect_filled(screen, 0.0, Color32::from_rgb(f[0], f[1], f[2]));
        if !self.p.glows.is_empty() {
            let key = (self.kind, (screen.width() / 40.0).round() as i32, (screen.height() / 40.0).round() as i32);
            if self.bg.as_ref().is_none_or(|b| b.1 != key) {
                let img = render_field(&self.p, screen.width().max(1.0), screen.height().max(1.0));
                let tex = ctx.load_texture("zc_bg", img, egui::TextureOptions::LINEAR);
                self.bg = Some((tex, key));
            }
            if let Some((tex, _)) = &self.bg {
                painter.image(tex.id(), screen, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            if self.p.frost {
                if self.frost.as_ref().is_none_or(|b| b.1 != key) {
                    let img = frost_image(&self.p, screen.width().max(1.0), screen.height().max(1.0));
                    let tex = ctx.load_texture("zc_frost", img, egui::TextureOptions::LINEAR);
                    self.frost = Some((tex, key));
                }
            }
        }
        let frost = if self.p.frost { self.frost.as_ref().map(|f| (f.0.id(), screen)) } else { None };
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(FROST_ID), frost));
        if self.p.grain > 0.0 {
            if self.grain.as_ref().is_none_or(|g| g.1 != self.kind) {
                let tex = ctx.load_texture("zc_grain", grain_image(self.p.grain), egui::TextureOptions::NEAREST_REPEAT);
                self.grain = Some((tex, self.kind));
            }
            if let Some((tex, _)) = &self.grain {
                let ppp = ctx.pixels_per_point();
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(screen.width() * ppp / 128.0, screen.height() * ppp / 128.0));
                painter.image(tex.id(), screen, uv, Color32::WHITE);
            }
        }
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Soft light bands and spots, rendered small and stretched over the window.
fn render_field(p: &Palette, w: f32, h: f32) -> egui::ColorImage {
    render_field_at(p, w, h, 2.5, 64)
}

fn render_field_at(p: &Palette, w: f32, h: f32, div: f32, min: usize) -> egui::ColorImage {
    let tw = ((w / div).ceil() as usize).clamp(min, 640);
    let th = ((h / div).ceil() as usize).clamp(min, 640);
    let scale = w.max(h) / 1440.0;
    let mut px = Vec::with_capacity(tw * th);
    for j in 0..th {
        for i in 0..tw {
            let x = (i as f32 + 0.5) / tw as f32 * w;
            let y = (j as f32 + 0.5) / th as f32 * h;
            let mut c = [p.field[0] as f32, p.field[1] as f32, p.field[2] as f32];
            for gl in &p.glows {
                let a = gl.w * w / 2.0;
                let b = gl.h * h / 2.0;
                let cx = (gl.l + gl.w / 2.0) * w;
                let cy = (gl.t + gl.h / 2.0) * h;
                let (s, co) = gl.rot.to_radians().sin_cos();
                let (dx, dy) = (x - cx, y - cy);
                let u = dx * co + dy * s;
                let v = -dx * s + dy * co;
                let d = ((u / a).powi(2) + (v / b).powi(2)).sqrt();
                let sd = (d - 1.0) * a.min(b);
                let f = (gl.blur * 2.0 * scale).max(2.0);
                let al = (1.0 - smoothstep(-f, f, sd)) * gl.op;
                if al > 0.0 {
                    for k in 0..3 {
                        c[k] += (gl.color[k] as f32 - c[k]) * al;
                    }
                }
            }
            if p.vignette > 0.0 {
                let nx = x / w - 0.5;
                let ny = y / h - 0.5;
                let m = (1.0 - p.vignette * (nx * nx + ny * ny) * 2.0).max(0.0);
                for k in &mut c {
                    *k *= m;
                }
            }
            px.push(Color32::from_rgb(c[0].round() as u8, c[1].round() as u8, c[2].round() as u8));
        }
    }
    egui::ColorImage::new([tw, th], px)
}

/// The background as seen through frosted glass: very blurred (rendered tiny, stretched with
/// smooth filtering), more saturated and a little lighter, like the iOS and macOS materials.
fn frost_image(p: &Palette, w: f32, h: f32) -> egui::ColorImage {
    let small = render_field_at(p, w, h, 28.0, 12);
    let [tw, th] = small.resolution();
    // a box blur over the tiny image softens it further
    let get = |x: i32, y: i32| small.pixels()[(y.clamp(0, th as i32 - 1) as usize) * tw + x.clamp(0, tw as i32 - 1) as usize];
    let mut px = Vec::with_capacity(tw * th);
    for y in 0..th as i32 {
        for x in 0..tw as i32 {
            let mut c = [0f32; 3];
            let mut n = 0.0;
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let q = get(x + dx, y + dy);
                    c[0] += q.r() as f32;
                    c[1] += q.g() as f32;
                    c[2] += q.b() as f32;
                    n += 1.0;
                }
            }
            let (r, g, b) = (c[0] / n, c[1] / n, c[2] / n);
            let l = 0.3 * r + 0.59 * g + 0.11 * b;
            let sat = |v: f32| ((l + (v - l) * 1.35) * 1.08 + 8.0).clamp(0.0, 255.0) as u8;
            px.push(Color32::from_rgb(sat(r), sat(g), sat(b)));
        }
    }
    egui::ColorImage::new([tw, th], px)
}

/// Segoe UI Variable (the closest Windows font to the iPhone and macOS one) for the glass look;
/// egui's own font for the others. Only reloads when the choice changes.
fn set_fonts(ctx: &egui::Context, glass: bool, cur: &mut Option<bool>) {
    if *cur == Some(glass) {
        return;
    }
    let mut defs = egui::FontDefinitions::default();
    if glass {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        for f in ["SegUIVar.ttf", "segoeui.ttf"] {
            if let Ok(bytes) = std::fs::read(std::path::Path::new(&dir).join("Fonts").join(f)) {
                defs.font_data.insert("system".into(), Arc::new(egui::FontData::from_owned(bytes)));
                if let Some(fam) = defs.families.get_mut(&egui::FontFamily::Proportional) {
                    fam.insert(0, "system".into());
                }
                break;
            }
        }
    }
    ctx.set_fonts(defs);
    *cur = Some(glass);
}

/// Film grain: light and dark specks with a little transparency, one texel per screen pixel.
fn grain_image(strength: f32) -> egui::ColorImage {
    let n = 128usize;
    let mut s: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut px = Vec::with_capacity(n * n);
    for _ in 0..n * n {
        // average of two random numbers: softer than pure white noise
        let mut r = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f32 / (1u64 << 53) as f32
        };
        let v = ((r() + r()) / 2.0 * 2.4 - 0.7).clamp(0.0, 1.0);
        let a = ((v - 0.5).abs() * 2.0 * strength * 255.0) as u8;
        px.push(if v > 0.5 { Color32::from_rgba_premultiplied(a, a, a, a) } else { Color32::from_rgba_premultiplied(0, 0, 0, a) });
    }
    egui::ColorImage::new([n, n], px)
}

fn apply_visuals(ctx: &egui::Context, p: &Palette) {
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        let v = &mut s.visuals;
        v.dark_mode = true;
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = Color32::from_rgb(18, 19, 24);
        v.window_stroke = Stroke::new(1.0, rgba(255, 255, 255, 0.16));
        v.window_corner_radius = 12.into();
        v.menu_corner_radius = 12.into();
        v.extreme_bg_color = rgba(255, 255, 255, 0.05);
        v.faint_bg_color = rgba(255, 255, 255, 0.03);
        v.selection.bg_fill = p.sel_bg;
        v.selection.stroke = Stroke::new(1.0, p.sel_fg);
        v.hyperlink_color = p.accent;
        v.warn_fg_color = WARN;
        v.error_fg_color = HOT;
        let r = (p.radius * 0.7).round() as u8;
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = Color32::TRANSPARENT;
        w.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
        w.noninteractive.fg_stroke = Stroke::new(1.0, p.ink);
        w.noninteractive.corner_radius = r.into();
        for (st, k) in [(&mut w.inactive, 1.0f32), (&mut w.hovered, 1.7), (&mut w.active, 2.3), (&mut w.open, 1.7)] {
            st.weak_bg_fill = p.btn.gamma_multiply(k);
            st.bg_fill = p.btn.gamma_multiply(k * 1.5);
            st.bg_stroke = Stroke::new(1.0, if k > 1.0 { p.btn_line.gamma_multiply(1.8) } else { p.btn_line });
            st.fg_stroke = Stroke::new(1.0, p.ink);
            st.corner_radius = r.into();
            st.expansion = 0.0;
        }
    });
}

fn rr_path(r: Rect, rad: f32, seg: usize) -> Vec<Pos2> {
    let rad = rad.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let corners = [
        (r.right() - rad, r.top() + rad, -90.0f32),
        (r.right() - rad, r.bottom() - rad, 0.0),
        (r.left() + rad, r.bottom() - rad, 90.0),
        (r.left() + rad, r.top() + rad, 180.0),
    ];
    let mut pts = Vec::with_capacity(4 * (seg + 1));
    for (cx, cy, start) in corners {
        for i in 0..=seg {
            let a = (start + 90.0 * i as f32 / seg as f32).to_radians();
            pts.push(pos2(cx + rad * a.cos(), cy + rad * a.sin()));
        }
    }
    pts
}

/// A rounded outline whose colour follows its position.
fn ring(rect: Rect, rad: f32, w: f32, color: impl Fn(Pos2) -> Color32) -> Mesh {
    let outer = rr_path(rect, rad, 8);
    let inner = rr_path(rect.shrink(w), (rad - w).max(0.0), 8);
    let mut m = Mesh::default();
    for (o, i) in outer.iter().zip(&inner) {
        m.colored_vertex(*o, color(*o));
        m.colored_vertex(*i, color(*i));
    }
    let n = outer.len() as u32;
    for k in 0..n {
        let (o0, i0) = (2 * k, 2 * k + 1);
        let (o1, i1) = (2 * ((k + 1) % n), 2 * ((k + 1) % n) + 1);
        m.add_triangle(o0, o1, i0);
        m.add_triangle(i0, o1, i1);
    }
    m
}

/// A rounded area whose colour follows its position (for metal and sheen).
fn fill(rect: Rect, rad: f32, color: impl Fn(Pos2) -> Color32) -> Mesh {
    let pts = rr_path(rect, rad, 8);
    let mut m = Mesh::default();
    let c = rect.center();
    m.colored_vertex(c, color(c));
    for p in &pts {
        m.colored_vertex(*p, color(*p));
    }
    let n = pts.len() as u32;
    for k in 0..n {
        m.add_triangle(0, 1 + k, 1 + (k + 1) % n);
    }
    m
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

/// Colour along stops at positions 0..1.
fn stops(st: &[(f32, Color32)], t: f32) -> Color32 {
    for w in st.windows(2) {
        if t <= w[1].0 {
            return lerp(w[0].1, w[1].1, (t - w[0].0) / (w[1].0 - w[0].0).max(1e-4));
        }
    }
    st.last().map(|s| s.1).unwrap_or(Color32::WHITE)
}

fn edge_shapes(p: &Palette, rect: Rect, rad: f32) -> Vec<Shape> {
    let t = |q: Pos2| ((q.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    match p.edge {
        Edge::Line => {
            let top = rgba(255, 255, 255, 0.16);
            let base = p.line;
            vec![Shape::mesh(ring(rect, rad, 1.0, move |q| lerp(top, base, t(q) * 8.0)))]
        }
        Edge::Glass => {
            let c = rgba(255, 255, 255, 0.09);
            vec![Shape::mesh(ring(rect, rad, 1.0, move |_| c))]
        }
        Edge::Specular => {
            let l = rect.left();
            let w = rect.width().max(1.0);
            vec![Shape::mesh(ring(rect, rad, 1.2, move |q| {
                let ty = t(q);
                let tx = ((q.x - l) / w).clamp(0.0, 1.0);
                let a = 0.12 + 0.55 * (1.0 - ty).powi(3) * (1.0 - 0.5 * tx) + 0.18 * ty.powi(8);
                rgba(255, 255, 255, a.min(0.8))
            }))]
        }
    }
}

/// Shapes of a glass card: shadow, glass, sheen and edge.
fn card_shapes(p: &Palette, rect: Rect, frost: Option<(egui::TextureId, Rect)>) -> Vec<Shape> {
    let rad = p.radius;
    let mut v = Vec::new();
    if p.shadow {
        let sh = if p.frost {
            egui::epaint::Shadow { offset: [0, 12], blur: 36, spread: 0, color: rgba(0, 0, 0, 0.30) }
        } else {
            egui::epaint::Shadow { offset: [0, 10], blur: 28, spread: 0, color: rgba(0, 0, 0, 0.45) }
        };
        v.push(Shape::Rect(sh.as_shape(rect, rad)));
    }
    if let Some((tex, screen)) = frost {
        // the blurred background, mapped to where the card sits on the window
        let pts = rr_path(rect, rad, 8);
        let uv = |q: Pos2| pos2((q.x - screen.left()) / screen.width().max(1.0), (q.y - screen.top()) / screen.height().max(1.0));
        let mut m = Mesh::with_texture(tex);
        let c = rect.center();
        m.vertices.push(egui::epaint::Vertex { pos: c, uv: uv(c), color: Color32::WHITE });
        for q in &pts {
            m.vertices.push(egui::epaint::Vertex { pos: *q, uv: uv(*q), color: Color32::WHITE });
        }
        let n = pts.len() as u32;
        for k in 0..n {
            m.add_triangle(0, 1 + k, 1 + (k + 1) % n);
        }
        v.push(Shape::mesh(m));
    }
    // glass panels are flat: a slightly darker layer over the blur, no highlight
    v.push(Shape::rect_filled(rect, rad, p.glass));
    if p.sheen {
        let top = rect.top();
        let h = rect.height().max(1.0);
        v.push(Shape::mesh(fill(rect, rad, move |q| rgba(255, 255, 255, 0.10 * (1.0 - (q.y - top) / (h * 0.45)).clamp(0.0, 1.0)))));
    }
    v.extend(edge_shapes(p, rect, rad));
    v
}

/// Title text for a card, in the style of the look.
pub fn title(ui: &mut Ui, text: &str) {
    let p = pal(ui);
    if p.engraved {
        ui.label(egui::RichText::new(text.to_uppercase()).size(13.5).extra_letter_spacing(1.8).color(p.accent));
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
        let (l, w) = (r.left(), r.width().max(1.0));
        let st = [(0.0, rgba(214, 220, 230, 0.0)), (0.15, rgba(214, 220, 230, 0.55)), (0.6, rgba(214, 220, 230, 0.18)), (1.0, rgba(214, 220, 230, 0.0))];
        let mut m2 = Mesh::default();
        let n = 24;
        for i in 0..=n {
            let x = l + w * i as f32 / n as f32;
            let c = stops(&st, i as f32 / n as f32);
            m2.colored_vertex(pos2(x, r.top()), c);
            m2.colored_vertex(pos2(x, r.bottom()), c);
        }
        for i in 0..n as u32 {
            m2.add_triangle(2 * i, 2 * i + 2, 2 * i + 1);
            m2.add_triangle(2 * i + 1, 2 * i + 2, 2 * i + 3);
        }
        ui.painter().add(Shape::mesh(m2));
    } else {
        let size = if p.frost { 15.0 } else { 17.0 };
        ui.label(egui::RichText::new(text).size(size).color(p.ink));
    }
}

/// A glass card with a title.
pub fn card(ui: &mut Ui, text: &str, body: impl FnOnce(&mut Ui)) {
    let p = pal(ui);
    let slot = ui.painter().add(Shape::Noop);
    let resp = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            title(ui, text);
            ui.add_space(6.0);
            body(ui);
        })
        .response;
    let frost = if p.frost { ui.ctx().data(|d| d.get_temp::<Option<(egui::TextureId, Rect)>>(egui::Id::new(FROST_ID))).flatten() } else { None };
    ui.painter().set(slot, Shape::Vec(card_shapes(&p, resp.rect, frost)));
    ui.add_space(12.0);
}

fn dim(c: Color32, k: f32) -> Color32 {
    Color32::from_rgb((c.r() as f32 * k) as u8, (c.g() as f32 * k) as u8, (c.b() as f32 * k) as u8)
}

/// A bar with its text inside; `state` colours it (for temperature).
pub fn bar(ui: &mut Ui, w: f32, frac: f64, text: &str, state: Option<Color32>) -> egui::Response {
    let p = pal(ui);
    let h = 24.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let rad = (p.radius * 0.55).min(h / 2.0);
    let painter = ui.painter();
    painter.rect_filled(rect, rad, p.track);
    painter.rect_stroke(rect, rad, Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    let frac = frac.clamp(0.0, 1.0) as f32;
    if frac > 0.005 {
        let fw = (rect.width() * frac).max(rad * 2.0).min(rect.width());
        let fr = Rect::from_min_size(rect.min, vec2(fw, h));
        let (top, bot) = match state {
            Some(c) => (dim(c, 0.55), dim(c, 0.55)),
            None => p.bar,
        };
        if top == bot {
            painter.rect_filled(fr, rad, top);
        } else {
            let t0 = fr.top();
            painter.add(Shape::mesh(fill(fr, rad, move |q| lerp(top, bot, (q.y - t0) / h))));
        }
        if p.edge == Edge::Specular {
            // a thin light line on top of the fill: metal or glass catching light
            let hl = Rect::from_min_size(fr.min + vec2(rad * 0.6, 1.0), vec2((fw - rad * 1.2).max(0.0), 1.0));
            painter.rect_filled(hl, 0.0, rgba(255, 255, 255, 0.35));
        }
    }
    let font = egui::FontId::proportional(14.0);
    let pos = rect.left_center() + vec2(10.0, 0.0);
    if p.edge == Edge::Specular {
        painter.text(pos + vec2(0.0, 1.0), egui::Align2::LEFT_CENTER, text, font.clone(), rgba(0, 0, 0, 0.7));
    }
    painter.text(pos, egui::Align2::LEFT_CENTER, text, font, p.ink);
    resp
}

/// One line of a chart: values (oldest first), colour, area under it.
pub struct Series<'a> {
    pub values: &'a [f64],
    pub color: Color32,
    pub area: bool,
}

/// A small chart of the last `span` seconds, newest on the right, with a scale on the left
/// (`ticks` in `unit`) and the time along the bottom.
pub fn chart(ui: &mut Ui, h: f32, lo: f64, hi: f64, span: usize, series: &[Series], guide: Option<(f64, &str)>, ticks: &[f64], unit: &str) {
    let p = pal(ui);
    let gutter = 44.0;
    let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 16.0), egui::Sense::hover());
    let rect = Rect::from_min_max(pos2(full.left() + gutter, full.top()), pos2(full.right(), full.top() + h));
    let rad = (p.radius * 0.55).min(10.0);
    let painter = ui.painter_at(full);
    painter.rect_filled(rect, rad, p.track);
    painter.rect_stroke(rect, rad, Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    let inner = rect.shrink2(vec2(8.0, 8.0));
    let y_of = |v: f64| inner.bottom() - ((v - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0) as f32 * inner.height();
    let small = egui::FontId::proportional(11.5);
    for &t in ticks {
        let y = y_of(t);
        painter.line_segment([pos2(inner.left(), y), pos2(inner.right(), y)], Stroke::new(1.0, rgba(255, 255, 255, 0.05)));
        painter.text(pos2(rect.left() - 6.0, y), egui::Align2::RIGHT_CENTER, format!("{t:.0} {unit}"), small.clone(), p.ink2);
    }
    let secs = span.saturating_sub(1);
    let ago = if secs >= 60 { format!("{} хв тому", secs / 60) } else { format!("{secs} с тому") };
    painter.text(pos2(rect.left(), rect.bottom() + 3.0), egui::Align2::LEFT_TOP, ago, small.clone(), p.ink2);
    painter.text(pos2(rect.right(), rect.bottom() + 3.0), egui::Align2::RIGHT_TOP, "зараз", small.clone(), p.ink2);
    if let Some((v, label)) = guide {
        let y = y_of(v);
        painter.add(Shape::dashed_line(&[pos2(inner.left(), y), pos2(inner.right(), y)], Stroke::new(1.0, WARN.gamma_multiply(0.55)), 4.0, 4.0));
        painter.text(pos2(inner.right() - 2.0, y - 2.0), egui::Align2::RIGHT_BOTTOM, label, small.clone(), WARN.gamma_multiply(0.85));
    }
    let step = inner.width() / (span.max(2) - 1) as f32;
    for s in series {
        let n = s.values.len();
        if n < 2 {
            continue;
        }
        let pts: Vec<Pos2> = s
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| pos2(inner.right() - (n - 1 - i) as f32 * step, y_of(*v)))
            .collect();
        if s.area {
            let c = s.color.gamma_multiply(0.16);
            let mut m = Mesh::default();
            for q in &pts {
                m.colored_vertex(*q, c);
                m.colored_vertex(pos2(q.x, inner.bottom()), c.gamma_multiply(0.2));
            }
            for i in 0..(pts.len() as u32 - 1) {
                m.add_triangle(2 * i, 2 * i + 2, 2 * i + 1);
                m.add_triangle(2 * i + 1, 2 * i + 2, 2 * i + 3);
            }
            painter.add(Shape::mesh(m));
        }
        painter.add(Shape::line(pts, Stroke::new(1.8, s.color)));
    }
}

/// The chip's power as one bar: cores and Arc graphics side by side, the rest of the chip after
/// them, and a mark at the chip limit. `scale` is the right end of the bar.
pub fn budget(ui: &mut Ui, w: f32, scale: f64, cpu: f64, gpu: f64, pkg: f64, limit: f64) -> egui::Response {
    let p = pal(ui);
    let h = 26.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h + 14.0), egui::Sense::hover());
    let bar = Rect::from_min_size(rect.min, vec2(w, h));
    let rad = (p.radius * 0.55).min(h / 2.0);
    let painter = ui.painter();
    painter.rect_filled(bar, rad, p.track);
    let x_of = |v: f64| bar.left() + (v / scale.max(1.0)).clamp(0.0, 1.0) as f32 * bar.width();
    let other = (pkg - cpu - gpu).max(0.0);
    let parts = [(cpu, dim(p.c_cpu, 0.85)), (gpu, dim(p.c_gpu, 0.85)), (other, rgba(255, 255, 255, 0.22))];
    let mut acc = 0.0;
    let clip = painter.with_clip_rect(bar);
    // one rounded shape for the whole fill, then the parts painted inside it
    let total_x = x_of(cpu + gpu + other);
    if total_x > bar.left() + 1.0 {
        for (v, c) in parts {
            if v <= 0.0 {
                continue;
            }
            let x0 = x_of(acc);
            acc += v;
            let x1 = x_of(acc);
            let r = Rect::from_min_max(pos2(x0, bar.top()), pos2(x1, bar.bottom()));
            let left = (x0 - bar.left()).abs() < 0.5;
            let right = (x1 - total_x).abs() < 0.5;
            let cr = egui::CornerRadius {
                nw: if left { rad as u8 } else { 0 },
                sw: if left { rad as u8 } else { 0 },
                ne: if right { rad as u8 } else { 0 },
                se: if right { rad as u8 } else { 0 },
            };
            clip.rect_filled(r, cr, c);
        }
    }
    painter.rect_stroke(bar, rad, Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    if limit > 0.0 && limit < scale {
        let x = x_of(limit);
        painter.line_segment([pos2(x, bar.top() - 3.0), pos2(x, bar.bottom() + 3.0)], Stroke::new(2.0, p.ink));
        painter.text(pos2(x, bar.bottom() + 3.0), egui::Align2::CENTER_TOP, format!("межа {limit:.0} Вт"), egui::FontId::proportional(11.5), p.ink2);
    }
    painter.text(pos2(bar.left(), bar.bottom() + 3.0), egui::Align2::LEFT_TOP, "0", egui::FontId::proportional(11.5), p.ink2);
    let near = limit > 0.0 && limit < scale && bar.right() - x_of(limit) < 80.0;
    if !near {
        painter.text(pos2(bar.right(), bar.bottom() + 3.0), egui::Align2::RIGHT_TOP, format!("{scale:.0} Вт"), egui::FontId::proportional(11.5), p.ink2);
    }
    resp
}

/// A coloured dot with text, for chart legends.
/// One widget of known size, so a wrapping row can move it to the next line as a whole.
pub fn key(ui: &mut Ui, color: Color32, text: &str) {
    let p = pal(ui);
    let font = egui::FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, p.ink2);
    let size = vec2(16.0 + galley.size().x, galley.size().y.max(16.0));
    let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().circle_filled(pos2(r.left() + 5.0, r.center().y), 4.0, color);
    ui.painter().galley(pos2(r.left() + 16.0, r.center().y - galley.size().y / 2.0), galley, p.ink2);
}

/// A small picture of a look for the theme picker.
pub fn swatch(kind: usize) -> Vec<(f32, Color32)> {
    let p = palette(kind);
    let f = Color32::from_rgb(p.field[0], p.field[1], p.field[2]);
    let mut v = vec![(0.0, f)];
    for (i, gl) in p.glows.iter().take(3).enumerate() {
        v.push((0.3 + 0.2 * i as f32, lerp(f, Color32::from_rgb(gl.color[0], gl.color[1], gl.color[2]), gl.op)));
    }
    v.push((1.0, f));
    v
}

/// Draw a swatch as a diagonal strip of the look's colours.
pub fn paint_swatch(ui: &Ui, rect: Rect, kind: usize) {
    let st = swatch(kind);
    let p = palette(kind);
    let (t0, h) = (rect.top(), rect.height());
    let (l0, w) = (rect.left(), rect.width());
    let n = 12;
    let mut g = Mesh::default();
    for j in 0..=n {
        for i in 0..=n {
            let x = l0 + w * i as f32 / n as f32;
            let y = t0 + h * j as f32 / n as f32;
            let t = (i as f32 / n as f32) * 0.35 + (j as f32 / n as f32) * 0.65;
            g.colored_vertex(pos2(x, y), stops(&st, 1.0 - t));
        }
    }
    let row = n as u32 + 1;
    for j in 0..n as u32 {
        for i in 0..n as u32 {
            let a = j * row + i;
            g.add_triangle(a, a + 1, a + row);
            g.add_triangle(a + 1, a + row + 1, a + row);
        }
    }
    let painter = ui.painter_at(rect);
    painter.add(Shape::mesh(g));
    for s in edge_shapes(&p, rect, 0.0) {
        ui.painter().add(s);
    }
}
