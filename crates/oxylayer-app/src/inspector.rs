use crate::{ActiveTool, OxyLayerApp, TOOL_STRIP_MARGIN, TOOL_STRIP_WIDTH};
use eframe::egui::{self, Color32, CornerRadius, Key, Pos2, Rect, Stroke, Vec2};

impl OxyLayerApp {
    pub(super) fn inspector_rect(&self, total_rect: Rect) -> Rect {
        let width = crate::workspace::widths(self.panel_widths, total_rect.width())[1];
        let inspector_panel_height = (total_rect.height() - 32.0).clamp(110.0, 580.0);
        Rect::from_min_size(
            Pos2::new(
                total_rect.max.x - TOOL_STRIP_WIDTH - TOOL_STRIP_MARGIN - width - 12.0,
                total_rect.min.y + 16.0,
            ),
            Vec2::new(width, inspector_panel_height),
        )
    }

    pub(super) fn inspector(&mut self, ui: &mut egui::Ui, total_rect: Rect) {
        if self.show_inspector {
            let inspector_panel_rect = self.inspector_rect(total_rect);
            let inspector_panel_height = inspector_panel_rect.height();
            let mut inspector_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("inspector_panel")
                    .max_rect(inspector_panel_rect),
            );
            let frame = egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(28, 29, 34, 235))
                .corner_radius(CornerRadius::same(18))
                .stroke(Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                ))
                .inner_margin(14.0)
                .show(&mut inspector_ui, |ui| {
                    ui.horizontal(|ui| {
                        let title = match self.active_tool {
                            ActiveTool::Arrange => "Arrange",
                            ActiveTool::Select if self.select.painting_selection() => "Quick Mask",
                            ActiveTool::Select => "Select & Refine",
                            ActiveTool::Crop => "Crop",
                            ActiveTool::Text => "Text",
                            ActiveTool::Shape => "Shape",
                            ActiveTool::Pen => "Pen",
                            ActiveTool::Retouch => "Retouch",
                            ActiveTool::Brush => "Brush",
                            ActiveTool::Eraser => "Eraser",
                            ActiveTool::Fill => "Fill",
                            ActiveTool::FillLayer => "Fill Layer",
                            ActiveTool::Mask => "Layer Mask",
                            ActiveTool::Gradient => "Gradient",
                            ActiveTool::Eyedropper => "Eyedropper",
                            ActiveTool::Effects => "Effects",
                            ActiveTool::ColorGrading => "Color Adjustments",
                        };
                        ui.label(
                            egui::RichText::new(title)
                                .size(15.0)
                                .strong()
                                .color(Color32::from_rgb(240, 240, 245)),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(
                                    egui::RichText::new("✕")
                                        .size(12.0)
                                        .color(Color32::from_rgb(160, 160, 170)),
                                )
                                .clicked()
                            {
                                self.show_inspector = false;
                            }
                            if matches!(self.active_tool, ActiveTool::Brush | ActiveTool::Eraser)
                                && ui.button("Library…").clicked()
                            {
                                self.brushes.open_browser();
                            }
                        });
                    });

                    ui.add_space(8.0);

                    // Keep the last swatch and the end of a gradient clickable
                    // when the scroll handle expands on hover.
                    let bar = &mut ui.spacing_mut().scroll;
                    bar.floating_allocated_width = bar.bar_width;
                    let scroll = egui::ScrollArea::vertical()
                        .max_height((inspector_panel_height - 64.0).max(24.0));
                    scroll.show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(7.0, 10.0);

                        match self.active_tool {
                            ActiveTool::Arrange => self.arrange_controls(ui),
                            ActiveTool::Select => self.selection_controls(ui),
                            ActiveTool::Crop => self.crop_controls(ui),
                            ActiveTool::Text | ActiveTool::Shape => self.design_controls(ui),
                            ActiveTool::FillLayer => self.fill_layer_controls(ui),
                            ActiveTool::Mask => self.mask_inspector(ui),
                            ActiveTool::Pen => self.pen_controls(ui),
                            ActiveTool::Retouch => self.retouch_controls(ui),
                            ActiveTool::Brush
                            | ActiveTool::Eraser
                            | ActiveTool::Eyedropper
                            | ActiveTool::Fill
                            | ActiveTool::Gradient => self.paint_controls(ui),
                            ActiveTool::Effects | ActiveTool::ColorGrading => {
                                self.effects_controls(ui)
                            }
                        }
                    });
                });
            self.paint_exclusions[1] = frame.response.rect.expand(6.);
            crate::workspace::resize(
                ui,
                frame.response.rect,
                1,
                &mut self.panel_widths,
                total_rect.width(),
            );
        }
    }
    pub(super) fn choose_tool(&mut self, tool: ActiveTool) {
        self.finish_quick(true);
        self.cancel_mask_drag();
        // Pixel and design tools edit a single explicit layer.
        if !matches!(
            tool,
            ActiveTool::Arrange | ActiveTool::Crop | ActiveTool::Eyedropper
        ) {
            self.document.additional_layers.clear();
        }
        if tool != ActiveTool::Crop {
            self.crop = Default::default();
        }
        self.cancel_gradient();
        self.cancel_move();
        if !matches!(
            tool,
            ActiveTool::Mask
                | ActiveTool::Brush
                | ActiveTool::Eraser
                | ActiveTool::Fill
                | ActiveTool::Gradient
        ) {
            self.select.editing = None;
            if self.select.mask_view.take().is_some() {
                self.needs_recomposite = true;
            }
        }
        self.design.cancel();
        self.select.cancel_drag();
        if tool != ActiveTool::Retouch {
            self.retouch.reset_source();
        }
        self.painting = None;
        if self.active_tool != tool {
            self.line_anchor = None;
        }
        self.active_tool = tool;
        self.show_inspector = true;
        self.brush_settings.is_eraser = tool == ActiveTool::Eraser;
    }

    pub(super) fn editor_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input()
            || egui::Popup::is_any_open(ctx)
            || self.painting.is_some()
            || self.retouch.painting()
        {
            return;
        }
        // A long render may batch key-down and modifier release into the
        // same frame. Read the modifiers carried by each key event.
        let events = ctx.input(|i| {
            i.events
                .iter()
                .filter(|e| {
                    matches!(
                        e,
                        egui::Event::Key { pressed: true, .. }
                            | egui::Event::Copy
                            | egui::Event::Cut
                            | egui::Event::PasteImage(_)
                    )
                })
                .cloned()
                .collect::<Vec<_>>()
        });
        for event in events {
            if self.sizing.is_some() {
                break;
            }
            match event {
                egui::Event::Cut => self.run_edit(crate::edit::Command::Cut),
                egui::Event::Copy => self.run_edit(crate::edit::Command::Copy),
                egui::Event::PasteImage(image) if !self.select.painting_selection() => {
                    self.paste_event(&image)
                }
                egui::Event::Key {
                    key: Key::Q | Key::R | Key::Quote | Key::Semicolon,
                    repeat: true,
                    ..
                } => {}
                egui::Event::Key { key, modifiers, .. } => self.editor_key(key, modifiers),
                _ => {}
            }
        }
    }

    fn editor_key(&mut self, key: Key, mods: egui::Modifiers) {
        use crate::edit::Command;
        use crate::layer_ui::Action;
        if self.navigating() {
            return;
        }
        if mods.command && !mods.alt {
            use crate::view_ui::ViewCommand;
            let view = match key {
                Key::Plus | Key::Equals => Some(ViewCommand::ZoomIn),
                Key::Minus => Some(ViewCommand::ZoomOut),
                Key::R => Some(ViewCommand::Rulers),
                Key::Quote => Some(ViewCommand::Grid),
                Key::Semicolon => Some(ViewCommand::Guides),
                Key::Num0 => Some(ViewCommand::FitCanvas),
                Key::Num1 => Some(ViewCommand::ActualSize),
                _ => None,
            };
            if let Some(cmd) = view {
                self.run_view_command(cmd);
                return;
            }
        }
        if self.select.painting_selection() {
            self.quick_key(key, mods);
            return;
        }
        let selected = self.document.selected_layer_id;
        if self.active_tool == ActiveTool::Pen {
            match key {
                Key::Z if mods.command && !mods.shift && self.design.pen.undo() => return,
                Key::Escape => return self.choose_tool(ActiveTool::Arrange),
                Key::Enter => return self.finish_pen(false),
                Key::Delete | Key::Backspace => {
                    self.design.pen.undo();
                    return;
                }
                _ => {}
            }
        }
        if mods.command {
            match key {
                Key::D => self.select.deselect(),
                Key::G if mods.alt => {
                    if let Some(id) =
                        selected.filter(|_| self.document.additional_layers.is_empty())
                    {
                        self.layer_action(id, Action::Clip);
                    }
                }
                Key::G => {
                    if let Some(id) = selected {
                        self.stack_edit(
                            id,
                            if mods.shift {
                                oxylayer_core::StackEdit::Ungroup
                            } else {
                                oxylayer_core::StackEdit::Group
                            },
                        );
                    }
                }
                Key::F => {
                    self.show_layers_panel = true;
                    self.browser.focus = true;
                }
                Key::A => self.run_edit(Command::SelectAll),
                Key::I if mods.alt => self.open_size(crate::sizing::SizeCommand::Image),
                Key::C if mods.alt => self.open_size(crate::sizing::SizeCommand::Canvas),
                Key::I if mods.shift => self.select.invert(),
                Key::Z => self.travel_history(mods.shift),
                Key::Y => self.travel_history(true),
                Key::C if !mods.alt => self.run_edit(if mods.shift {
                    Command::Merged
                } else {
                    Command::Copy
                }),
                Key::X if mods.command_only() => self.run_edit(Command::Cut),
                Key::V if !mods.alt => self.run_edit(if mods.shift {
                    Command::InPlace
                } else {
                    Command::Paste
                }),
                Key::J => self.run_edit(Command::Duplicate),
                _ => {}
            }
            return;
        }
        if mods.alt || mods.ctrl {
            return;
        }
        match key {
            Key::Escape if self.cancel_mask_drag() => {}
            Key::Escape if self.cancel_gradient() => {}
            Key::Escape if self.select.mask_view.take().is_some() => {
                self.needs_recomposite = true;
                self.status_message = "Showing artwork".into();
            }
            Key::Escape if self.active_tool == ActiveTool::Mask => {
                self.choose_tool(ActiveTool::Arrange)
            }
            Key::Escape if self.active_tool == ActiveTool::Crop => {
                self.choose_tool(ActiveTool::Arrange)
            }
            Key::Escape => {
                if !self.select.cancel_drag() {
                    self.select.deselect();
                }
            }
            Key::Enter if self.active_tool == ActiveTool::Crop => self.apply_crop(),
            Key::F1 => self.show_shortcuts = true,
            Key::Q => self.start_quick(true),
            Key::W => {
                self.select.shape = crate::select::Shape::Wand;
                self.choose_tool(ActiveTool::Select);
            }
            Key::L | Key::M => {
                self.select.shape = if key == Key::L {
                    crate::select::Shape::Lasso
                } else {
                    crate::select::Shape::Rectangle
                };
                self.choose_tool(ActiveTool::Select);
            }
            Key::T => self.choose_tool(ActiveTool::Text),
            Key::P => self.choose_tool(ActiveTool::Pen),
            Key::U => self.choose_tool(ActiveTool::Shape),
            Key::C => self.choose_tool(ActiveTool::Crop),
            Key::V => self.choose_tool(ActiveTool::Arrange),
            Key::J => self.choose_retouch(crate::retouch::Mode::Repair),
            Key::H => self.choose_retouch(crate::retouch::Mode::Heal),
            Key::S => self.choose_retouch(crate::retouch::Mode::Clone),
            Key::B => self.choose_tool(ActiveTool::Brush),
            Key::F => self.choose_tool(ActiveTool::Fill),
            Key::G => self.choose_tool(ActiveTool::Gradient),
            Key::E => self.choose_tool(ActiveTool::Eraser),
            Key::I => self.choose_tool(ActiveTool::Eyedropper),
            Key::X => self.swap_colors(),
            Key::D => self.reset_colors(),
            Key::Delete | Key::Backspace => {
                if self.active_tool == ActiveTool::Shape
                    && self.edit_anchor(oxylayer_vector::NodeEdit::Delete)
                {
                    return;
                }
                if self.active_tool == ActiveTool::Crop {
                    self.crop = Default::default();
                } else if self.select.pixels.is_some() {
                    self.clear_selection_pixels();
                } else if self.active_tool != ActiveTool::Select && self.select.editing.is_none() {
                    if let Some(id) = selected {
                        self.layer_action(id, Action::Delete);
                    }
                }
            }
            Key::F2 => {
                if let Some(id) = selected {
                    self.layer_action(id, Action::Rename);
                }
            }
            Key::OpenBracket => self.brush_settings.size = (self.brush_settings.size - 2.).max(1.),
            Key::CloseBracket => {
                self.brush_settings.size = (self.brush_settings.size + 2.).min(512.)
            }
            _ if matches!(self.active_tool, ActiveTool::Arrange | ActiveTool::Mask) => {
                let direction = match key {
                    Key::ArrowLeft => -glam::Vec2::X,
                    Key::ArrowRight => glam::Vec2::X,
                    Key::ArrowDown => glam::Vec2::Y,
                    Key::ArrowUp => -glam::Vec2::Y,
                    _ => return,
                };
                let delta = direction * if mods.shift { 10. } else { 1. };
                if self.active_tool == ActiveTool::Mask {
                    self.nudge_mask(delta);
                } else {
                    self.nudge(delta);
                }
            }
            _ => {}
        }
    }

    fn arrange_controls(&mut self, ui: &mut egui::Ui) {
        if self.select.pixels.is_some() {
            ui.label(
                "Drag inside the selection to move pixels to a new layer. Esc cancels the drag.",
            );
            if ui.button("Deselect").clicked() {
                self.select.deselect();
            }
            ui.separator();
        }
        ui.horizontal(|ui| {
            if ui.button("Place Image…").clicked() {
                self.choose_image(false);
            }
            if ui
                .add_enabled(
                    self.document.selected_layer().is_some_and(|l| {
                        self.document.additional_layers.is_empty()
                            && self.document.unlocked(l.id)
                            && l.as_raster().is_some()
                    }),
                    egui::Button::new("Replace…"),
                )
                .clicked()
            {
                self.choose_image(true);
            }
        });
        ui.separator();
        self.boolean_controls(ui);
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.snapping, "Enable snapping")
                .on_hover_text("Snap to the canvas, layers and enabled layout lines. Hold Alt/Option to bypass.");
            ui.checkbox(&mut self.layout.options.smart, "Smart guides")
                .on_hover_text("Show alignments and distances while moving. With snapping on, match equal gaps between layers.");
        });
        let Some(layer) = self.document.selected_layer() else {
            ui.weak("Select a layer or place an image.");
            return;
        };
        let multiple = crate::arrange::multiple(&self.document);
        let title = if self.document.additional_layers.is_empty() {
            layer.name.clone()
        } else {
            format!("{} layers selected", self.document.selected_ids().count())
        };
        ui.add(egui::Label::new(egui::RichText::new(title).strong()).truncate());
        if layer.is_adjustment() && !multiple {
            ui.weak("Drag this row in Layers to change which artwork it affects.");
            if ui.button("Edit adjustment").clicked() {
                self.enhance.canvas = false;
                self.choose_tool(ActiveTool::ColorGrading);
            }
            self.mask_controls(ui);
            return;
        }
        let Some((mut t, size)) = crate::arrange::frame(&self.document) else {
            ui.weak("Show the selection and unlock its members to arrange it.");
            if self.document.additional_layers.is_empty() {
                self.mask_controls(ui);
            }
            return;
        };
        let initial = (t, size);
        let mut center = t.to_affine2(size.x, size.y).transform_point2(size * 0.5);
        let mut dimensions = size * t.scale.abs();
        let mut position = center - dimensions * 0.5;
        let mut angle = t.rotation.to_degrees();
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label("X");
            changed |= ui
                .add(egui::DragValue::new(&mut position.x).suffix(" px"))
                .changed();
            ui.label("Y");
            changed |= ui
                .add(egui::DragValue::new(&mut position.y).suffix(" px"))
                .changed();
        });
        center = position + dimensions * 0.5;
        ui.horizontal(|ui| {
            for (index, label) in ["W", "H"].into_iter().enumerate() {
                ui.label(label);
                let mut d = dimensions[index];
                if ui
                    .add(
                        egui::DragValue::new(&mut d)
                            .range(1.0..=1_000_000.)
                            .clamp_existing_to_range(false)
                            .suffix(" px"),
                    )
                    .changed()
                {
                    let ratio = d / dimensions[index];
                    t.scale *= ratio;
                    dimensions *= ratio;
                    changed = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Rotation");
            if multiple {
                for (label, delta) in [("−90°", -90f32), ("+90°", 90f32)] {
                    if ui.button(label).clicked() {
                        t.rotation = delta.to_radians();
                        changed = true;
                    }
                }
            } else if ui
                .add(egui::DragValue::new(&mut angle).speed(0.5).suffix("°"))
                .changed()
            {
                t.rotation = angle.to_radians();
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Flip horizontal").clicked() {
                t.scale.x *= -1.;
                changed = true;
            }
            if ui.button("Flip vertical").clicked() {
                t.scale.y *= -1.;
                changed = true;
            }
        });
        ui.separator();
        ui.strong("Align to canvas");
        let canvas = glam::vec2(self.document.width as f32, self.document.height as f32);
        let [min, _, max] = crate::arrange::bounds(t, size);
        let extent = (max - min) * 0.5;
        for (axis, names) in [["Left", "Center", "Right"], ["Top", "Middle", "Bottom"]]
            .into_iter()
            .enumerate()
        {
            ui.horizontal(|ui| {
                for (name, target) in names.into_iter().zip([
                    extent[axis],
                    canvas[axis] * 0.5,
                    canvas[axis] - extent[axis],
                ]) {
                    if ui.add_sized([76., 24.], egui::Button::new(name)).clicked() {
                        center[axis] = target;
                        changed = true;
                    }
                }
            });
        }
        if multiple {
            ui.weak("Drag the round handle to rotate the selection.");
        } else if let Some(tool) = crate::design::editor(layer) {
            let id = layer.id;
            if ui
                .button(match tool {
                    ActiveTool::Text => "Edit text",
                    ActiveTool::FillLayer => "Edit fill",
                    _ => "Edit shape",
                })
                .clicked()
            {
                self.edit_design(id);
            }
        }
        if self.document.additional_layers.is_empty() {
            self.mask_controls(ui);
        }
        if changed {
            t.translation += center - t.to_affine2(size.x, size.y).transform_point2(size * 0.5);
            let before = self.snapshot();
            self.record_control(&before, ui.ctx());
            crate::arrange::apply_frame(&mut self.document, &before.document, t, initial);
            self.document_changed();
        }
    }

    fn paint_controls(&mut self, ui: &mut egui::Ui) {
        if self
            .document
            .selected_layer()
            .is_some_and(|l| l.mask.is_some())
            && self.active_tool != ActiveTool::Eyedropper
        {
            ui.horizontal(|ui| {
                ui.label("Paint on");
                if self
                    .document
                    .selected_layer()
                    .is_some_and(|l| l.is_group() || l.is_adjustment() || l.is_fill())
                {
                    self.select.editing = self.document.selected_layer_id;
                } else {
                    ui.selectable_value(&mut self.select.editing, None, "Image");
                }
                ui.selectable_value(
                    &mut self.select.editing,
                    self.document.selected_layer_id,
                    "Mask",
                );
            });
            if let Some(id) = self.select.editing {
                ui.horizontal(|ui| {
                    if ui.button("Mask settings…").clicked() {
                        self.open_mask(id);
                    }
                    self.mask_view_button(ui, id);
                });
            }
            if self.select.editing.is_some()
                && matches!(self.active_tool, ActiveTool::Brush | ActiveTool::Eraser)
            {
                ui.weak("Brush reveals pixels. Eraser hides them.");
            }
        }
        ui.spacing_mut().item_spacing.y = 6.;
        if self.active_tool != ActiveTool::Eraser && self.select.editing.is_none() {
            self.paint_colors(ui);
        }
        if self.active_tool == ActiveTool::Eyedropper {
            ui.separator();
            self.sampler_controls(ui);
            return;
        }
        if matches!(self.active_tool, ActiveTool::Fill | ActiveTool::Gradient) {
            self.fill_controls(ui);
            return;
        }
        self.brush_library(ui);
        self.paint_modes(ui);
        use crate::brushes::Section;
        ui.horizontal(|ui| {
            let section = &mut self.brushes.section;
            ui.selectable_value(section, Section::Tip, "Tip");
            ui.selectable_value(section, Section::Texture, "Texture");
            ui.selectable_value(section, Section::Stroke, "Stroke");
        });
        ui.separator();
        match self.brushes.section {
            Section::Tip => self.brush_tip_controls(ui),
            Section::Texture => self.brush_texture_controls(ui),
            Section::Stroke => self.stroke_controls(ui),
        }
    }

    fn brush_tip_controls(&mut self, ui: &mut egui::Ui) {
        self.brush_sliders(ui);
        ui.add(egui::Slider::new(&mut self.brush_settings.flow, 0.0..=1.).text("Flow"))
            .on_hover_text("How quickly overlapping marks build up to the stroke opacity");
        let mut spacing = (self.brush_settings.spacing * 100.).round() as u32;
        if ui
            .add(
                egui::Slider::new(&mut spacing, 1..=200)
                    .suffix("%")
                    .text("Spacing"),
            )
            .on_hover_text("Distance between marks as a percentage of brush size")
            .changed()
        {
            self.brush_settings.spacing = spacing as f32 / 100.;
        }
        let tip = &mut self.stroke_options.tip;
        ui.add(
            egui::Slider::new(&mut tip.roundness, 5..=100)
                .suffix("%")
                .text("Roundness"),
        );
        let image = self.brush_settings.texture.mask.is_some();
        ui.add_enabled(
            tip.roundness < 100 || image,
            egui::Slider::new(&mut tip.angle, -180..=180)
                .suffix("°")
                .text("Angle"),
        );
        if image {
            ui.weak("The image defines the tip edge. Clear it in Texture for a round brush.");
        }
    }

    fn stroke_controls(&mut self, ui: &mut egui::Ui) {
        let opts = &mut self.stroke_options;
        ui.checkbox(&mut opts.smoothing, "Smoothing")
            .on_hover_text("Round curves even at 0%. Turn off for straight segments.");
        ui.add_enabled_ui(opts.smoothing, |ui| {
            ui.add(
                egui::Slider::new(&mut opts.stabilization, 0..=100)
                    .suffix("%")
                    .text("Stabilize"),
            );
            ui.add_enabled_ui(opts.stabilization > 0, |ui| {
                ui.checkbox(&mut opts.catch_up, "Catch up while paused");
                ui.checkbox(&mut opts.finish_at_cursor, "Finish at cursor on release");
            });
        });
        ui.separator();
        ui.strong("Pen pressure");
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut opts.pressure_size, "Size");
            ui.checkbox(&mut opts.pressure_opacity, "Opacity");
            ui.checkbox(&mut opts.pressure_flow, "Flow");
            ui.checkbox(&mut opts.pressure_grain, "Grain");
            ui.checkbox(&mut opts.pressure_scatter, "Scatter");
        });
        ui.add_enabled(
            opts.pressure_size,
            egui::Slider::new(&mut opts.min_size, 0..=100)
                .suffix("%")
                .text("Min size"),
        );
        crate::painting::pressure_curve(ui, opts);
        ui.weak("Requires pressure data from your device. Set grain and scatter in Texture.");
    }

    pub(super) fn brush_sliders(&mut self, ui: &mut egui::Ui) {
        let b = &mut self.brush_settings;
        ui.add(
            egui::Slider::new(&mut b.size, 1.0..=512.)
                .text("Size")
                .suffix(" px"),
        );
        ui.add_enabled(
            self.active_tool == ActiveTool::Retouch || b.texture.mask.is_none(),
            egui::Slider::new(&mut b.hardness, 0.0..=1.).text("Hardness"),
        );
        ui.add(egui::Slider::new(&mut b.opacity, 0.0..=1.).text("Opacity"));
    }

    pub(super) fn paint_cursor(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
    ) {
        let view = self.projection(canvas);
        let Some(pos) = response.hover_pos().filter(|p| view.contains(*p)) else {
            return;
        };
        if response.ctx.input(|i| i.key_down(Key::Space)) {
            return;
        }
        if self.active_tool == ActiveTool::Eyedropper || self.quick_sample(&response.ctx) {
            if !self.paint_exclusions.iter().any(|r| r.contains(pos))
                && !egui::Popup::is_any_open(&response.ctx)
            {
                self.sample_cursor(response, painter, canvas, pos);
            }
        } else if matches!(
            self.active_tool,
            ActiveTool::Eraser | ActiveTool::Brush | ActiveTool::Retouch
        ) {
            let Some(l) = self.document.selected_layer() else {
                return;
            };
            let diameter = self.brush_settings.size;
            let texture = &self.brush_settings.texture;
            let retouch = self.active_tool == ActiveTool::Retouch;
            let (major, minor) = if retouch {
                oxylayer_brush::BrushTip::default().axes(diameter)
            } else {
                texture.axes(self.stroke_options.tip, diameter)
            };
            let matrix = if !retouch && self.select.editing == Some(l.id) {
                l.mask_matrix()
            } else {
                None
            }
            .unwrap_or_else(|| l.transform.to_affine2(1., 1.));
            let project = |offset: glam::Vec2| {
                let d = matrix.transform_vector2(offset) * self.zoom;
                view.flat(pos) + egui::vec2(d.x, d.y)
            };
            let points = if !retouch && texture.mask.is_some() {
                [
                    major + minor,
                    major - minor,
                    -major - minor,
                    -major + minor,
                    major + minor,
                ]
                .into_iter()
                .map(project)
                .collect::<Vec<_>>()
            } else {
                (0..=48)
                    .map(|i| {
                        let (sin, cos) = (i as f32 * std::f32::consts::TAU / 48.).sin_cos();
                        project(major * cos + minor * sin)
                    })
                    .collect::<Vec<_>>()
            };
            self.tip_outlines(response, painter, canvas, pos, points);
            response.ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_uses_key_event_modifiers_even_after_release() {
        let mut app = OxyLayerApp::new(None);
        app.add_layer();
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        });
        ctx.run_ui(input, |ui| app.editor_shortcuts(ui.ctx()))
            .textures_delta
            .clear();
        assert!(!app.has_unsaved_changes());
    }
}
