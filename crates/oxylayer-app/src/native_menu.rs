//! macOS system menus. Run editor commands after AppKit finishes menu tracking.

use crate::project_ui::{Command, COMMANDS};
use eframe::egui::{self, Key};
use muda::{
    accelerator::{Accelerator, Code, Modifiers},
    AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use std::sync::mpsc;

const QUIT: &str = "oxylayer.quit";

pub(super) enum Action {
    File(Command),
    Quit,
}

pub(super) struct NativeMenu {
    _menu: Menu,
    events: mpsc::Receiver<Action>,
}

impl NativeMenu {
    pub(super) fn install(ctx: &egui::Context) -> muda::Result<Self> {
        let menu = Menu::new();
        let app = Submenu::new("OxyLayer", true);
        app.append_items(&[
            &PredefinedMenuItem::about(
                Some("About OxyLayer"),
                Some(AboutMetadata {
                    name: Some("OxyLayer".into()),
                    version: Some(env!("CARGO_PKG_VERSION").into()),
                    ..Default::default()
                }),
            ),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Hide OxyLayer")),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(
                QUIT,
                "Quit OxyLayer",
                true,
                Some(Accelerator::new(Modifiers::META, Code::KeyQ)),
            ),
        ])?;

        let file = Submenu::new("File", true);
        for command in COMMANDS {
            if command.starts_group() {
                file.append(&PredefinedMenuItem::separator())?;
            }
            let label = command.label();
            file.append(&MenuItem::with_id(
                label,
                label,
                true,
                Some(file_accelerator(command)),
            ))?;
        }

        let window = Submenu::new("Window", true);
        window.append_items(&[
            &PredefinedMenuItem::minimize(None),
            &PredefinedMenuItem::maximize(Some("Zoom")),
            &PredefinedMenuItem::fullscreen(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::bring_all_to_front(None),
        ])?;
        menu.append_items(&[&app, &file, &window])?;

        let (sender, events) = mpsc::channel();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = if event.id.0 == QUIT {
                Some(Action::Quit)
            } else {
                COMMANDS
                    .into_iter()
                    .find(|command| command.label() == event.id.0)
                    .map(Action::File)
            };
            if action.is_some_and(|action| sender.send(action).is_ok()) {
                ctx.request_repaint();
            }
        }));
        menu.init_for_nsapp();
        window.set_as_windows_menu_for_nsapp();
        Ok(Self {
            _menu: menu,
            events,
        })
    }

    pub(super) fn next_action(&self) -> Option<Action> {
        self.events.try_recv().ok()
    }
}

fn file_accelerator(command: Command) -> Accelerator {
    let shortcut = command.shortcut();
    let mut modifiers = Modifiers::META;
    if shortcut.modifiers.shift {
        modifiers |= Modifiers::SHIFT;
    }
    let code = match shortcut.logical_key {
        Key::N => Code::KeyN,
        Key::O => Code::KeyO,
        Key::S => Code::KeyS,
        Key::E => Code::KeyE,
        _ => unreachable!("file command without a macOS key mapping"),
    };
    Accelerator::new(modifiers, code)
}
