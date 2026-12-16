use crate::OxyLayerApp;
use eframe::egui::{self, Color32, Rect, Stroke, Vec2};
use oxylayer_core::{BlendMode, Layer, LayerId, LayerKind, PixelBuffer, StackEdit};

pub(super) struct RenameLayer {
    id: LayerId,
    name: String,
    focus: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Select,
    Group,
    Ungroup,
    Fold,
    MoveInto(LayerId),
    MoveOut,
    EditMask,
    MaskSettings,
    ToggleMask,
    MaskView,
    LoadAlpha,
    EditAdjustment,
    Clip,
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

fn mask_thumbnail(
    ui: &mut egui::Ui,
    tex: &egui::TextureHandle,
    layer: &Layer,
    active: bool,
    locked: bool,
) -> Option<Action> {
    let row = ui
        .add(
            egui::Image::new((tex.id(), tex.size_vec2()))
                .fit_to_exact_size(Vec2::splat(30.))
                .maintain_aspect_ratio(true)
                .sense(egui::Sense::click()),
        )
        .on_hover_text("Click to paint • Right-click for settings\nShift-click to toggle • Alt/Option-click to view alone");
    if layer.mask_settings.disabled {
        ui.painter().line_segment(
            [row.rect.left_bottom(), row.rect.right_top()],
            Stroke::new(2.5, Color32::LIGHT_RED),
        );
    }
    if layer.mask_settings.unlinked {
        ui.painter()
            .circle_filled(row.rect.right_bottom(), 3., Color32::LIGHT_BLUE);
    }
    let mut action = None;
    row.context_menu(|ui| {
        for (label, cmd) in [
            ("Mask settings…", Action::MaskSettings),
            ("Mask only", Action::MaskView),
            (
                if layer.mask_settings.disabled {
                    "Enable mask"
                } else {
                    "Disable mask"
                },
                Action::ToggleMask,
            ),
        ] {
            if ui
                .add_enabled(
                    !locked || !matches!(cmd, Action::ToggleMask),
                    egui::Button::new(label),
                )
                .clicked()
            {
                action = Some(cmd);
                ui.close();
            }
        }
    });
    if active {
        ui.painter().rect_stroke(
            row.rect,
            2.,
            Stroke::new(2., Color32::WHITE),
            egui::StrokeKind::Outside,
        );
    }
    if row.clicked() {
        let mods = ui.input(|i| i.modifiers);
        let cmd = if mods.shift {
            Action::ToggleMask
        } else if mods.alt {
            Action::MaskView
        } else {
            Action::EditMask
        };
        action = Some(cmd);
    }
    action
}

impl OxyLayerApp {
    fn add_adjustment(&mut self) {
        let mut layer = Layer::new_adjustment("Adjustment");
        let id = layer.id;
        if let Some(selection) = &self.select.pixels {
            layer.mask = selection.layer_mask(&layer);
        }
        self.checkpoint("New adjustment layer");
        self.document.insert_above_selection(layer);
        self.select.deselect();
        self.browser.query.clear();
        self.reveal_layer(id);
        self.edit_adjustment(id);
        self.status_message = "Adjustment layer added".into();
        self.document_changed();
    }

    fn edit_adjustment(&mut self, id: LayerId) {
        self.document.select_only(Some(id));
        self.enhance.canvas = false;
        self.choose_tool(crate::ActiveTool::ColorGrading);
    }

    pub(super) fn add_layer(&mut self) {
        self.checkpoint("New layer");
        let buffer = PixelBuffer::new(self.document.width, self.document.height);
        let number = self.document.layer_count() + 1;
        self.document
            .insert_above_selection(Layer::new_raster(format!("Layer {number}"), buffer));
        self.document_changed();
    }

    pub(super) fn layer_action(&mut self, id: LayerId, action: Action) {
        let Some(layer) = self.document.find_layer(id) else {
            return;
        };
        let locked = layer.locked;
        let group = layer.is_group();
        let parent_locked = self
            .document
            .state(id)
            .and_then(|s| s.parent)
            .is_some_and(|p| !self.document.unlocked(self.document.layers[p].id));
        if parent_locked
            && !matches!(
                action,
                Action::Select
                    | Action::Fold
                    | Action::LoadAlpha
                    | Action::MaskView
                    | Action::MaskSettings
            )
        {
            self.status_message = "Unlock the parent group first".into();
            return;
        }
        match action {
            Action::Select | Action::EditAdjustment if layer.is_adjustment() => {
                self.edit_adjustment(id)
            }
            Action::Select if layer.is_fill() => self.edit_design(id),
            Action::Select => {
                self.document.select_only(Some(id));
                self.select.editing = None;
                if group
                    || matches!(
                        self.active_tool,
                        crate::ActiveTool::FillLayer | crate::ActiveTool::Mask
                    )
                {
                    self.choose_tool(crate::ActiveTool::Arrange);
                }
            }
            Action::Group => self.stack_edit(id, StackEdit::Group),
            Action::Ungroup => self.stack_edit(id, StackEdit::Ungroup),
            Action::MoveInto(target) => self.stack_edit(id, StackEdit::MoveInto(target)),
            Action::MoveOut => self.stack_edit(id, StackEdit::MoveOut),
            Action::Fold => {
                if !self.browser.folded.remove(&id) {
                    self.browser.folded.insert(id);
                    if let Some(tree) = self.document.layer_tree() {
                        let i = self
                            .document
                            .layers
                            .iter()
                            .position(|l| l.id == id)
                            .unwrap();
                        if tree[tree[i].first..i].iter().any(|s| s.selected) {
                            self.document.select_only(Some(id));
                            self.choose_tool(crate::ActiveTool::Arrange);
                        }
                    }
                }
            }
            Action::EditDesign => self.edit_design(id),
            Action::Clip if !locked => {
                let clipped = layer.is_clipping_mask;
                if !clipped && self.document.state(id).and_then(|s| s.clip_base).is_none() {
                    self.status_message = "Place a base below this layer in the same group".into();
                    return;
                }
                self.checkpoint(if clipped {
                    "Release clipping mask"
                } else {
                    "Create clipping mask"
                });
                self.document.find_layer_mut(id).unwrap().is_clipping_mask = !clipped;
                self.document_changed();
            }
            Action::LoadAlpha => self.load_transparency(id),
            Action::MaskSettings => self.open_mask(id),
            Action::MaskView => self.toggle_mask_view(id),
            Action::ToggleMask => self.toggle_mask(id),
            Action::EditMask => {
                self.document.select_only(Some(id));
                self.select.editing = Some(id);
                self.choose_tool(match self.active_tool {
                    tool @ (crate::ActiveTool::Fill | crate::ActiveTool::Gradient) => tool,
                    _ => crate::ActiveTool::Brush,
                });
            }
            Action::Visibility => self.toggle_layer_visibility(id),
            Action::Rename => {
                self.show_layers_panel = true;
                self.browser.query.clear();
                self.reveal_layer(id);
                self.document.select_only(Some(id));
                let layer = self.document.find_layer(id).unwrap();
                self.layer_rename = Some(RenameLayer {
                    id,
                    name: layer.name.clone(),
                    focus: true,
                })
            }
            Action::Replace if !locked => {
                self.document.select_only(Some(id));
                self.choose_image(true);
            }
            Action::Lock => {
                self.checkpoint(if locked { "Unlock layer" } else { "Lock layer" });
                self.document.find_layer_mut(id).unwrap().locked = !locked;
                self.document_changed();
            }
            Action::Duplicate => self.stack_edit(id, StackEdit::Duplicate),
            Action::Delete if !locked => self.stack_edit(id, StackEdit::Delete),
            Action::Reorder(target) if !locked && target != id => {
                self.stack_edit(id, StackEdit::Reorder(target))
            }
            _ => {}
        }
    }

    fn layer_properties(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.document.selected_layer() else {
            return;
        };
        if !self.document.additional_layers.is_empty() {
            ui.horizontal(|ui| {
                ui.strong(format!("{} selected", self.document.selected_ids().count()));
                if ui.button("Select one").clicked() {
                    self.document.additional_layers.clear();
                }
            });
            return;
        }
        let id = layer.id;
        let Some(state) = self.document.state(id) else {
            return;
        };
        let (mut mode, mut opacity) = (layer.blend_mode, layer.opacity);
        let mut clipped = layer.is_clipping_mask;
        let mut lock_alpha = layer.lock_alpha;
        ui.add_enabled_ui(!state.locked, |ui| {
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
            ui.horizontal(|ui| {
                ui.add_enabled_ui(clipped || state.clip_base.is_some(), |ui| {
                    ui.checkbox(&mut clipped, "Clip to layer below")
                        .on_hover_text("Use the nearest unclipped layer at this level as a mask (Ctrl/Command + Alt + G)");
                });
                if let Some(base) = state.clip_base {
                    ui.add(egui::Label::new(egui::RichText::new(&self.document.layers[base].name).weak()).truncate());
                } else if clipped {
                    ui.label("Missing base");
                }
            });
            if layer.as_raster().is_some() {
                ui.checkbox(&mut lock_alpha, "Lock transparency")
                    .on_hover_text("Recolor existing pixels while preserving their opacity. Masks remain editable.");
            }
        });
        if lock_alpha != layer.lock_alpha {
            self.checkpoint("Lock transparency");
            self.document.selected_layer_mut().unwrap().lock_alpha = lock_alpha;
            self.document_changed();
        } else if clipped != layer.is_clipping_mask {
            self.layer_action(id, Action::Clip);
        } else if layer.blend_mode != mode || layer.opacity != opacity {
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
            Vec2::new(
                crate::workspace::widths(self.panel_widths, workspace.width())[0],
                (workspace.height() - 32.).clamp(110., 560.),
            ),
        );
        let mut panel = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("layers_panel")
                .max_rect(rect),
        );
        if self.select.painting_selection() {
            panel.disable();
        }
        let frame = egui::Frame::new()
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
                        self.fill_layer_menu(ui);
                        if ui
                            .button("+ Adjustment")
                            .on_hover_text(
                                "Adjust layers below. A selection becomes the layer mask.",
                            )
                            .clicked()
                        {
                            self.add_adjustment();
                        }
                    });
                });
                ui.horizontal(|ui| {
                    let search = ui.add(
                        egui::TextEdit::singleline(&mut self.browser.query)
                            .hint_text("Search layers by name or type")
                            .desired_width((ui.available_width() - 42.).max(140.)),
                    );
                    if search.changed() {
                        self.layer_rename = None;
                    }
                    if std::mem::take(&mut self.browser.focus) {
                        search.request_focus();
                    }
                    if (search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)))
                        || (!self.browser.query.is_empty()
                            && ui.button("✕").on_hover_text("Clear search").clicked())
                    {
                        self.browser.query.clear();
                    }
                });
                ui.separator();
                self.layer_properties(ui);
                ui.add_space(4.);
                let mut action = None;
                let mut renamed = None;
                let Some(tree) = self.document.layer_tree() else {
                    return;
                };
                let visible = self.browser.rows(&self.document, &tree);
                let count = visible.len();
                if count == 0 {
                    ui.weak(if self.document.layers.is_empty() {
                        "No layers yet. Click + to paint or place an image."
                    } else {
                        "No matching layers. Clear the search to see all."
                    });
                }
                let filtering = !self.browser.query.trim().is_empty();
                if filtering && count > 0 {
                    ui.horizontal(|ui| {
                        ui.weak(format!("{} matching", count));
                        let level = tree[visible[0]].parent;
                        if visible.iter().all(|&i| tree[i].parent == level)
                            && ui.button("Select results").clicked()
                        {
                            let ids: Vec<_> = visible
                                .iter()
                                .map(|&i| self.document.layers[i].id)
                                .collect();
                            self.document.select_layers(ids);
                            self.choose_tool(crate::ActiveTool::Arrange);
                        }
                    });
                }
                let height = (rect.height() - if filtering { 218. } else { 190. }).max(24.);
                let key = ui.scope_id().with(("layer focus", self.document.id));
                let focus = self.document.selected_layer_id;
                let (previous, top) = ui
                    .data_mut(|d| d.get_temp::<(Option<LayerId>, f32)>(key))
                    .unwrap_or_default();
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt((self.document.id, self.browser.query.is_empty()))
                    .max_height(height);
                // Bring the selected object into view even in a large EPS.
                if previous != focus || self.layer_rename.as_ref().is_some_and(|r| r.focus) {
                    if let Some(i) = visible
                        .iter()
                        .position(|&i| Some(self.document.layers[i].id) == focus)
                    {
                        let row = 32. + ui.spacing().item_spacing.y;
                        let offset = (i as f32 + 0.5) * row - height * 0.5;
                        if i as f32 * row < top || i as f32 * row + 32. > top + height {
                            scroll = scroll.vertical_scroll_offset(offset.max(0.));
                        }
                    }
                }
                let fixed = if self.active_tool == crate::ActiveTool::Arrange && self.show_inspector
                {
                    self.browser.alignment.key(&self.document)
                } else {
                    None
                };
                let panel = scroll.show_rows(ui, 32., count, |ui, rows| {
                    for index in rows {
                        let slot = visible[index];
                        let state = tree[slot];
                        let layer = &self.document.layers[slot];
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
                                ui.add_space(state.depth.min(5) as f32 * 10.);
                                if layer.is_group() {
                                    let folded = self.browser.folded.contains(&id);
                                    if ui
                                        .add_sized(
                                            [26., 26.],
                                            egui::Button::new(if folded { "▶" } else { "▼" }),
                                        )
                                        .on_hover_text(if folded {
                                            "Expand group"
                                        } else {
                                            "Collapse group"
                                        })
                                        .clicked()
                                    {
                                        action = Some((id, Action::Fold));
                                    }
                                }
                                if layer.is_adjustment() {
                                    if ui
                                        .add_sized(
                                            [32., 32.],
                                            egui::Button::new(egui::RichText::new("◐").size(19.)),
                                        )
                                        .on_hover_text("Edit adjustment layer")
                                        .clicked()
                                    {
                                        action = Some((id, Action::EditAdjustment));
                                    }
                                } else if layer.as_raster().is_some()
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
                                    ui.painter().rect_stroke(
                                        response.rect,
                                        2.,
                                        Stroke::new(
                                            1.,
                                            if state.selected {
                                                Color32::from_rgb(255, 123, 149)
                                            } else {
                                                Color32::from_white_alpha(38)
                                            },
                                        ),
                                        egui::StrokeKind::Outside,
                                    );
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
                                    if let Some(cmd) =
                                        mask_thumbnail(ui, tex, layer, active, state.locked)
                                    {
                                        action = Some((id, cmd));
                                    }
                                }
                                // The scroll area's content can extend past the panel.
                                // Reserve room for the lock and the right margin.
                                let width =
                                    (rect.right() - ui.next_widget_position().x - 56.).max(36.);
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
                                    let selected = state.selected;
                                    let clip = if layer.is_clipping_mask { "↳ " } else { "" };
                                    let fx = if !layer.effects.is_empty()
                                        || !layer.adjustments.is_identity()
                                    {
                                        "fx  ·  "
                                    } else {
                                        ""
                                    };
                                    let key = if fixed == Some(id) { "Key · " } else { "" };
                                    let mut name = format!("{key}{clip}{fx}{}", layer.name);
                                    if let LayerKind::Group(ids) = &layer.kind {
                                        name.push_str(&format!("  ·  {}", ids.len()));
                                    }
                                    let row = ui
                                        .add_sized(
                                            [width, 32.],
                                            egui::Button::selectable(selected, {
                                                let mut label = egui::RichText::new(name);
                                                if layer.is_group() {
                                                    label = label.strong();
                                                }
                                                if fixed == Some(id) {
                                                    label = label.color(crate::alignment::GOLD);
                                                }
                                                if !state.visible {
                                                    label = label.weak();
                                                }
                                                label
                                            })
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
                                    if !state.locked {
                                        row.dnd_set_drag_payload(id);
                                    }
                                    let inside = layer.is_group()
                                        && ui.input(|i| {
                                            i.pointer.interact_pos().is_some_and(|p| {
                                                (p.y - row.rect.center().y).abs() < 10.
                                            })
                                        });
                                    if let Some(source) = row.dnd_hover_payload::<LayerId>() {
                                        let accent = Color32::from_rgb(115, 200, 255);
                                        if inside {
                                            ui.painter().rect_filled(
                                                row.rect,
                                                4.,
                                                accent.gamma_multiply(0.28),
                                            );
                                            ui.painter().rect_stroke(
                                                row.rect,
                                                4.,
                                                Stroke::new(1., accent),
                                                egui::StrokeKind::Inside,
                                            );
                                        } else if let Some(from) = self
                                            .document
                                            .layers
                                            .iter()
                                            .position(|l| l.id == *source)
                                        {
                                            if tree[from].parent == state.parent && from != slot {
                                                let y = if from < slot {
                                                    row.rect.top()
                                                } else {
                                                    row.rect.bottom()
                                                };
                                                ui.painter().hline(
                                                    row.rect.x_range(),
                                                    y,
                                                    Stroke::new(2., accent),
                                                );
                                            }
                                        }
                                    }
                                    if let Some(source) = row.dnd_release_payload::<LayerId>() {
                                        action = Some((
                                            *source,
                                            if inside {
                                                Action::MoveInto(id)
                                            } else {
                                                Action::Reorder(id)
                                            },
                                        ));
                                    }
                                    row.context_menu(|ui| {
                                        if !layer.is_adjustment()
                                            && ui.button("Load transparency").clicked()
                                        {
                                            action = Some((id, Action::LoadAlpha));
                                            ui.close();
                                        }
                                        let label = if layer.is_clipping_mask {
                                            "Release clipping mask"
                                        } else {
                                            "Create clipping mask"
                                        };
                                        if ui
                                            .add_enabled(
                                                !state.locked
                                                    && (layer.is_clipping_mask
                                                        || state.clip_base.is_some()),
                                                egui::Button::new(label),
                                            )
                                            .clicked()
                                        {
                                            action = Some((id, Action::Clip));
                                            ui.close();
                                        }
                                        if state.parent.is_some()
                                            && ui
                                                .add_enabled(
                                                    !state.locked,
                                                    egui::Button::new("Move out of group"),
                                                )
                                                .clicked()
                                        {
                                            action = Some((id, Action::MoveOut));
                                            ui.close();
                                        }
                                        for (name, cmd) in [
                                            ("Rename", Action::Rename),
                                            ("Duplicate", Action::Duplicate),
                                            if layer.is_group() {
                                                ("Ungroup", Action::Ungroup)
                                            } else if layer.is_adjustment() {
                                                ("Edit adjustment", Action::EditAdjustment)
                                            } else if crate::design::editor(layer).is_some() {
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
                                    .button(if state.locked { "🔒" } else { "🔓" })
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
                            if !self.document.additional_layers.is_empty() {
                                ("Group", Action::Group)
                            } else if l.is_group() {
                                ("Ungroup", Action::Ungroup)
                            } else if l.is_adjustment() {
                                ("Edit…", Action::EditAdjustment)
                            } else if crate::design::editor(l).is_some() {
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
                if self.layer_rename.as_ref().is_some_and(|edit| {
                    !visible
                        .iter()
                        .any(|&i| self.document.layers[i].id == edit.id)
                }) {
                    self.layer_rename = None;
                }
                if let Some((id, name)) = renamed {
                    self.rename_layer(id, name);
                }
                if let Some((id, cmd)) = action {
                    if matches!(cmd, Action::Select) {
                        self.select_row(id, &visible, &tree, ui.input(|i| i.modifiers));
                    } else {
                        self.layer_action(id, cmd);
                    }
                }
            });
        self.paint_exclusions[0] = frame.response.rect.expand(6.);
        crate::workspace::resize(
            ui,
            frame.response.rect,
            0,
            &mut self.panel_widths,
            workspace.width(),
        );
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
    fn adjustment_from_selection_can_be_painted_duplicated_and_undone() {
        use crate::ActiveTool;
        use glam::vec2;
        use oxylayer_core::{Rgba8, Selection};
        use oxylayer_io::Project;
        let mut app = OxyLayerApp::new(None);
        let project = Project::from_image("Masks", PixelBuffer::filled(16, 8, Rgba8::RED));
        app.replace_project(project.clone(), None);
        app.enhance.canvas = true;
        app.select.pixels = Selection::from_outline(
            16,
            8,
            &[vec2(0., 0.), vec2(10., 0.), vec2(10., 8.), vec2(0., 8.)],
        );
        app.add_adjustment();
        assert_eq!(app.active_tool, ActiveTool::ColorGrading);
        assert!(app.select.pixels.is_none() && !app.enhance.canvas);
        let adjustment = app.document.selected_layer().unwrap();
        assert!(adjustment.is_adjustment() && adjustment.as_raster().is_none());
        let id = adjustment.id;
        assert_eq!(app.history.position(), 1);
        app.travel_history(false);
        assert_eq!(app.snapshot(), project);
        app.travel_history(true);
        app.document
            .selected_layer_mut()
            .unwrap()
            .adjustments
            .invert = true;
        let cyan = Rgba8::rgb(0, 255, 255);
        let output = app.document.composite();
        assert_eq!(output.get_pixel(4, 4), Some(cyan));
        assert_eq!(output.get_pixel(12, 4), Some(Rgba8::RED));
        app.layer_action(id, Action::EditMask);
        app.choose_tool(ActiveTool::Eraser);
        app.brush_settings.size = 2.;
        app.paint_at(vec2(4.5, 4.5));
        assert_eq!(app.document.composite().get_pixel(4, 4), Some(Rgba8::RED));
        app.travel_history(false);
        assert_eq!(app.document.composite(), output);
        app.layer_action(id, Action::Select);
        assert_eq!(app.active_tool, ActiveTool::ColorGrading);
        assert!(app.select.editing.is_none());
        app.layer_action(id, Action::Duplicate);
        let copy = app.document.selected_layer_mut().unwrap();
        assert_ne!(copy.id, id);
        copy.adjustments.invert = false;
        copy.mask = None;
        assert_eq!(app.document.composite(), output);
        assert_eq!(app.document.layers[0], project.document.layers[0]);
    }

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

    #[test]
    fn clipping_respects_locks_selection_bounds_and_history() {
        use crate::arrange::hit;
        use oxylayer_core::{Document, Rgba8};
        let mut app = OxyLayerApp::new(None);
        let mut doc = Document::new("hit", 8, 8);
        let bottom = doc.selected_layer_id;
        let a = doc.add_layer(Layer::new_raster(
            "base",
            PixelBuffer::filled(8, 8, Rgba8::RED),
        ));
        let b = doc.add_layer(Layer::new_raster("clear", PixelBuffer::new(8, 8)));
        doc.edit_layers(&[a, b], StackEdit::Group).unwrap();
        let group = doc.selected_layer_id.unwrap();
        doc.selected_layer_mut().unwrap().mask = Some(PixelBuffer::filled(4, 8, Rgba8::WHITE));
        let top = doc.add_layer(Layer::new_raster(
            "overlay",
            PixelBuffer::filled(8, 8, Rgba8::BLUE),
        ));
        app.document = doc;
        app.layer_action(bottom.unwrap(), Action::Clip);
        assert!(!app.history.can_undo());
        app.layer_action(top, Action::Clip);
        let inside = glam::Vec2::splat(2.);
        let outside = glam::Vec2::splat(6.);
        assert_eq!(hit(&app.document, inside), Some(top));
        assert_eq!(hit(&app.document, outside), bottom);
        app.travel_history(false);
        assert_eq!(hit(&app.document, outside), Some(top));
        app.travel_history(true);
        app.layer_action(group, Action::Lock);
        app.layer_action(b, Action::Clip);
        assert!(!app.document.find_layer(b).unwrap().is_clipping_mask);
        assert_eq!(hit(&app.document, inside), Some(top));
        app.document.find_layer_mut(group).unwrap().visible = false;
        assert_eq!(hit(&app.document, inside), bottom);
    }
}
