use crate::OxyLayerApp;
use eframe::egui::{self, Color32, CornerRadius, Rect, Stroke, Vec2};
use oxylayer_core::{Layer, LayerId, LayerKind, PixelBuffer};

pub(super) const LAYERS_WIDTH: f32 = 300.0;

pub(super) struct RenameLayer {
    id: LayerId,
    name: String,
    focus: bool,
}

impl OxyLayerApp {
    pub(super) fn add_layer(&mut self) {
        self.history.push_snapshot(&self.document);
        let buffer = PixelBuffer::new(self.document.width, self.document.height);
        let number = self.document.layer_count() + 1;
        self.document
            .add_layer(Layer::new_raster(format!("Layer {number}"), buffer));
        self.document_changed();
    }

    pub(super) fn layers_panel(&mut self, ui: &mut egui::Ui, workspace: Rect) {
        if !self.show_layers_panel {
            return;
        }
        let rect = Rect::from_min_size(
            workspace.min + Vec2::splat(16.0),
            Vec2::new(
                LAYERS_WIDTH,
                (workspace.height() - 32.0).clamp(110.0, 560.0),
            ),
        );
        let mut panel = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("layers_panel")
                .max_rect(rect),
        );
        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(28, 29, 34, 235))
            .corner_radius(CornerRadius::same(18))
            .stroke(Stroke::new(1.0, Color32::from_white_alpha(20)))
            .inner_margin(12.0)
            .show(&mut panel, |ui| {
                ui.visuals_mut().selection.bg_fill = Color32::from_rgb(88, 49, 60);
                ui.visuals_mut().selection.stroke =
                    Stroke::new(1.0, Color32::from_rgb(255, 130, 151));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Layers").size(15.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("✕").on_hover_text("Hide Layers").clicked() {
                            self.show_layers_panel = false;
                        }
                    });
                });
                ui.separator();

                let mut select = None;
                let mut visibility = None;
                let mut rename = None;
                egui::ScrollArea::vertical()
                    .max_height((rect.height() - 90.0).max(24.0))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if self.document.layers.is_empty() {
                            ui.weak("No layers");
                        }
                        // The last layer is composited on top.
                        for layer in self.document.layers.iter().rev() {
                            ui.push_id(layer.id, |ui| {
                                let selected = self.document.selected_layer_id == Some(layer.id);
                                ui.horizontal(|ui| {
                                    let visibility_label =
                                        if layer.visible { "Hide" } else { "Show" };
                                    if ui
                                        .add_sized(
                                            [45.0, 28.0],
                                            egui::Button::new(visibility_label),
                                        )
                                        .on_hover_text(format!("{visibility_label} {}", layer.name))
                                        .clicked()
                                    {
                                        visibility = Some(layer.id);
                                    }

                                    let description = match &layer.kind {
                                        LayerKind::Raster(buffer) => {
                                            format!("{} × {} px", buffer.width(), buffer.height())
                                        }
                                        LayerKind::Text(_) => "Text layer".into(),
                                        LayerKind::Group(_) => "Group".into(),
                                    };
                                    let name = if layer.locked {
                                        format!("{} · Locked", layer.name)
                                    } else {
                                        layer.name.clone()
                                    };
                                    let response = ui
                                        .add_sized(
                                            [ui.available_width(), 28.0],
                                            egui::Button::selectable(selected, name).truncate(),
                                        )
                                        .on_hover_text(format!("{}\n{description}", layer.name));
                                    if response.clicked() {
                                        select = Some(layer.id);
                                    }
                                    if response.double_clicked() {
                                        rename = Some(layer.id);
                                    }
                                });
                            });
                        }
                    });
                if let Some(id) = select {
                    self.document.selected_layer_id = Some(id);
                }
                if let Some(id) = visibility {
                    self.toggle_layer_visibility(id);
                }

                ui.separator();
                let selected = self.document.selected_layer_id;
                let index = self
                    .document
                    .layers
                    .iter()
                    .position(|layer| Some(layer.id) == selected);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(index.is_some(), egui::Button::new("Rename…"))
                        .clicked()
                    {
                        rename = selected;
                    }
                    if ui
                        .add_enabled(
                            index.is_some_and(|i| i + 1 < self.document.layers.len()),
                            egui::Button::new("Move up"),
                        )
                        .clicked()
                    {
                        if let Some(id) = selected {
                            self.history.push_snapshot(&self.document);
                            self.document.move_layer_up(id);
                            self.document_changed();
                        }
                    }
                    if ui
                        .add_enabled(index.is_some_and(|i| i > 0), egui::Button::new("Move down"))
                        .clicked()
                    {
                        if let Some(id) = selected {
                            self.history.push_snapshot(&self.document);
                            self.document.move_layer_down(id);
                            self.document_changed();
                        }
                    }
                });

                if let Some(layer) = rename.and_then(|id| self.document.find_layer(id)) {
                    self.layer_rename = Some(RenameLayer {
                        id: layer.id,
                        name: layer.name.clone(),
                        focus: true,
                    });
                }
            });
    }

    pub(super) fn rename_layer_dialog(&mut self, ctx: &egui::Context) {
        let Some(rename) = &mut self.layer_rename else {
            return;
        };
        let response = egui::Modal::new(egui::Id::unique("rename_layer")).show(ctx, |ui| {
            ui.heading("Rename layer");
            let input = ui.text_edit_singleline(&mut rename.name);
            if rename.focus && !ui.is_sizing_pass() {
                input.request_focus();
                rename.focus = false;
            }
            let entered =
                input.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let valid_name = !rename.name.trim().is_empty();
            let mut commit = entered && valid_name;
            ui.horizontal(|ui| {
                commit |= ui
                    .add_enabled(valid_name, egui::Button::new("Rename"))
                    .clicked();
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
            });
            commit
        });
        if response.inner {
            let id = rename.id;
            let name = rename.name.trim().to_owned();
            self.layer_rename = None;
            self.rename_layer(id, name);
        } else if response.should_close() {
            self.layer_rename = None;
        }
    }

    fn toggle_layer_visibility(&mut self, id: LayerId) {
        if let Some(index) = self.document.layers.iter().position(|layer| layer.id == id) {
            self.history.push_snapshot(&self.document);
            let layer = &mut self.document.layers[index];
            layer.visible = !layer.visible;
            self.document_changed();
        }
    }

    fn rename_layer(&mut self, id: LayerId, name: String) {
        if let Some(index) = self
            .document
            .layers
            .iter()
            .position(|layer| layer.id == id && layer.name != name)
        {
            self.history.push_snapshot(&self.document);
            self.document.layers[index].name = name;
            self.document_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_restores_layer_edits_and_clears_the_unsaved_indicator() {
        let mut app = OxyLayerApp::new(None);
        let id = app.document.layers[0].id;
        let original_name = app.document.layers[0].name.clone();
        app.document.selected_layer_id = Some(id);
        assert!(!app.has_unsaved_changes());

        app.toggle_layer_visibility(id);
        app.rename_layer(id, "Sketch".to_owned());
        assert_eq!(app.document.layers[0].name, "Sketch");
        assert!(!app.document.layers[0].visible);
        assert!(app.has_unsaved_changes());

        assert!(app.history.undo(&mut app.document));
        app.history_changed();
        assert_eq!(app.document.layers[0].name, original_name);
        assert!(app.has_unsaved_changes());

        assert!(app.history.undo(&mut app.document));
        app.history_changed();
        assert!(app.document.layers[0].visible);
        assert!(!app.has_unsaved_changes());
    }
}
