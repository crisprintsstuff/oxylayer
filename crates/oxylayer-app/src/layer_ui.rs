use crate::OxyLayerApp;
use eframe::egui::{self, Color32, Rect, Stroke, Vec2};
use oxylayer_core::{BlendMode, Layer, LayerId, PixelBuffer};

pub(super) const LAYERS_WIDTH: f32 = 300.;

pub(super) struct RenameLayer {
    id: LayerId,
    name: String,
    focus: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Select,
    EditMask,
    EditDesign,
    Visibility,
    Lock,
    Rename,
    Duplicate,
    Delete,
    Replace,
    Reorder(LayerId),
}

fn thumbnail(
    ctx: &egui::Context,
    buffer: &PixelBuffer,
    layer: Option<&Layer>,
) -> egui::TextureHandle {
    let scale = 64. / buffer.width().max(buffer.height()) as f32;
    let w = (buffer.width() as f32 * scale).round().max(1.) as u32;
    let h = (buffer.height() as f32 * scale).round().max(1.) as u32;
    let mut small = buffer.resize_bilinear(w, h);
    if let Some(layer) = layer {
        layer.apply_effects(&mut small, scale.min(1.));
    } else {
        for px in small.as_raw_mut().as_chunks_mut::<4>().0 {
            let a = px[3];
            *px = [a, a, a, 255];
        }
    }
    ctx.load_texture(
        "layer preview",
        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], small.as_raw()),
        egui::TextureOptions::LINEAR,
    )
}

impl OxyLayerApp {
    pub(super) fn add_layer(&mut self) {
        self.checkpoint("New layer");
        let buffer = PixelBuffer::new(self.document.width, self.document.height);
        let number = self.document.layer_count() + 1;
        self.document
            .add_layer(Layer::new_raster(format!("Layer {number}"), buffer));
        self.document_changed();
    }

    pub(super) fn layer_action(&mut self, id: LayerId, action: Action) {
        let Some(layer) = self.document.find_layer(id) else {
            return;
        };
        let locked = layer.locked;
        match action {
            Action::Select => {
                self.document.selected_layer_id = Some(id);
                self.select.editing = None;
            }
            Action::EditDesign => self.edit_design(id),
            Action::EditMask => {
                self.document.selected_layer_id = Some(id);
                self.select.editing = Some(id);
                self.choose_tool(crate::ActiveTool::Brush);
            }
            Action::Visibility => self.toggle_layer_visibility(id),
            Action::Rename => {
                self.show_layers_panel = true;
                self.layer_rename = Some(RenameLayer {
                    id,
                    name: layer.name.clone(),
                    focus: true,
                })
            }
            Action::Replace if !locked => {
                self.document.selected_layer_id = Some(id);
                self.choose_image(true);
            }
            Action::Lock => {
                self.checkpoint(if locked { "Unlock layer" } else { "Lock layer" });
                self.document.find_layer_mut(id).unwrap().locked = !locked;
                self.document_changed();
            }
            Action::Duplicate => {
                self.checkpoint("Duplicate layer");
                self.document.duplicate_layer(id);
                self.document_changed();
            }
            Action::Delete if !locked => {
                self.checkpoint("Delete layer");
                self.document.remove_layer(id);
                self.layer_rename = None;
                self.thumbnails.remove(&id);
                self.mask_previews.remove(&id);
                self.document_changed();
            }
            Action::Reorder(target) if !locked && target != id => {
                if let Some(index) = self.document.layers.iter().position(|l| l.id == target) {
                    self.checkpoint("Reorder layer");
                    let l = self.document.remove_layer(id).unwrap();
                    self.document.layers.insert(index, l);
                    self.document.selected_layer_id = Some(id);
                    self.document_changed();
                }
            }
            _ => {}
        }
    }

    fn layer_properties(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.document.selected_layer() else {
            return;
        };
        let (mut mode, mut opacity) = (layer.blend_mode, layer.opacity);
        ui.add_enabled_ui(!layer.locked, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("blend")
                    .width(105.)
                    .selected_text(mode.display_name())
                    .show_ui(ui, |ui| {
                        for m in BlendMode::ALL
                            .into_iter()
                            .filter(|m| *m != BlendMode::Dissolve)
                        {
                            ui.selectable_value(&mut mode, m, m.display_name());
                        }
                    });
                ui.label("Opacity");
                let mut percent = opacity * 100.;
                if ui
                    .add(
                        egui::DragValue::new(&mut percent)
                            .range(0.0..=100.)
                            .suffix("%"),
                    )
                    .changed()
                {
                    opacity = percent / 100.;
                }
            });
        });
        if layer.blend_mode != mode || layer.opacity != opacity {
            self.record_named_control(&self.snapshot(), ui.ctx(), "Layer opacity / blend");
            let l = self.document.selected_layer_mut().unwrap();
            l.blend_mode = mode;
            l.opacity = opacity;
            self.document_changed();
        }
    }

    pub(super) fn layers_panel(&mut self, ui: &mut egui::Ui, workspace: Rect) {
        if !self.show_layers_panel {
            self.layer_rename = None;
            return;
        }
        let rect = Rect::from_min_size(
            workspace.min + Vec2::splat(16.),
            Vec2::new(LAYERS_WIDTH, (workspace.height() - 32.).clamp(110., 560.)),
        );
        let mut panel = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("layers_panel")
                .max_rect(rect),
        );
        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(28, 29, 34, 246))
            .corner_radius(18)
            .stroke(Stroke::new(1., Color32::from_white_alpha(20)))
            .inner_margin(12.)
            .show(&mut panel, |ui| {
                ui.visuals_mut().selection.bg_fill = Color32::from_rgb(88, 49, 60);
                ui.visuals_mut().selection.stroke =
                    Stroke::new(1., Color32::from_rgb(255, 130, 151));
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Layers").size(15.).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("✕").on_hover_text("Hide Layers").clicked() {
                            self.show_layers_panel = false;
                        }
                        if ui.button("+").on_hover_text("New layer").clicked() {
                            self.add_layer();
                        }
                    });
                });
                ui.separator();
                self.layer_properties(ui);
                ui.add_space(4.);
                let mut action = None;
                let mut renamed = None;
                if self.document.layers.is_empty() {
                    ui.weak("No layers");
                }
                let count = self.document.layers.len();
                let height = (rect.height() - 135.).max(24.);
                let key = ui.scope_id().with(("layer focus", self.document.id));
                let focus = self.document.selected_layer_id;
                let (previous, top) = ui
                    .data_mut(|d| d.get_temp::<(Option<LayerId>, f32)>(key))
                    .unwrap_or_default();
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt(self.document.id)
                    .max_height(height);
                // Bring the selected object into view even in a large EPS.
                if previous != focus || self.layer_rename.as_ref().is_some_and(|r| r.focus) {
                    if let Some(i) = self
                        .document
                        .layers
                        .iter()
                        .rev()
                        .position(|l| Some(l.id) == focus)
                    {
                        let row = 32. + ui.spacing().item_spacing.y;
                        let offset = (i as f32 + 0.5) * row - height * 0.5;
                        if i as f32 * row < top || i as f32 * row + 32. > top + height {
                            scroll = scroll.vertical_scroll_offset(offset.max(0.));
                        }
                    }
                }
                let panel = scroll.show_rows(ui, 32., count, |ui, rows| {
                    for index in rows {
                        let layer = &self.document.layers[count - 1 - index];
                        let id = layer.id;
                        ui.push_id(id, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.;
                                if ui
                                    .button(if layer.visible { "●" } else { "○" })
                                    .on_hover_text("Toggle visibility")
                                    .clicked()
                                {
                                    action = Some((id, Action::Visibility));
                                }
                                if layer.as_raster().is_some()
                                    || crate::design::editor(layer).is_some()
                                {
                                    let tex = self.thumbnails.entry(id).or_insert_with(|| {
                                        if let Some(b) = layer.as_raster() {
                                            thumbnail(ui.ctx(), b, Some(layer))
                                        } else {
                                            let d = layer.drawing().unwrap();
                                            let scale = 64. / d.size.max_element();
                                            let mut b = d.render(scale);
                                            layer.apply_effects(&mut b, scale);
                                            ui.ctx().load_texture(
                                                "design preview",
                                                egui::ColorImage::from_rgba_unmultiplied(
                                                    [b.width() as usize, b.height() as usize],
                                                    b.as_raw(),
                                                ),
                                                egui::TextureOptions::LINEAR,
                                            )
                                        }
                                    });
                                    let preview = egui::Image::new((tex.id(), tex.size_vec2()))
                                        .fit_to_exact_size(Vec2::splat(32.))
                                        .maintain_aspect_ratio(true)
                                        .sense(egui::Sense::click());
                                    let response = ui.add(preview);
                                    if response.double_clicked()
                                        && crate::design::editor(layer).is_some()
                                    {
                                        action = Some((id, Action::EditDesign));
                                    } else if response.clicked() {
                                        action = Some((id, Action::Select));
                                    }
                                }
                                if let Some(mask) = layer.mask.as_ref() {
                                    let tex = self
                                        .mask_previews
                                        .entry(id)
                                        .or_insert_with(|| thumbnail(ui.ctx(), mask, None));
                                    let active = self.select.editing == Some(id);
                                    let row = ui
                                        .add(
                                            egui::Image::new((tex.id(), tex.size_vec2()))
                                                .fit_to_exact_size(Vec2::splat(30.))
                                                .maintain_aspect_ratio(true)
                                                .sense(egui::Sense::click()),
                                        )
                                        .on_hover_text("Edit layer mask");
                                    if active {
                                        ui.painter().rect_stroke(
                                            row.rect,
                                            2.,
                                            Stroke::new(2., Color32::WHITE),
                                            egui::StrokeKind::Outside,
                                        );
                                    }
                                    if row.clicked() {
                                        action = Some((id, Action::EditMask));
                                    }
                                }
                                let width = (ui.available_width() - 34.).clamp(60., 149.);
                                if let Some(edit) =
                                    self.layer_rename.as_mut().filter(|e| e.id == id)
                                {
                                    let input = ui.add_sized(
                                        [width, 28.],
                                        egui::TextEdit::singleline(&mut edit.name),
                                    );
                                    if edit.focus {
                                        input.request_focus();
                                        edit.focus = false;
                                    }
                                    if input.lost_focus()
                                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                                    {
                                        if !ui.input(|i| i.key_pressed(egui::Key::Escape))
                                            && !edit.name.trim().is_empty()
                                        {
                                            renamed = Some((id, edit.name.trim().to_owned()));
                                        }
                                        self.layer_rename = None;
                                    }
                                } else {
                                    let selected = self.document.selected_layer_id == Some(id);
                                    let name = if !layer.effects.is_empty()
                                        || !layer.adjustments.is_identity()
                                    {
                                        format!("fx  ·  {}", layer.name)
                                    } else {
                                        layer.name.clone()
                                    };
                                    let row = ui
                                        .add_sized(
                                            [width, 32.],
                                            egui::Button::selectable(selected, name)
                                                .truncate()
                                                .sense(egui::Sense::click_and_drag()),
                                        )
                                        .on_hover_text(&layer.name);
                                    if row.clicked() {
                                        action = Some((id, Action::Select));
                                    }
                                    if row.double_clicked() {
                                        action = Some((id, Action::Rename));
                                    }
                                    if !layer.locked {
                                        row.dnd_set_drag_payload(id);
                                    }
                                    if row.dnd_hover_payload::<LayerId>().is_some() {
                                        ui.painter().rect_stroke(
                                            row.rect,
                                            4.,
                                            Stroke::new(1., Color32::LIGHT_BLUE),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    if let Some(source) = row.dnd_release_payload::<LayerId>() {
                                        action = Some((*source, Action::Reorder(id)));
                                    }
                                    row.context_menu(|ui| {
                                        for (name, cmd) in [
                                            ("Rename", Action::Rename),
                                            ("Duplicate", Action::Duplicate),
                                            if crate::design::editor(layer).is_some() {
                                                ("Edit contents", Action::EditDesign)
                                            } else {
                                                ("Replace Image…", Action::Replace)
                                            },
                                            ("Delete", Action::Delete),
                                        ] {
                                            if ui
                                                .add_enabled(
                                                    !layer.locked
                                                        || matches!(
                                                            cmd,
                                                            Action::Duplicate | Action::Rename
                                                        ),
                                                    egui::Button::new(name),
                                                )
                                                .clicked()
                                            {
                                                action = Some((id, cmd));
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                                if ui
                                    .button(if layer.locked { "🔒" } else { "🔓" })
                                    .on_hover_text("Toggle lock")
                                    .clicked()
                                {
                                    action = Some((id, Action::Lock));
                                }
                            });
                        });
                    }
                });
                ui.data_mut(|d| d.insert_temp(key, (focus, panel.state.clamped_offset().y)));
                ui.separator();
                ui.horizontal(|ui| {
                    if let Some(l) = self.document.selected_layer() {
                        for (name, cmd) in [
                            ("Duplicate", Action::Duplicate),
                            if crate::design::editor(l).is_some() {
                                ("Edit…", Action::EditDesign)
                            } else {
                                ("Replace…", Action::Replace)
                            },
                            ("Delete", Action::Delete),
                        ] {
                            if ui
                                .add_enabled(
                                    !l.locked || matches!(cmd, Action::Duplicate),
                                    egui::Button::new(name),
                                )
                                .clicked()
                            {
                                action = Some((l.id, cmd));
                            }
                        }
                    }
                });
                if let Some((id, name)) = renamed {
                    self.rename_layer(id, name);
                }
                if let Some((id, cmd)) = action {
                    self.layer_action(id, cmd);
                }
            });
    }
    fn toggle_layer_visibility(&mut self, id: LayerId) {
        if let Some(index) = self.document.layers.iter().position(|layer| layer.id == id) {
            self.checkpoint("Layer visibility");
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
            self.checkpoint("Rename layer");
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

        app.travel_history(false);
        assert_eq!(app.document.layers[0].name, original_name);
        assert!(app.has_unsaved_changes());

        app.travel_history(false);
        assert!(app.document.layers[0].visible);
        assert!(!app.has_unsaved_changes());
    }
}
