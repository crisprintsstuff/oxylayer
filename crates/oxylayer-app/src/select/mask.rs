//! The mask inspector edits settings independently from the painted alpha.
//! Isolation and an in-flight translation belong to the active tab only.
use super::*;
use oxylayer_core::Document;

#[derive(Clone, Copy)]
pub(super) struct Drag {
    id: LayerId,
    origin: Pos2,
    delta: Vec2,
}

impl OxyLayerApp {
    pub(crate) fn open_mask(&mut self, id: LayerId) {
        if !self
            .document
            .find_layer(id)
            .is_some_and(|l| l.mask.is_some())
        {
            return;
        }
        self.document.select_only(Some(id));
        self.select.editing = Some(id);
        self.choose_tool(ActiveTool::Mask);
    }

    pub(crate) fn toggle_mask_view(&mut self, id: LayerId) {
        let show = self.select.mask_view != Some(id);
        if self.select.editing != Some(id) {
            self.open_mask(id);
        }
        self.select.mask_view = show.then_some(id);
        self.needs_recomposite = true;
        self.status_message = if show {
            "Mask only • White reveals, black hides • Esc to exit"
        } else {
            "Showing artwork"
        }
        .into();
    }

    pub(crate) fn mask_view_button(&mut self, ui: &mut egui::Ui, id: LayerId) {
        if ui
            .selectable_label(self.select.mask_view == Some(id), "Mask only")
            .clicked()
        {
            self.toggle_mask_view(id);
        }
    }

    pub(crate) fn toggle_mask(&mut self, id: LayerId) {
        if !self.document.unlocked(id)
            || !self
                .document
                .find_layer(id)
                .is_some_and(|l| l.mask.is_some())
        {
            return;
        }
        self.checkpoint("Toggle mask");
        let mask = &mut self.document.find_layer_mut(id).unwrap().mask_settings;
        mask.disabled = !mask.disabled;
        self.status_message = if mask.disabled {
            "Mask disabled"
        } else {
            "Mask enabled"
        }
        .into();
        self.document_changed();
    }

    pub(crate) fn cancel_mask_drag(&mut self) -> bool {
        let active = self.select.mask_drag.take().is_some();
        self.needs_recomposite |= active;
        active
    }

    pub(crate) fn preview_mask_drag(&self, doc: &mut Document) -> bool {
        let Some(drag) = self.select.mask_drag else {
            return false;
        };
        let Some(layer) = doc.selected_layer_mut().filter(|l| l.id == drag.id) else {
            return false;
        };
        layer.offset_mask(drag.delta);
        true
    }

    pub(crate) fn move_mask_canvas(&mut self, response: &egui::Response, canvas: Rect) {
        if self.active_tool != ActiveTool::Mask {
            return;
        }
        let ctx = &response.ctx;
        let Some(layer) = self
            .document
            .selected_layer()
            .filter(|l| l.mask.is_some() && self.document.unlocked(l.id))
        else {
            self.cancel_mask_drag();
            return;
        };
        let id = layer.id;
        let blocked = self.show_shortcuts
            || self.new_canvas.is_some()
            || self.export.is_some()
            || self.layer_rename.is_some()
            || egui::Popup::is_any_open(ctx)
            || ctx.input(|i| !i.focused || i.key_down(Key::Space) || i.key_pressed(Key::Escape));
        if blocked {
            self.cancel_mask_drag();
            return;
        }
        let inside = |p: Pos2| {
            canvas.contains(p)
                && response.rect.contains(p)
                && !self.paint_exclusions.iter().any(|r| r.contains(p))
        };
        if response.hover_pos().is_some_and(inside) {
            ctx.set_cursor_icon(egui::CursorIcon::Move);
        }
        let (origin, pos, down, release) = ctx.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
            )
        });
        if response.drag_started_by(PointerButton::Primary) {
            if let Some(origin) = origin.filter(|&p| inside(p)) {
                self.select.mask_drag = Some(Drag {
                    id,
                    origin,
                    delta: Vec2::ZERO,
                });
            }
        }
        let Some(drag) = &mut self.select.mask_drag else {
            return;
        };
        if drag.id != id || (!down && !release) {
            self.cancel_mask_drag();
            return;
        }
        if let Some(p) = pos {
            let v = (p - drag.origin) / self.zoom;
            drag.delta = Vec2::new(v.x, v.y).round();
            self.needs_recomposite = true;
        }
        if release {
            let delta = drag.delta;
            self.cancel_mask_drag();
            self.nudge_mask(delta);
        }
    }

    pub(crate) fn nudge_mask(&mut self, delta: Vec2) {
        if delta == Vec2::ZERO || self.select.mask_drag.is_some() {
            return;
        }
        let Some(layer) = self
            .document
            .selected_layer()
            .filter(|l| l.mask.is_some() && self.document.unlocked(l.id))
        else {
            return;
        };
        let mut edited = layer.clone();
        edited.offset_mask(delta);
        if edited.mask_settings != layer.mask_settings && edited.mask_settings.valid() {
            self.checkpoint("Move mask");
            self.document.selected_layer_mut().unwrap().mask_settings = edited.mask_settings;
            self.document_changed();
        }
    }

    fn transfer_mask(&mut self, target: LayerId, move_mask: bool) {
        let Some(src) = self
            .document
            .selected_layer()
            .filter(|l| self.document.unlocked(l.id))
        else {
            return;
        };
        let Some(mask) = src.mask.clone() else {
            return;
        };
        let Some(dst) = self
            .document
            .find_layer(target)
            .filter(|l| l.mask.is_none() && self.document.unlocked(l.id))
        else {
            return;
        };
        let Some((w, h)) = dst.pixel_dimensions().or_else(|| {
            (dst.is_group() || dst.is_adjustment())
                .then_some((self.document.width, self.document.height))
        }) else {
            return;
        };
        let id = src.id;
        let settings = src.mask_settings;
        self.checkpoint(if move_mask {
            "Move mask to layer"
        } else {
            "Duplicate mask"
        });
        let dst = self.document.find_layer_mut(target).unwrap();
        dst.mask = Some(mask);
        dst.mask_settings = settings;
        dst.resize_mask(w, h);
        if move_mask {
            let src = self.document.find_layer_mut(id).unwrap();
            src.mask = None;
            src.mask_settings = Default::default();
            if src.is_group() || src.is_adjustment() {
                src.transform = Default::default();
            }
        }
        self.mask_previews.remove(&id);
        self.mask_previews.remove(&target);
        self.select.mask_view = None;
        self.open_mask(target);
        self.reveal_layer(target);
        self.document_changed();
    }

    fn bake_mask(&mut self) {
        let Some(id) = self
            .document
            .selected_layer_id
            .filter(|&id| self.document.unlocked(id))
        else {
            return;
        };
        let before = self.snapshot();
        if self.document.selected_layer_mut().unwrap().apply_mask() {
            self.history.push_named(&before, "Apply mask");
            self.thumbnails.remove(&id);
            self.mask_previews.remove(&id);
            self.choose_tool(ActiveTool::Arrange);
            self.document_changed();
            self.status_message = "Applied mask to image transparency".into();
        }
    }

    pub(crate) fn mask_inspector(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.document.selected_layer().filter(|l| l.mask.is_some()) else {
            ui.weak("Select a layer mask to edit.");
            if ui.button("Arrange").clicked() {
                self.choose_tool(ActiveTool::Arrange);
            }
            return;
        };
        let id = layer.id;
        let mut edited = layer.clone();
        let locked = !self.document.unlocked(id);
        let can_apply = layer.as_raster().is_some()
            && !layer.lock_alpha
            && !layer.has_active_effects()
            && layer.masking();
        ui.add(egui::Label::new(egui::RichText::new(&layer.name).strong()).truncate());
        ui.horizontal(|ui| {
            self.mask_view_button(ui, id);
            if ui.button("Back to layer").clicked() {
                self.choose_tool(ActiveTool::Arrange);
            }
        });
        if locked {
            ui.weak("Unlock this layer to edit its mask.");
            return;
        }
        ui.separator();
        ui.horizontal(|ui| {
            let mut enabled = !edited.mask_settings.disabled;
            if ui.checkbox(&mut enabled, "Enabled").changed() {
                edited.mask_settings.disabled = !enabled;
            }
            let mut linked = !edited.mask_settings.unlinked;
            if ui
                .checkbox(&mut linked, "Link to layer")
                .on_hover_text("Move and transform the mask with its layer")
                .changed()
            {
                edited.set_mask_linked(linked);
            }
        });
        ui.add(
            egui::Slider::new(&mut edited.mask_settings.density, 0..=100)
                .suffix("%")
                .text("Density"),
        );
        ui.add(
            egui::Slider::new(&mut edited.mask_settings.feather, 0..=100)
                .suffix(" px")
                .text("Feather"),
        );
        ui.separator();
        ui.strong("Position");
        let origin = edited.mask_matrix().unwrap().translation;
        let mut pos = origin;
        ui.horizontal(|ui| {
            for (label, v) in [("X", &mut pos.x), ("Y", &mut pos.y)] {
                ui.label(label);
                ui.add(egui::DragValue::new(v).speed(1.).suffix(" px"));
            }
        });
        if pos != origin {
            edited.offset_mask(pos - origin);
        }
        ui.weak("Drag on the canvas to move just the mask.");
        if ui
            .button("Reset mask settings")
            .on_hover_text("Restore alignment, link, density and feather. Keep painted pixels.")
            .clicked()
        {
            edited.mask_settings = Default::default();
        }
        if self.document.selected_layer().unwrap().mask_settings != edited.mask_settings
            && edited.mask_settings.valid()
        {
            self.record_named_control(&self.snapshot(), ui.ctx(), "Mask settings");
            self.document.selected_layer_mut().unwrap().mask_settings = edited.mask_settings;
            self.document_changed();
        }
        ui.separator();
        let mut transfer = None;
        ui.horizontal(|ui| {
            for (label, moving) in [("Duplicate to", false), ("Move to", true)] {
                ui.menu_button(label, |ui| {
                    let mut found = false;
                    egui::ScrollArea::vertical()
                        .max_height(220.)
                        .show(ui, |ui| {
                            for target in self.document.layers.iter().rev().filter(|l| {
                                l.mask.is_none()
                                    && (l.pixel_dimensions().is_some()
                                        || l.is_group()
                                        || l.is_adjustment())
                                    && self.document.unlocked(l.id)
                            }) {
                                found = true;
                                if ui.button(&target.name).clicked() {
                                    transfer = Some((target.id, moving));
                                    ui.close();
                                }
                            }
                        });
                    if !found {
                        ui.weak("No unlocked layer without a mask.");
                    }
                });
            }
        });
        if let Some((target, moving)) = transfer {
            self.transfer_mask(target, moving);
            return;
        }
        self.mask_controls(ui);
        if ui.add_enabled(can_apply, egui::Button::new("Apply mask"))
            .on_hover_text("Bake the current mask into image transparency")
            .on_disabled_hover_text("Requires a raster image with unlocked transparency, an enabled mask, nonzero density and no active layer effects")
            .clicked() {
            self.bake_mask();
        }
    }
}

#[cfg(test)]
mod tests;
