//! macOS system menus. Run editor commands after AppKit finishes menu tracking.

use crate::edit::{Command as EditCommand, COMMANDS as EDIT_COMMANDS};
use crate::project_ui::{recent_project_label, Command, COMMANDS};
use crate::view_ui::{ViewCommand, VIEW_COMMANDS};
use eframe::egui::{self, Key};
use muda::{
    accelerator::{Accelerator, Code, Modifiers},
    AboutMetadata, CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use std::{path::PathBuf, sync::mpsc};

const QUIT: &str = "oxylayer.quit";
const RECENT_PREFIX: &str = "oxylayer.recent.";

pub(super) enum Action {
    File(Command),
    Size(crate::sizing::SizeCommand),
    Edit(EditCommand),
    Recent(PathBuf),
    View(ViewCommand),
    Quit,
}

pub(super) struct NativeMenu {
    _menu: Menu,
    events: mpsc::Receiver<Action>,
    recent: Submenu,
    recent_paths: Vec<PathBuf>,
    layers: CheckMenuItem,
    inspector: CheckMenuItem,
    gpu: CheckMenuItem,
    overlays: [CheckMenuItem; 3],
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
        let recent = Submenu::new("Recent Projects", false);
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
            if matches!(command, Command::Open) {
                file.append(&recent)?;
            }
        }

        let edit = Submenu::new("Edit", true);
        // Keep key equivalents in egui so text fields retain native editing.
        for command in EDIT_COMMANDS {
            if command.starts_group() {
                edit.append(&PredefinedMenuItem::separator())?;
            }
            edit.append(&MenuItem::with_id(
                command.label(),
                command.label(),
                true,
                None,
            ))?;
        }

        let image = Submenu::new("Image", true);
        for command in crate::sizing::COMMANDS {
            let label = command.label();
            image.append(&MenuItem::with_id(label, label, true, None))?;
        }
        let view = Submenu::new("View", true);
        let layers = CheckMenuItem::with_id("Layers", "Layers", true, true, None);
        let inspector = CheckMenuItem::with_id("Inspector", "Inspector", true, true, None);
        let label = ViewCommand::GpuPreview.label();
        let gpu = CheckMenuItem::with_id(label, label, true, false, None);
        let overlay = |command: ViewCommand| {
            let label = command.label();
            CheckMenuItem::with_id(label, label, true, false, None)
        };
        let overlays = [
            overlay(ViewCommand::Rulers),
            overlay(ViewCommand::Grid),
            overlay(ViewCommand::Guides),
        ];
        for command in VIEW_COMMANDS {
            match command {
                ViewCommand::Rulers => {
                    view.append(&PredefinedMenuItem::separator())?;
                    view.append(&overlays[0])?;
                }
                ViewCommand::Grid => view.append(&overlays[1])?,
                ViewCommand::Guides => view.append(&overlays[2])?,
                ViewCommand::Layers => {
                    view.append(&PredefinedMenuItem::separator())?;
                    view.append(&layers)?;
                }
                ViewCommand::Inspector => view.append(&inspector)?,
                ViewCommand::GpuPreview => view.append(&gpu)?,
                _ => {
                    let label = command.label();
                    view.append(&MenuItem::with_id(label, label, true, None))?;
                }
            }
        }

        let window = Submenu::new("Window", true);
        window.append_items(&[
            &PredefinedMenuItem::minimize(None),
            &PredefinedMenuItem::maximize(Some("Zoom")),
            &PredefinedMenuItem::fullscreen(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::bring_all_to_front(None),
        ])?;
        menu.append_items(&[&app, &file, &edit, &image, &view, &window])?;

        let (sender, events) = mpsc::channel();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = if event.id.0 == QUIT {
                Some(Action::Quit)
            } else if let Some(path) = event.id.0.strip_prefix(RECENT_PREFIX) {
                Some(Action::Recent(PathBuf::from(path)))
            } else if let Some(command) =
                EDIT_COMMANDS.into_iter().find(|c| c.label() == event.id.0)
            {
                Some(Action::Edit(command))
            } else if let Some(command) = crate::sizing::COMMANDS
                .into_iter()
                .find(|c| c.label() == event.id.0)
            {
                Some(Action::Size(command))
            } else if let Some(command) = VIEW_COMMANDS
                .into_iter()
                .find(|command| command.label() == event.id.0)
            {
                Some(Action::View(command))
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
            recent,
            recent_paths: Vec::new(),
            layers,
            inspector,
            gpu,
            overlays,
        })
    }

    pub(super) fn sync(
        &mut self,
        paths: &[PathBuf],
        layers: bool,
        inspector: bool,
        gpu: bool,
        options: crate::layout::Options,
    ) {
        for (item, visible) in
            self.overlays
                .iter()
                .zip([options.rulers, options.grid, options.guides])
        {
            if item.is_checked() != visible {
                item.set_checked(visible);
            }
        }
        if self.gpu.is_checked() != gpu {
            self.gpu.set_checked(gpu);
        }
        if self.layers.is_checked() != layers {
            self.layers.set_checked(layers);
        }
        if self.inspector.is_checked() != inspector {
            self.inspector.set_checked(inspector);
        }
        if self.recent_paths == paths {
            return;
        }
        while self.recent.remove_at(0).is_some() {}
        for path in paths {
            let id = format!("{RECENT_PREFIX}{}", path.display());
            let _ = self.recent.append(&MenuItem::with_id(
                id,
                recent_project_label(path, paths),
                true,
                None,
            ));
        }
        self.recent.set_enabled(!paths.is_empty());
        self.recent_paths = paths.to_vec();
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
        Key::P => Code::KeyP,
        Key::S => Code::KeyS,
        Key::E => Code::KeyE,
        Key::W => Code::KeyW,
        _ => unreachable!("file command without a macOS key mapping"),
    };
    Accelerator::new(modifiers, code)
}
