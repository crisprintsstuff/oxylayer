use crate::OxyLayerApp;
use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers};
use oxylayer_core::Document;
use oxylayer_io::{ImageCodec, Project, ProjectFile};
use rfd::{FileDialog, MessageButtons, MessageDialogResult, MessageLevel};
use std::path::{Path, PathBuf};

pub(super) const RECENT_PROJECTS_KEY: &str = "recent_projects";
pub(super) const RECENT_PROJECTS_LIMIT: usize = 8;

const SAVE: &str = "Save";
const DISCARD: &str = "Discard";

#[derive(Debug, PartialEq)]
enum Unsaved {
    Save,
    Discard,
    Cancel,
}

/// Windows message boxes ignore custom labels. They show Yes, No and Cancel
/// and return those answers instead of the label.
fn unsaved_choice(result: &MessageDialogResult) -> Unsaved {
    match result {
        MessageDialogResult::Yes => Unsaved::Save,
        MessageDialogResult::No => Unsaved::Discard,
        MessageDialogResult::Custom(label) if label == SAVE => Unsaved::Save,
        MessageDialogResult::Custom(label) if label == DISCARD => Unsaved::Discard,
        _ => Unsaved::Cancel,
    }
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    New,
    Open,
    Place,
    Save,
    SaveAs,
    Export,
    Close,
}

pub(super) const COMMANDS: [Command; 7] = [
    Command::New,
    Command::Open,
    Command::Place,
    Command::Save,
    Command::SaveAs,
    Command::Export,
    Command::Close,
];

impl Command {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Open => "Open…",
            Self::Place => "Place Image…",
            Self::Save => "Save",
            Self::SaveAs => "Save As…",
            Self::Export => "Export…",
            Self::Close => "Close Tab",
        }
    }

    pub(super) fn starts_group(self) -> bool {
        matches!(self, Self::Save | Self::Export)
    }

    pub(super) fn shortcut(self) -> KeyboardShortcut {
        let mut modifiers = Modifiers::COMMAND;
        let key = match self {
            Self::New => Key::N,
            Self::Open => Key::O,
            Self::Place => {
                modifiers |= Modifiers::SHIFT;
                Key::P
            }
            Self::Save => Key::S,
            Self::SaveAs => {
                modifiers |= Modifiers::SHIFT;
                Key::S
            }
            Self::Export => Key::E,
            Self::Close => Key::W,
        };
        KeyboardShortcut::new(modifiers, key)
    }
}

impl OxyLayerApp {
    pub(super) fn file_menu(&mut self, ui: &mut egui::Ui) {
        styled_menu(ui, "File", |ui| {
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
                if matches!(command, Command::Open) {
                    let mut recent = None;
                    ui.add_enabled_ui(!self.recent_projects.is_empty(), |ui| {
                        ui.menu_button("Recent Projects", |ui| {
                            for path in &self.recent_projects {
                                if ui
                                    .add(
                                        egui::Button::new(recent_project_label(
                                            path,
                                            &self.recent_projects,
                                        ))
                                        .truncate(),
                                    )
                                    .on_hover_text(path.display().to_string())
                                    .clicked()
                                {
                                    recent = Some(path.clone());
                                    ui.close();
                                }
                            }
                        });
                    });
                    if let Some(path) = recent {
                        ui.close();
                        self.open_document(&path, ui.ctx());
                    }
                }
            }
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
        if !self.close_confirmed
            && ctx.input(|input| input.viewport().close_requested())
            && (self.has_unsaved_changes() || self.tabs.others.iter().any(|t| t.dirty()))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.quit_from_menu(ctx);
        }
    }

    pub(super) fn quit_from_menu(&mut self, ctx: &egui::Context) {
        if self.confirm_all_tabs() {
            self.close_confirmed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(super) fn run_file_command(&mut self, command: Command, ctx: &egui::Context) {
        match command {
            Command::New => self.new_canvas = Some(crate::placement::CanvasSettings::default()),
            Command::Close => self.close_tab(),
            Command::Place => self.choose_image(false),
            Command::Open => {
                if let Some(path) = self
                    .file_dialog()
                    .add_filter(
                        "OxyLayer projects and images",
                        &[
                            "oxy", "png", "jpg", "jpeg", "webp", "tiff", "tif", "bmp", "eps",
                            "epsi", "svg",
                        ],
                    )
                    .pick_file()
                {
                    self.open_document(&path, ctx);
                }
            }
            Command::Save => {
                self.save_current();
            }
            Command::SaveAs => {
                if let Some(path) = self.choose_save_path("OxyLayer project", "oxy") {
                    self.save_path(&path);
                }
            }
            Command::Export => self.export = Some(Default::default()),
        }
    }

    pub(super) fn file_dialog(&self) -> FileDialog {
        let dialog = FileDialog::new();
        match self.project_path.as_deref().and_then(Path::parent) {
            Some(directory) => dialog.set_directory(directory),
            None => dialog,
        }
    }

    pub(super) fn choose_save_path(&mut self, label: &str, extension: &str) -> Option<PathBuf> {
        self.choose_named_path(label, extension, None)
    }

    pub(super) fn choose_named_path(
        &mut self,
        label: &str,
        extension: &str,
        name: Option<&str>,
    ) -> Option<PathBuf> {
        let path = self
            .file_dialog()
            .add_filter(label, &[extension])
            .set_file_name(format!(
                "{}.{extension}",
                name.unwrap_or_else(|| self.project_name())
            ))
            .save_file()?;

        if path.extension().is_some() {
            if is_extension(&path, extension) || (extension == "jpg" && is_extension(&path, "jpeg"))
            {
                return Some(path);
            }
            self.status_message = format!("Choose a .{extension} filename");
            return None;
        }
        let path = path.with_extension(extension);
        if path.exists()
            && self
                .message_dialog
                .clone()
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

    pub(super) fn project_name(&self) -> &str {
        self.project_path
            .as_deref()
            .and_then(Path::file_stem)
            .and_then(|name| name.to_str())
            .unwrap_or(&self.document.title)
    }

    pub(super) fn has_unsaved_changes(&self) -> bool {
        self.backup.recovered || self.document_dirty || self.effects != self.saved_project.effects
    }

    pub(super) fn can_leave_project(&mut self) -> bool {
        if !self.has_unsaved_changes() {
            return true;
        }
        let choice = self
            .message_dialog
            .clone()
            .set_level(MessageLevel::Warning)
            .set_title("Save changes?")
            .set_description(format!("Save your changes to {}?", self.project_name()))
            .set_buttons(MessageButtons::YesNoCancelCustom(
                SAVE.into(),
                DISCARD.into(),
                "Cancel".into(),
            ))
            .show();
        match unsaved_choice(&choice) {
            Unsaved::Save => self.save_current(),
            Unsaved::Discard => true,
            Unsaved::Cancel => false,
        }
    }

    fn save_current(&mut self) -> bool {
        let path = self
            .project_path
            .clone()
            .or_else(|| self.choose_save_path("OxyLayer project", "oxy"));
        path.is_some_and(|path| self.save_path(&path))
    }

    pub(super) fn open_document(&mut self, path: &Path, ctx: &egui::Context) {
        self.open_path(path, ctx.input(|input| input.max_texture_side));
    }

    fn remember_project(&mut self, path: &Path) {
        if path.to_str().is_some() {
            self.recent_projects.retain(|recent| recent != path);
            self.recent_projects.insert(0, path.to_owned());
            self.recent_projects.truncate(RECENT_PROJECTS_LIMIT);
            #[cfg(target_os = "macos")]
            self.sync_platform_menu();
        }
    }

    pub(super) fn open_path(&mut self, path: &Path, max_size: usize) {
        let is_project = is_extension(path, "oxy");
        if is_project && self.focus_open_project(path) {
            return;
        }
        let mut source = None;
        let project = if is_project {
            ProjectFile::load_project(path)
        } else {
            ImageCodec::open_image(path).map(|(project, kind)| {
                source = kind;
                project
            })
        };
        match project {
            Ok(project) if renderable(&project.document, max_size) => {
                self.open_tab(project, is_project.then(|| path.to_owned()));
                if is_project {
                    self.remember_project(path);
                }
                self.status_message = if let Some(kind @ ("EPS artwork" | "SVG artwork")) = source {
                    format!("Imported {kind} · {} layers", self.document.layer_count())
                } else if let Some(kind) = source {
                    format!("Imported {kind} as a raster layer")
                } else {
                    format!("Opened {}", path.display())
                };
                let missing = self.document.layers.iter().filter(|layer| {
                    matches!(&layer.kind, oxylayer_core::LayerKind::Text(t) if t.missing_font())
                }).count();
                if missing > 0 {
                    self.status_message = format!("Missing fonts · {missing} text layer(s) using bundled substitutes. Select Text to replace.");
                }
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

    pub(super) fn replace_project(&mut self, project: Project, path: Option<PathBuf>) {
        self.brush_settings.is_eraser = false;
        self.rendered = None;
        self.document = project.document.clone();
        self.effects = project.effects.clone();
        self.saved_project = project;
        self.project_path = path;
        self.document_dirty = false;
        self.history.clear();
        self.select = Default::default();
        self.browser = Default::default();
        self.enhance = Default::default();
        self.design = Default::default();
        self.crop = Default::default();
        self.thumbnails.clear();
        self.mask_previews.clear();
        self.gesture = None;
        self.editing_control = false;
        self.active_tool = crate::ActiveTool::Arrange;
        self.pan = egui::Vec2::ZERO;
        self.canvas_zoom = crate::view_ui::CanvasZoom::Fit;
        self.navigation = Default::default();
        self.layer_rename = None;
        self.retouch.reset_source();
        self.cancel_gradient();
        self.cancel_move();
        self.painting = None;
        self.line_anchor = None;
        self.needs_recomposite = true;
    }

    fn save_path(&mut self, path: &Path) -> bool {
        if self
            .tabs
            .directory
            .as_ref()
            .is_some_and(|dir| path.starts_with(dir))
        {
            self.status_message = "Choose a location outside the recovery directory".into();
            return false;
        }
        if self.other_path(path).is_some() {
            self.status_message =
                "That project is open in another tab. Choose another name.".into();
            return false;
        }
        let project = Project {
            document: self.document.clone(),
            effects: self.effects.clone(),
        };
        match ProjectFile::save_project(&project, path) {
            Ok(()) => {
                self.design.cancel();
                self.saved_project = project;
                self.project_path = Some(path.to_owned());
                self.document_dirty = false;
                self.backup.recovered = false;
                self.remember_project(path);
                self.status_message = match self.backup.clear() {
                    Ok(()) => format!("Saved {}", path.display()),
                    Err(e) => format!("Saved. Recovery cleanup failed. {e}"),
                };
                true
            }
            Err(error) => {
                self.status_message = format!("Could not save {}. {error}", path.display());
                false
            }
        }
    }
}

pub(super) fn recent_project_label(path: &Path, paths: &[PathBuf]) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    if paths
        .iter()
        .any(|other| other != path && other.file_name() == Some(name))
    {
        path.display().to_string()
    } else {
        name.to_string_lossy().into_owned()
    }
}

pub(super) fn styled_menu(ui: &mut egui::Ui, label: &str, content: impl FnOnce(&mut egui::Ui)) {
    ui.scope(|ui| {
        style_menu(ui.style_mut());
        let config = egui::menu::MenuConfig::new().style(style_menu);
        egui::menu::MenuButton::new(label)
            .config(config)
            .ui(ui, content);
    });
}

// OxyCharacter's menu palette, applied locally so the editing workspace keeps its theme.
fn style_menu(style: &mut egui::Style) {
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

/// Bound both brush tips and pattern tiles before decoding the image.
pub(super) fn read_bounded_image(path: &Path, max_side: u32) -> Result<image::RgbaImage, String> {
    use image::{ImageFormat, ImageReader};
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
        return Err("Use a file of 32 MiB or smaller.".into());
    }
    let mut reader = ImageReader::new(std::io::BufReader::new(file))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if !matches!(
        reader.format(),
        Some(
            ImageFormat::Png
                | ImageFormat::Jpeg
                | ImageFormat::WebP
                | ImageFormat::Bmp
                | ImageFormat::Tiff
        )
    ) {
        return Err("Choose a PNG, JPEG, WebP, BMP or TIFF image.".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_side);
    limits.max_image_height = Some(max_side);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader.decode().map_err(|e| e.to_string())?.into_rgba8())
}

pub(super) fn renderable(document: &Document, max_size: usize) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_save_keeps_the_project_dirty_and_out_of_recents() {
        let mut app = OxyLayerApp::new(None);
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing").join("test.oxy");
        app.add_layer();

        assert!(!app.save_path(&missing));
        assert!(app.has_unsaved_changes());
        assert!(app.project_path.is_none());
        assert!(app.recent_projects.is_empty());

        let path = dir.path().join("New name.oxy");
        assert!(app.save_path(&path));
        assert_eq!(app.project_name(), "New name");
        assert_eq!(app.recent_projects.as_slice(), std::slice::from_ref(&path));
        assert!(!app.has_unsaved_changes());

        app.close_tab();
        app.open_path(&path, 4096);
        assert_eq!(app.recent_projects, [path]);
        assert_eq!(app.document.layer_count(), 5);
    }
    #[test]
    fn reopen_styled_layers_edit_type_and_export_exact_canvas() {
        use oxylayer_core::{Layer, LayerKind, PixelBuffer, Rgba8};
        use oxylayer_vector::{Font, Gradient, Shadow, ShapeData, Style, VectorShape};
        let mut app = OxyLayerApp::new(None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Poster.oxy");
        let png = dir.path().join("Poster.png");
        let mut project =
            Project::from_image("Poster", PixelBuffer::filled(200, 160, Rgba8::BLACK));
        let mut disc = Layer::new_shape(
            "Sun",
            ShapeData {
                shape: VectorShape::Ellipse { rx: 36., ry: 36. },
                color: Rgba8::RED,
                style: Style {
                    gradient: Some(Gradient {
                        end: Rgba8::new(255, 190, 80, 255),
                        angle: 45.,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            },
        );
        disc.transform.translation = glam::vec2(70., 65.);
        project.document.add_layer(disc);
        let mut heading = Layer::new_text("Title", "ALPINE", 28.);
        if let LayerKind::Text(data) = &mut heading.kind {
            data.letter_spacing = 3.;
            data.style.shadow = Some(Shadow {
                color: Rgba8::BLUE,
                offset: glam::vec2(3., 4.),
                blur: 2.,
            });
        }
        project.document.add_layer(heading);
        let mut subtitle = Layer::new_text("Caption", "FIELD NOTES", 12.);
        subtitle.transform.translation.y = 42.;
        if let LayerKind::Text(data) = &mut subtitle.kind {
            data.font = Font::Hack;
        }
        project.document.add_layer(subtitle);
        app.replace_project(project.clone(), None);
        assert!(app.save_path(&path));
        app.close_tab();
        app.open_path(&path, 4096);
        assert_eq!(app.snapshot(), project);
        let original = app.document.composite();
        app.checkpoint("Edit");
        let LayerKind::Text(data) = &mut app.document.layers[2].kind else {
            panic!("text flattened")
        };
        data.text = "RIDGE".into();
        app.document_changed();
        assert!(app.save_path(&path));
        app.close_tab();
        app.open_path(&path, 4096);
        let result = app.effects.render(&app.document);
        assert_ne!(result, original);
        assert!(matches!(app.document.layers[1].kind, LayerKind::Shape(_)));
        app.export_image(&Default::default(), &png);
        assert_eq!(ImageCodec::load_image(png).unwrap(), result);
    }

    #[test]
    fn unsaved_prompt_accepts_custom_labels_and_windows_answers() {
        use MessageDialogResult as Answer;
        for (answer, expected) in [
            (Answer::Yes, Unsaved::Save),
            (Answer::No, Unsaved::Discard),
            (Answer::Custom("Save".into()), Unsaved::Save),
            (Answer::Custom("Discard".into()), Unsaved::Discard),
            (Answer::Custom("Cancel".into()), Unsaved::Cancel),
            (Answer::Cancel, Unsaved::Cancel),
            (Answer::Ok, Unsaved::Cancel),
        ] {
            assert_eq!(unsaved_choice(&answer), expected, "{answer:?}");
        }
    }
}
