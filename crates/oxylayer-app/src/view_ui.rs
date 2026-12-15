mod navigation;
mod projection;
use crate::project_ui::styled_menu;
use crate::OxyLayerApp;
use eframe::egui::{self, Rect, Vec2};
pub(crate) use navigation::Navigation;
pub(crate) use projection::Projection;

pub(super) const TOOL_STRIP_WIDTH: f32 = 46.0;
pub(super) const TOOL_STRIP_MARGIN: f32 = 14.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum CanvasZoom {
    Fit,
    ActualSize,
    Manual,
}

#[derive(Clone, Copy)]
pub(super) enum ViewCommand {
    ZoomIn,
    ZoomOut,
    RotateLeft,
    RotateRight,
    ResetRotation,
    FitCanvas,
    ActualSize,
    Rulers,
    Grid,
    Guides,
    LayoutOptions,
    Layers,
    Inspector,
    GpuPreview,
    ResetLayout,
    Shortcuts,
}

pub(super) const VIEW_COMMANDS: [ViewCommand; 16] = [
    ViewCommand::FitCanvas,
    ViewCommand::ActualSize,
    ViewCommand::ZoomIn,
    ViewCommand::ZoomOut,
    ViewCommand::RotateLeft,
    ViewCommand::RotateRight,
    ViewCommand::ResetRotation,
    ViewCommand::Rulers,
    ViewCommand::Grid,
    ViewCommand::Guides,
    ViewCommand::LayoutOptions,
    ViewCommand::Layers,
    ViewCommand::Inspector,
    ViewCommand::GpuPreview,
    ViewCommand::ResetLayout,
    ViewCommand::Shortcuts,
];

impl ViewCommand {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::FitCanvas => "Fit Canvas",
            Self::ActualSize => "100% Zoom",
            Self::ZoomIn => "Zoom In",
            Self::ZoomOut => "Zoom Out",
            Self::RotateLeft => "Rotate View Left 90°",
            Self::RotateRight => "Rotate View Right 90°",
            Self::ResetRotation => "Reset View Rotation",
            Self::Rulers => "Rulers",
            Self::Grid => "Grid",
            Self::Guides => "Guides",
            Self::LayoutOptions => "Grid and Guides…",
            Self::Layers => "Layers",
            Self::Inspector => "Inspector",
            Self::Shortcuts => "Keyboard Shortcuts",
            Self::ResetLayout => "Reset Workspace",
            Self::GpuPreview => "GPU Arrange previews",
        }
    }
}

impl OxyLayerApp {
    pub(super) fn view_menu(&mut self, ui: &mut egui::Ui) {
        styled_menu(ui, "View", |ui| {
            for command in VIEW_COMMANDS {
                if matches!(command, ViewCommand::Layers | ViewCommand::Rulers) {
                    ui.separator();
                }
                let clicked = match command {
                    ViewCommand::Rulers | ViewCommand::Grid | ViewCommand::Guides => {
                        let options = self.layout.options;
                        let (active, key) = match command {
                            ViewCommand::Rulers => (options.rulers, "R"),
                            ViewCommand::Grid => (options.grid, "'"),
                            _ => (options.guides, ";"),
                        };
                        let modifier = if cfg!(target_os="macos") { "⌘" } else { "Ctrl+" };
                        ui.add(egui::Button::selectable(active,command.label())
                            .shortcut_text(format!("{modifier}{key}"))).clicked()
                    }
                    ViewCommand::Layers => ui
                        .selectable_label(self.show_layers_panel, command.label())
                        .clicked(),
                    ViewCommand::Inspector => ui
                        .selectable_label(self.show_inspector, command.label())
                        .clicked(),
                    ViewCommand::GpuPreview => ui.selectable_label(self.previews.enabled, command.label())
                        .on_hover_text("Accelerate simple image stacks while dragging. Complex stacks use the CPU.")
                        .clicked(),
                    _ => ui.button(command.label()).clicked(),
                };
                if clicked {
                    self.run_view_command(command);
                    ui.close();
                }
            }
        });
    }

    pub(super) fn run_view_command(&mut self, command: ViewCommand) {
        match command {
            ViewCommand::ZoomIn => self.navigation.steps += 1,
            ViewCommand::ZoomOut => self.navigation.steps -= 1,
            ViewCommand::RotateLeft => self.set_view_angle(self.navigation.angle - 90.),
            ViewCommand::RotateRight => self.set_view_angle(self.navigation.angle + 90.),
            ViewCommand::ResetRotation => self.set_view_angle(0.),
            ViewCommand::FitCanvas => self.canvas_zoom = CanvasZoom::Fit,
            ViewCommand::ActualSize => self.canvas_zoom = CanvasZoom::ActualSize,
            ViewCommand::Rulers => self.layout.options.rulers ^= true,
            ViewCommand::Grid => self.layout.options.grid ^= true,
            ViewCommand::Guides => self.layout.options.guides ^= true,
            ViewCommand::LayoutOptions => self.layout_settings(),
            ViewCommand::Layers => self.show_layers_panel = !self.show_layers_panel,
            ViewCommand::Inspector => self.show_inspector = !self.show_inspector,
            ViewCommand::Shortcuts => self.show_shortcuts = true,
            ViewCommand::ResetLayout => {
                self.show_layers_panel = true;
                self.show_inspector = true;
                self.navigation = Default::default();
                self.panel_widths = crate::workspace::DEFAULT_WIDTHS;
                self.canvas_zoom = CanvasZoom::Fit;
            }
            ViewCommand::GpuPreview => {
                self.previews.enabled = !self.previews.enabled;
                self.previews.clear();
                self.needs_recomposite = true;
            }
        }
    }

    fn canvas_area(&self, workspace: Rect) -> Rect {
        let [layers, inspector] = crate::workspace::widths(self.panel_widths, workspace.width());
        let mut area = workspace.shrink2(Vec2::new(16.0, 34.0));
        if self.show_layers_panel {
            area.min.x += layers + 12.0;
        }
        area.max.x -= TOOL_STRIP_WIDTH + TOOL_STRIP_MARGIN;
        if self.show_inspector {
            area.max.x -= inspector + 12.0;
        }
        area
    }
    pub(super) fn apply_canvas_view(&mut self, workspace: Rect, pixels_per_point: f32) {
        let area = self.canvas_area(workspace);
        self.navigation.pivot = area.center() - workspace.center();
        let actual_size = 1.0 / pixels_per_point;
        self.zoom = match self.canvas_zoom {
            CanvasZoom::Manual => return,
            CanvasZoom::ActualSize => actual_size,
            CanvasZoom::Fit => {
                let size = area.size().max(Vec2::splat(1.0));
                let (s, c) = self.navigation.angle.to_radians().sin_cos();
                let (w, h) = (self.document.width as f32, self.document.height as f32);
                (size.x / (w * c.abs() + h * s.abs()))
                    .min(size.y / (h * c.abs() + w * s.abs()))
                    .min(actual_size)
            }
        };
        self.pan = area.center() - workspace.center();
    }
}

#[cfg(test)]
mod tests;
