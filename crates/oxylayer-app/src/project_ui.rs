use crate::OxyLayerApp;
use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers};
use oxylayer_core::{Document, PixelBuffer};
use oxylayer_io::{ImageCodec, Project, ProjectFile};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub(super) enum Command {
    New,
    Open,
    Save,
    SaveAs,
    ExportPng,
}

pub(super) const COMMANDS: [Command; 5] = [
    Command::New,
    Command::Open,
    Command::Save,
    Command::SaveAs,
    Command::ExportPng,
];

impl Command {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Open => "Open…",
            Self::Save => "Save",
            Self::SaveAs => "Save As…",
            Self::ExportPng => "Export PNG…",
        }
    }

    pub(super) fn starts_group(self) -> bool {
        matches!(self, Self::Save | Self::ExportPng)
    }

    pub(super) fn shortcut(self) -> KeyboardShortcut {
        let mut modifiers = Modifiers::COMMAND;
        let key = match self {
            Self::New => Key::N,
            Self::Open => Key::O,
            Self::Save => Key::S,
            Self::SaveAs => {
                modifiers |= Modifiers::SHIFT;
                Key::S
            }
            Self::ExportPng => Key::E,
        };
        KeyboardShortcut::new(modifiers, key)
    }
}

impl OxyLayerApp {
    pub(super) fn file_menu(&mut self, ui: &mut egui::Ui) {
        ui.scope(|ui| {
            style_file_menu(ui.style_mut());
            let config = egui::menu::MenuConfig::new().style(style_file_menu);
            egui::menu::MenuButton::new("File")
                .config(config)
                .ui(ui, |ui| {
                    for command in COMMANDS {
                        if command.starts_group() {
                            ui.separator();
                        }
                        let shortcut = ui.ctx().format_shortcut(&command.shortcut());
                        if ui
                            .add(egui::Button::new(command.label()).shortcut_text(shortcut))
                            .clicked()
                        {
                            ui.close();
                            self.run_file_command(command, ui.ctx());
                        }
                    }
                });
        });
    }

    pub(super) fn file_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }

        // Save As is matched first because command shortcuts allow extra modifiers.
        for command in COMMANDS.into_iter().rev() {
            if ctx.input_mut(|input| input.consume_shortcut(&command.shortcut())) {
                self.run_file_command(command, ctx);
                break;
            }
        }
    }

    pub(super) fn confirm_close(&mut self, ctx: &egui::Context) {
        if self.close_confirmed || !ctx.input(|input| input.viewport().close_requested()) {
            return;
        }
        if self.has_unsaved_changes() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.confirm_discard() {
                self.close_confirmed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn quit_from_menu(&mut self, ctx: &egui::Context) {
        if self.confirm_discard() {
            self.close_confirmed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(super) fn run_file_command(&mut self, command: Command, ctx: &egui::Context) {
        match command {
            Command::New => {
                if self.confirm_discard() {
                    self.replace_project(
                        Project::from_image("Untitled", PixelBuffer::new(900, 900)),
                        None,
                    );
                    self.status_message = "New transparent canvas".into();
                }
            }
            Command::Open => {
                if let Some(path) = self
                    .file_dialog()
                    .add_filter(
                        "OxyLayer projects and images",
                        &["oxy", "png", "jpg", "jpeg", "webp", "tiff", "tif", "bmp"],
                    )
                    .pick_file()
                {
                    if self.confirm_discard() {
                        let max_size = ctx.input(|input| input.max_texture_side);
                        self.open_path(&path, max_size);
                    }
                }
            }
            Command::Save | Command::SaveAs => {
                let path = match command {
                    Command::Save if self.project_path.is_some() => self.project_path.clone(),
                    _ => self.choose_save_path("OxyLayer project", "oxy"),
                };
                if let Some(path) = path {
                    self.save_path(&path);
                }
            }
            Command::ExportPng => {
                if let Some(path) = self.choose_save_path("PNG image", "png") {
                    self.export_png(&path);
                }
            }
        }
    }

    fn file_dialog(&self) -> FileDialog {
        let dialog = FileDialog::new();
        match self.project_path.as_deref().and_then(Path::parent) {
            Some(directory) => dialog.set_directory(directory),
            None => dialog,
        }
    }

    fn choose_save_path(&mut self, label: &str, extension: &str) -> Option<PathBuf> {
        let path = self
            .file_dialog()
            .add_filter(label, &[extension])
            .set_file_name(format!("{}.{}", self.document.title, extension))
            .save_file()?;

        if path.extension().is_some() {
            if is_extension(&path, extension) {
                return Some(path);
            }
            self.status_message = format!("Choose a .{extension} filename");
            return None;
        }
        let path = path.with_extension(extension);
        if path.exists()
            && MessageDialog::new()
                .set_level(MessageLevel::Warning)
                .set_title("Replace existing file?")
                .set_description(path.display().to_string())
                .set_buttons(MessageButtons::YesNo)
                .show()
                != MessageDialogResult::Yes
        {
            return None;
        }
        Some(path)
    }

    fn has_unsaved_changes(&self) -> bool {
        self.document != self.saved_project.document || self.effects != self.saved_project.effects
    }

    fn confirm_discard(&self) -> bool {
        !self.has_unsaved_changes()
            || MessageDialog::new()
                .set_level(MessageLevel::Warning)
                .set_title("Discard unsaved changes?")
                .set_description("Choose No to return to the document and save your changes.")
                .set_buttons(MessageButtons::YesNo)
                .show()
                == MessageDialogResult::Yes
    }

    pub(super) fn open_path(&mut self, path: &Path, max_size: usize) {
        let is_project = is_extension(path, "oxy");
        let project = if is_project {
            ProjectFile::load_project(path)
        } else {
            ImageCodec::load_image(path).map(|buffer| {
                let title = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Untitled");
                Project::from_image(title, buffer)
            })
        };
        match project {
            Ok(project) if renderable(&project.document, max_size) => {
                self.replace_project(project, is_project.then(|| path.to_owned()));
                self.status_message = format!("Opened {}", path.display());
            }
            Ok(_) => {
                self.status_message =
                    format!("Cannot open this canvas at the current texture limit ({max_size} px)")
            }
            Err(error) => {
                self.status_message = format!("Could not open {}. {error}", path.display())
            }
        }
    }

    fn replace_project(&mut self, project: Project, path: Option<PathBuf>) {
        self.document = project.document.clone();
        self.effects = project.effects.clone();
        self.saved_project = project;
        self.project_path = path;
        self.history.clear();
        self.pan = egui::Vec2::ZERO;
        self.fit_canvas = true;
        self.last_mouse_pos = None;
        self.brush_residual_dist = 0.0;
        self.needs_recomposite = true;
    }

    pub(super) fn save_path(&mut self, path: &Path) {
        let project = Project {
            document: self.document.clone(),
            effects: self.effects.clone(),
        };
        match ProjectFile::save_project(&project, path) {
            Ok(()) => {
                self.saved_project = project;
                self.project_path = Some(path.to_owned());
                self.status_message = format!("Saved {}", path.display());
            }
            Err(error) => {
                self.status_message = format!("Could not save {}. {error}", path.display())
            }
        }
    }

    pub(super) fn export_png(&mut self, path: &Path) {
        let image = self.effects.render(&self.document);
        match ImageCodec::save_png(&image, path) {
            Ok(()) => self.status_message = format!("Exported {}", path.display()),
            Err(error) => {
                self.status_message = format!("Could not export {}. {error}", path.display())
            }
        }
    }
}

// OxyCharacter's menu palette, applied locally so the editing workspace keeps its theme.
fn style_file_menu(style: &mut egui::Style) {
    let text = Color32::from_rgb(224, 229, 236);
    let accent = Color32::from_rgb(224, 122, 79);
    let hover = Color32::from_rgb(43, 51, 64);

    egui::menu::menu_style(style);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.button_padding = egui::vec2(8.0, 3.0);
    style.spacing.interact_size.y = 20.0;
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));

    let visuals = &mut style.visuals;
    visuals.window_fill = Color32::from_rgb(25, 30, 39);
    visuals.window_stroke = egui::Stroke::new(1.0, Color32::from_rgb(51, 62, 76));
    visuals.menu_corner_radius = egui::CornerRadius::same(4);
    visuals.widgets.noninteractive.bg_stroke = visuals.window_stroke;
    visuals.widgets.inactive.fg_stroke.color = text;
    visuals.widgets.hovered.weak_bg_fill = hover;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, accent.linear_multiply(0.65));
    visuals.widgets.active.weak_bg_fill = hover;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, accent);
    visuals.widgets.open.weak_bg_fill = hover;
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(4);
        widget.expansion = 0.0;
    }
}

fn is_extension(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(expected))
}

fn renderable(document: &Document, max_size: usize) -> bool {
    let width = document.width as usize;
    let height = document.height as usize;
    width > 0
        && height > 0
        && width <= max_size
        && height <= max_size
        && width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .is_some()
}
