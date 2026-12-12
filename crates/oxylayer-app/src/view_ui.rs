use crate::project_ui::styled_menu;
use crate::OxyLayerApp;
use eframe::egui::{self, Rect, Vec2};

pub(super) const TOOL_STRIP_WIDTH: f32 = 46.0;
pub(super) const TOOL_STRIP_MARGIN: f32 = 14.0;

pub(super) enum CanvasZoom {
    Fit,
    ActualSize,
    Manual,
}

#[derive(Clone, Copy)]
pub(super) enum ViewCommand {
    FitCanvas,
    ActualSize,
    Layers,
    Inspector,
    GpuPreview,
    ResetLayout,
    Shortcuts,
}

pub(super) const VIEW_COMMANDS: [ViewCommand; 7] = [
    ViewCommand::FitCanvas,
    ViewCommand::ActualSize,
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
                if matches!(command, ViewCommand::Layers) {
                    ui.separator();
                }
                let clicked = match command {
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
            ViewCommand::FitCanvas => self.canvas_zoom = CanvasZoom::Fit,
            ViewCommand::ActualSize => self.canvas_zoom = CanvasZoom::ActualSize,
            ViewCommand::Layers => self.show_layers_panel = !self.show_layers_panel,
            ViewCommand::Inspector => self.show_inspector = !self.show_inspector,
            ViewCommand::Shortcuts => self.show_shortcuts = true,
            ViewCommand::ResetLayout => {
                self.show_layers_panel = true;
                self.show_inspector = true;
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

    pub(super) fn apply_canvas_view(&mut self, workspace: Rect, pixels_per_point: f32) {
        let [layers, inspector] = crate::workspace::widths(self.panel_widths, workspace.width());
        let mut area = workspace.shrink2(Vec2::new(16.0, 34.0));
        if self.show_layers_panel {
            area.min.x += layers + 12.0;
        }
        area.max.x -= TOOL_STRIP_WIDTH + TOOL_STRIP_MARGIN;
        if self.show_inspector {
            area.max.x -= inspector + 12.0;
        }
        let actual_size = 1.0 / pixels_per_point;
        self.zoom = match self.canvas_zoom {
            CanvasZoom::Manual => return,
            CanvasZoom::ActualSize => actual_size,
            CanvasZoom::Fit => {
                let size = area.size().max(Vec2::splat(1.0));
                (size.x / self.document.width as f32)
                    .min(size.y / self.document.height as f32)
                    .min(actual_size)
            }
        };
        self.pan = area.center() - workspace.center();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_canvas_respects_side_panels_and_actual_size_respects_dpi() {
        let mut app = OxyLayerApp::new(None);
        let workspace = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(940.0, 600.0));
        app.run_view_command(ViewCommand::FitCanvas);
        app.apply_canvas_view(workspace, 2.0);
        let canvas =
            Rect::from_center_size(workspace.center() + app.pan, Vec2::splat(900.0 * app.zoom));
        assert!(canvas.left() >= 316.0);
        assert!(canvas.right() <= 548.0);

        app.run_view_command(ViewCommand::ActualSize);
        app.apply_canvas_view(workspace, 2.0);
        assert_eq!(app.zoom, 0.5);
    }
}
