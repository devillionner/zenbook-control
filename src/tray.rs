//! Icon next to the clock: switch modes, open the window, quit.
use eframe::egui;
use std::sync::mpsc::{Receiver, channel};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub enum Msg {
    Mode(usize),
    Open,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    modes: Vec<CheckMenuItem>,
    rx: Receiver<Msg>,
    shown_mode: Option<usize>,
    shown_tip: String,
}

/// Colour of the icon for each mode: quiet, normal, game, maximum, energy saving.
fn mode_rgb(i: usize) -> [u8; 3] {
    match i {
        0 => [70, 170, 160],
        1 => [70, 140, 220],
        2 => [90, 185, 90],
        4 => [150, 115, 215],
        _ => [230, 120, 50],
    }
}

/// A round icon with a white "Z", in the colour of the mode.
pub fn icon_rgba(i: usize, size: u32) -> Vec<u8> {
    let [r, g, b] = mode_rgb(i);
    let s = size as f32;
    let k = s / 32.0;
    let mut px = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = ((fx - s / 2.0).powi(2) + (fy - s / 2.0).powi(2)).sqrt();
            let a = (s / 2.0 - d + 0.5).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            // "Z": top bar, bottom bar, diagonal (32 px design, scaled)
            let (ux, uy) = (fx / k, fy / k);
            let top = (9.0..12.0).contains(&uy) && (10.0..22.0).contains(&ux);
            let bot = (20.0..23.0).contains(&uy) && (10.0..22.0).contains(&ux);
            let diag = (11.0..21.0).contains(&uy) && (ux - (22.0 - (uy - 9.0) * 12.0 / 14.0)).abs() < 1.7;
            let o = ((y * size + x) * 4) as usize;
            let c = if top || bot || diag { [255, 255, 255] } else { [r, g, b] };
            px[o..o + 3].copy_from_slice(&c);
            px[o + 3] = (a * 255.0) as u8;
        }
    }
    px
}

fn icon(i: usize) -> Option<Icon> {
    Icon::from_rgba(icon_rgba(i, 32), 32, 32).ok()
}

impl Tray {
    /// Must run on the window's thread (it owns the message loop).
    pub fn new(names: &[String], ctx: egui::Context) -> Option<Tray> {
        let menu = Menu::new();
        let modes: Vec<CheckMenuItem> = names.iter().map(|n| CheckMenuItem::new(n, true, false, None)).collect();
        for m in &modes {
            menu.append(m).ok()?;
        }
        menu.append(&PredefinedMenuItem::separator()).ok()?;
        let open = MenuItem::new("Відкрити вікно", true, None);
        let quit = MenuItem::new("Вийти", true, None);
        menu.append(&open).ok()?;
        menu.append(&quit).ok()?;

        let (tx, rx) = channel();
        let ids: Vec<MenuId> = modes.iter().map(|m| m.id().clone()).collect();
        let (open_id, quit_id) = (open.id().clone(), quit.id().clone());
        let (tx2, ctx2) = (tx.clone(), ctx.clone());
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            let msg = if e.id == open_id {
                Some(Msg::Open)
            } else if e.id == quit_id {
                Some(Msg::Quit)
            } else {
                ids.iter().position(|i| *i == e.id).map(Msg::Mode)
            };
            if let Some(m) = msg {
                let _ = tx.send(m);
                ctx.request_repaint();
            }
        })));
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            let open = matches!(
                e,
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                    | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
            );
            if open {
                let _ = tx2.send(Msg::Open);
                ctx2.request_repaint();
            }
        }));

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Zenbook Control")
            .with_icon(icon(1)?)
            .build()
            .ok()?;
        Some(Tray { icon, modes, rx, shown_mode: None, shown_tip: String::new() })
    }

    pub fn poll(&self) -> Vec<Msg> {
        self.rx.try_iter().collect()
    }

    /// Show the current mode (tick in the menu, icon colour) and a short status on hover.
    pub fn show(&mut self, mode: usize, tip: String) {
        if self.shown_mode != Some(mode) {
            for (i, m) in self.modes.iter().enumerate() {
                m.set_checked(i == mode);
            }
            let _ = self.icon.set_icon(icon(mode));
            self.shown_mode = Some(mode);
        }
        if tip != self.shown_tip {
            let _ = self.icon.set_tooltip(Some(&tip));
            self.shown_tip = tip;
        }
    }
}
