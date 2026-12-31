//! Colours, fonts and small drawing helpers of the window.
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::sync::Arc;

/// State colours: only for state, never for decoration.
pub const WARN: Color32 = Color32::from_rgb(242, 201, 76);
pub const HOT: Color32 = Color32::from_rgb(255, 104, 72);
pub const CPU: Color32 = Color32::from_rgb(240, 138, 75);
pub const GPU: Color32 = Color32::from_rgb(127, 178, 255);
pub const REST: Color32 = Color32::from_rgb(139, 145, 140);

/// On battery the field is always the darker one: the screen is OLED, light pixels cost energy.
/// One half of the window: field, text on it, bar track, field and text while it is not in use.
type Half = [u32; 5];

struct Theme {
    name: &'static str,
    battery: Half,
    mains: Half,
    /// accents of the dark pages on battery and on the charger
    accent: [u32; 2],
    /// night, button, button hover, track, line, edge, switch
    dark: [u32; 7],
}

const THEMES: [Theme; 8] = [
    Theme { name: "Графіт", battery: [0x2d3239, 0xeef2f6, 0x434a53, 0x15171a, 0xaab2bb], mains: [0xdde3ea, 0x14181d, 0xb7c0ca, 0x17191c, 0xc3cad2], accent: [0xcfd8e2, 0xdde3ea], dark: [0x0e1012, 0x22262b, 0x31363d, 0x22262b, 0x252a2f, 0x555d67, 0x3a4149] },
    Theme { name: "Індиго", battery: [0x1d2650, 0xcdd8ff, 0x303d78, 0x0f121f, 0x9ba7d4], mains: [0x4058e0, 0xf3f5ff, 0x2c3fae, 0x10142a, 0xa9b5ea], accent: [0xa9baff, 0x8ea2ff], dark: [0x0a0c15, 0x1c2135, 0x2a314e, 0x1c2135, 0x1f253a, 0x4d5780, 0x343c5c] },
    Theme { name: "Глибина", battery: [0x0f3b42, 0xb4f0ee, 0x1b5a63, 0x0b1516, 0x8dbcbc], mains: [0x0f7680, 0xf0ffff, 0x0a545c, 0x0c1819, 0x9acdd0], accent: [0x8fe3e0, 0x5cc9d2], dark: [0x090f10, 0x1a2526, 0x283637, 0x1a2526, 0x1e2a2b, 0x4a5d5e, 0x304142] },
    Theme { name: "Кава з молоком", battery: [0x4a3020, 0xf3e6d8, 0x6b4a35, 0x1f1711, 0xe3cdb8], mains: [0xeadccc, 0x2b1b0e, 0xcdb8a1, 0x1d1814, 0xe0d3c5], accent: [0xd3a374, 0xeadccc], dark: [0x12100d, 0x2a2520, 0x3c352e, 0x2a2520, 0x2d2822, 0x635749, 0x453c33] },
    Theme { name: "Небо й волошка", battery: [0x233f8f, 0xdce8ff, 0x3a5ab8, 0x131828, 0xc8d4f7], mains: [0xd0e0ff, 0x0a1f52, 0xa3bff5, 0x151a24, 0xd0dbf0], accent: [0x91abff, 0xd0e0ff], dark: [0x0f1116, 0x242832, 0x333947, 0x242832, 0x272b35, 0x58617a, 0x3b4355] },
    Theme { name: "Бузок і фіалка", battery: [0x472a85, 0xe9deff, 0x6243ab, 0x1a1328, 0xd9c8f7], mains: [0xdfd0ff, 0x240a52, 0xbfa5f5, 0x1b1624, 0xdcd2f0], accent: [0xb993ff, 0xdfd0ff], dark: [0x110f16, 0x292432, 0x3a3347, 0x292432, 0x2c2735, 0x61587a, 0x433b55] },
    Theme { name: "Сакура й вишня", battery: [0x7d2a48, 0xffdbe6, 0xa04465, 0x241416, 0xf4cdd1], mains: [0xffc9d9, 0x3f0820, 0xf2a0ba, 0x23161b, 0xf0d2db], accent: [0xff7687, 0xffc9d9], dark: [0x141012, 0x2f2529, 0x43343a, 0x2f2529, 0x32272b, 0x6d5860, 0x4b3b41] },
    Theme { name: "Вечірня сакура", battery: [0x4d1230, 0xffbdd2, 0x6f2147, 0x13090e, 0xc993a8], mains: [0x97193a, 0xffe6ea, 0x6d0d27, 0x16090c, 0xd49aa4], accent: [0xff9dbd, 0xff8398], dark: [0x0b0608, 0x22151b, 0x33212a, 0x22151b, 0x271920, 0x5c4450, 0x3d2a33] },
];

pub const COUNT: usize = THEMES.len();

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub fn name(i: usize) -> &'static str {
    THEMES[i.min(COUNT - 1)].name
}

/// The two field colours, for the picker.
pub fn sample(i: usize) -> (Color32, Color32) {
    let t = &THEMES[i.min(COUNT - 1)];
    (hex(t.battery[0]), hex(t.mains[0]))
}

/// Colours in use now. An array, so that a change of theme can fade from one to the other.
#[derive(Clone, Copy, PartialEq)]
pub struct Pal([Color32; 18]);

impl Pal {
    pub fn new(i: usize, ac: bool) -> Pal {
        let t = &THEMES[i.min(COUNT - 1)];
        let mut c = [Color32::BLACK; 18];
        for k in 0..5 {
            c[k] = hex(t.battery[k]);
            c[5 + k] = hex(t.mains[k]);
        }
        c[10] = hex(t.accent[ac as usize]);
        for k in 0..7 {
            c[11 + k] = hex(t.dark[k]);
        }
        Pal(c)
    }

    /// One step from `self` towards `to`. True when it got there.
    pub fn step(&mut self, to: &Pal, k: f32) -> bool {
        let mut done = true;
        for (a, b) in self.0.iter_mut().zip(to.0) {
            let n = mix(*a, b, k);
            // rounding would stop just before the end
            *a = if n == *a { b } else { n };
            done &= *a == b;
        }
        done
    }

    /// Field, text, bar, resting field, resting text of a half.
    pub fn half(&self, mains: bool) -> [Color32; 5] {
        let o = if mains { 5 } else { 0 };
        std::array::from_fn(|k| self.0[o + k])
    }
    pub fn accent(&self) -> Color32 {
        self.0[10]
    }
    pub fn night(&self) -> Color32 {
        self.0[11]
    }
    pub fn btn(&self) -> Color32 {
        self.0[12]
    }
    pub fn hover(&self) -> Color32 {
        self.0[13]
    }
    pub fn track(&self) -> Color32 {
        self.0[14]
    }
    pub fn line(&self) -> Color32 {
        self.0[15]
    }
    pub fn edge(&self) -> Color32 {
        self.0[16]
    }
    pub fn switch(&self) -> Color32 {
        self.0[17]
    }
}

pub const INK: Color32 = Color32::from_rgb(0xf3, 0xef, 0xe6);
pub const DIM: Color32 = Color32::from_rgb(0xb4, 0xb6, 0xae);
pub const KNOB: Color32 = Color32::from_rgb(0xd9, 0xdc, 0xd4);

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Onest (SIL Open Font License, see assets/Onest-LICENSE.txt), egui's own fonts for the rest.
pub fn setup(ctx: &egui::Context) {
    let mut d = FontDefinitions::default();
    let rest = d.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, bytes, family) in [
        ("onest", &include_bytes!("../assets/Onest-500.ttf")[..], FontFamily::Proportional),
        ("onest-bold", &include_bytes!("../assets/Onest-700.ttf")[..], FontFamily::Name("bold".into())),
    ] {
        d.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut f = vec![name.to_string()];
        f.extend(rest.iter().cloned());
        d.families.insert(family, f);
    }
    ctx.set_fonts(d);
    ctx.set_theme(egui::Theme::Dark);
}

/// egui's own widgets (text field, tooltips, scroll bar) in the colours of the theme.
pub fn visuals(ctx: &egui::Context, p: &Pal) {
    let p = *p;
    ctx.all_styles_mut(move |s| {
        for (_, f) in s.text_styles.iter_mut() {
            *f = font(15.0);
        }
        s.spacing.item_spacing = egui::vec2(0.0, 0.0);
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.override_text_color = Some(INK);
        v.panel_fill = p.night();
        v.window_fill = p.btn();
        v.window_stroke = Stroke::new(1.0, p.edge());
        v.menu_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = p.night();
        v.selection.bg_fill = p.accent().gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, p.accent());
        v.text_cursor.stroke = Stroke::new(2.0, p.accent());
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.bg_fill = p.edge();
            w.weak_bg_fill = p.btn();
            w.fg_stroke = Stroke::new(1.0, p.edge());
        }
    });
}
