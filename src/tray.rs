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

/// Ready pictures, 32x32 RGBA one after another: quiet, normal, game, energy saving, maximum.
/// The same bolt as the program's own icon, in the colour of the mode.
const PICTURES: &[u8] = include_bytes!("../assets/icon/tray32.rgba");
const ONE: usize = 32 * 32 * 4;

/// The program's own icon, 64x64 RGBA.
pub const APP: &[u8] = include_bytes!("../assets/icon/app64.rgba");

fn icon(i: usize) -> Option<Icon> {
    let k = match i {
        0..=2 => i,
        4 => 3,
        _ => 4,
    };
    Icon::from_rgba(PICTURES[k * ONE..(k + 1) * ONE].to_vec(), 32, 32).ok()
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
