//! Separate changing the canvas bounds from rescaling all editable artwork.
use crate::{project_ui::styled_menu, CanvasZoom, OxyLayerApp};
use eframe::egui::{self, vec2, Color32, Key, Rect, Stroke, StrokeKind};
use oxylayer_core::{valid_dimensions, Anchor, Document, Sampling};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum SizeCommand {
    Image,
    Canvas,
}

pub(super) const COMMANDS: [SizeCommand; 2] = [SizeCommand::Image, SizeCommand::Canvas];

impl SizeCommand {
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "Image Size…",
            Self::Canvas => "Canvas Size…",
        }
    }

    fn key(self) -> Key {
        match self {
            Self::Image => Key::I,
            Self::Canvas => Key::C,
        }
    }
}

pub(super) struct Settings {
    mode: SizeCommand,
    pixels: [u32; 2],
    linked: bool,
    percent: bool,
    dpi: f32,
    sampling: Sampling,
    anchor: [Anchor; 2],
}

fn dimensions(doc: &Document) -> [u32; 2] {
    [doc.width, doc.height]
}

impl Settings {
    fn new(mode: SizeCommand, doc: &Document) -> Self {
        Self {
            mode,
            pixels: dimensions(doc),
            linked: mode == SizeCommand::Image,
            percent: false,
            dpi: doc.dpi.clamp(1., 9600.),
            sampling: doc.sampling,
            anchor: [Anchor::Center; 2],
        }
    }

    fn set_axis(&mut self, axis: usize, value: u32, original: [u32; 2]) {
        self.pixels[axis] = value;
        if self.linked {
            let ratio = value as f64 / original[axis] as f64;
            self.pixels[1 - axis] = (original[1 - axis] as f64 * ratio).round().max(1.) as u32;
        }
    }

    fn changed(&self, doc: &Document) -> bool {
        self.pixels != dimensions(doc)
            || (self.mode == SizeCommand::Image
                && (self.dpi != doc.dpi || self.sampling != doc.sampling))
    }

    fn inputs(&mut self, ui: &mut egui::Ui, original: [u32; 2]) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.percent, false, "Pixels");
            ui.selectable_value(&mut self.percent, true, "Percent");
            if ui.checkbox(&mut self.linked, "Lock aspect ratio").changed() && self.linked {
                self.set_axis(0, self.pixels[0], original);
            }
        });
        ui.horizontal(|ui| {
            for (axis, label) in ["Width", "Height"].into_iter().enumerate() {
                ui.label(label);
                if self.percent {
                    let mut value = 100. * self.pixels[axis] as f64 / original[axis] as f64;
                    if ui
                        .add(
                            egui::DragValue::new(&mut value)
                                .speed(0.5)
                                .range(0.001..=3_276_800.)
                                .max_decimals(3)
                                .suffix("%"),
                        )
                        .changed()
                    {
                        let pixels = (original[axis] as f64 * value / 100.).round().max(1.) as u32;
                        self.set_axis(axis, pixels, original);
                    }
                } else {
                    let mut value = self.pixels[axis];
                    if ui
                        .add(
                            egui::DragValue::new(&mut value)
                                .range(1..=32768)
                                .clamp_existing_to_range(false)
                                .suffix(" px"),
                        )
                        .changed()
                    {
                        self.set_axis(axis, value, original);
                    }
                }
            }
        });
    }

    fn image_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Resolution");
            ui.add(
                egui::DragValue::new(&mut self.dpi)
                    .range(1.0..=9600.)
                    .max_decimals(0)
                    .suffix(" dpi"),
            );
            let [w, h] = self.pixels;
            ui.weak(format!(
                "{:.2} × {:.2} in",
                w as f32 / self.dpi,
                h as f32 / self.dpi
            ));
        });
        ui.horizontal(|ui| {
            ui.label("Raster sampling");
            ui.selectable_value(&mut self.sampling, Sampling::Bilinear, "Bilinear")
                .on_hover_text("Blend neighboring pixels for smooth edges");
            ui.selectable_value(&mut self.sampling, Sampling::Nearest, "Nearest neighbor")
                .on_hover_text("Keep hard pixel edges for pixel art");
        });
        ui.label("Scales all layers, including locked layers. Source pixels stay intact. DPI alone changes print size.");
    }

    fn canvas_controls(
        &mut self,
        ui: &mut egui::Ui,
        original: [u32; 2],
        texture: Option<egui::TextureId>,
    ) {
        use Anchor::{Center, End, Start};
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label("Anchor");
                ui.spacing_mut().item_spacing = vec2(3., 3.);
                for (y, row) in [(Start, "Top"), (Center, "Middle"), (End, "Bottom")] {
                    ui.horizontal(|ui| {
                        for (x, col) in [(Start, "left"), (Center, "center"), (End, "right")] {
                            let selected = self.anchor == [x, y];
                            let label = if selected { "●" } else { "○" };
                            if ui
                                .add_sized([26., 23.], egui::Button::new(label).selected(selected))
                                .on_hover_text(format!("{row} {col}"))
                                .clicked()
                            {
                                self.anchor = [x, y];
                            }
                        }
                    });
                }
            });
            ui.add_space(12.);
            ui.vertical(|ui| {
                ui.label("New bounds");
                let (rect, _) = ui.allocate_exact_size(vec2(220., 77.), egui::Sense::hover());
                let old = vec2(original[0] as f32, original[1] as f32);
                let new = vec2(self.pixels[0] as f32, self.pixels[1] as f32);
                let shift = vec2(
                    self.anchor[0].offset(original[0], self.pixels[0]) as f32,
                    self.anchor[1].offset(original[1], self.pixels[1]) as f32,
                );
                let bounds = Rect::from_min_size(egui::Pos2::ZERO, new)
                    .union(Rect::from_min_size(shift.to_pos2(), old));
                let scale = (rect.shrink(3.).size() / bounds.size()).min_elem();
                let origin = rect.center() - bounds.center().to_vec2() * scale;
                let painter = ui.painter();
                let old_rect = Rect::from_min_size(origin + shift * scale, old * scale);
                let new_rect = Rect::from_min_size(origin, new * scale);
                painter.rect_filled(rect, 4., Color32::from_gray(16));
                painter.rect_filled(new_rect, 1., Color32::from_gray(52));
                painter.rect_filled(old_rect, 1., Color32::from_gray(75));
                if let Some(id) = texture {
                    let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
                    painter.image(id, old_rect, uv, Color32::from_gray(85));
                    painter
                        .with_clip_rect(new_rect)
                        .image(id, old_rect, uv, Color32::WHITE);
                }
                painter.rect_stroke(
                    new_rect,
                    1.,
                    Stroke::new(1.5, Color32::from_rgb(255, 59, 92)),
                    StrokeKind::Inside,
                );
                ui.weak(format!(
                    "Layer offset   X {:+} px    Y {:+} px",
                    shift.x, shift.y
                ));
            });
        });
        ui.label(
            "The anchor stays fixed. Layers keep their size and any pixels outside the canvas.",
        );
    }
}

impl OxyLayerApp {
    pub(super) fn image_menu(&mut self, ui: &mut egui::Ui) {
        styled_menu(ui, "Image", |ui| {
            for command in COMMANDS {
                let shortcut = egui::KeyboardShortcut::new(
                    egui::Modifiers::COMMAND | egui::Modifiers::ALT,
                    command.key(),
                );
                if ui
                    .add(
                        egui::Button::new(command.label())
                            .shortcut_text(ui.ctx().format_shortcut(&shortcut)),
                    )
                    .clicked()
                {
                    ui.close();
                    self.open_size(command);
                }
            }
        });
    }

    pub(super) fn open_size(&mut self, command: SizeCommand) {
        if self.select.painting_selection() || self.design.pen.has_points() {
            self.status_message = "Finish Quick Mask or the current path before resizing".into();
            return;
        }
        if self.new_canvas.is_some()
            || self.export.is_some()
            || self.sizing.is_some()
            || self.show_shortcuts
            || self.brushes.browsing()
            || self.layer_rename.is_some()
            || self.gesture.is_some()
            || self.moving_pixels()
            || self.painting.is_some()
            || self.retouch.painting()
            || self.navigating()
        {
            return;
        }
        self.sizing = Some(Settings::new(command, &self.document));
    }

    pub(super) fn size_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut settings) = self.sizing.take() else {
            return;
        };
        let limit = ctx.input(|i| i.max_texture_side.min(32768)) as u32;
        let original = dimensions(&self.document);
        // A numeric field consumes Enter to commit its value and drops focus
        // while being drawn. Check focus before rendering the dialog.
        let submit = !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::Enter));
        let modal = egui::Modal::new(egui::Id::unique("document_size")).show(ctx, |ui| {
            ui.set_width(368.);
            ui.spacing_mut().item_spacing.y = 6.;
            ui.heading(settings.mode.label().trim_end_matches('…'));
            ui.weak(format!("Original   {} × {} px", original[0], original[1]));
            ui.separator();
            settings.inputs(ui, original);
            ui.separator();
            match settings.mode {
                SizeCommand::Image => settings.image_controls(ui),
                SizeCommand::Canvas => settings.canvas_controls(
                    ui,
                    original,
                    self.canvas_texture.as_ref().map(|t| t.id()),
                ),
            }
            ui.separator();
            let [w, h] = settings.pixels;
            let valid = valid_dimensions(w, h) && w.max(h) <= limit;
            if valid {
                ui.strong(format!("Result   {w} × {h} px"));
                if settings.pixels != original && self.select.pixels.is_some() {
                    ui.weak("Resizing clears the current pixel selection.");
                }
            } else {
                ui.colored_label(
                    Color32::LIGHT_RED,
                    format!("Maximum 100 MP and {limit} px per side on this device."),
                );
            }
            ui.add_space(4.);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let enabled = valid && settings.changed(&self.document);
                let apply = ui
                    .add_enabled(
                        enabled,
                        egui::Button::new("Apply")
                            .selected(enabled)
                            .min_size(vec2(72., 26.)),
                    )
                    .clicked();
                if ui.button("Cancel").clicked() {
                    ui.close();
                    return false;
                }
                if ui.button("Reset").clicked() {
                    settings = Settings::new(settings.mode, &self.document);
                    return false;
                }
                apply || (enabled && submit)
            })
            .inner
        });
        if modal.inner {
            if let Err(e) = self.apply_size(&settings) {
                self.status_message = e.into();
                self.sizing = Some(settings);
            }
        } else if !modal.should_close() {
            self.sizing = Some(settings);
        }
    }

    fn apply_size(&mut self, settings: &Settings) -> Result<(), &'static str> {
        let [w, h] = settings.pixels;
        let before = self.snapshot();
        let label = match settings.mode {
            SizeCommand::Image => {
                if !self
                    .document
                    .resize_image(w, h, settings.dpi, settings.sampling)?
                {
                    return Ok(());
                }
                "Image size"
            }
            SizeCommand::Canvas => {
                if !self.document.resize_canvas(w, h, settings.anchor) {
                    return Ok(());
                }
                "Canvas size"
            }
        };
        self.history.push_named(&before, label);
        if settings.pixels != dimensions(&before.document) {
            self.cancel_mask_drag();
            self.cancel_gradient();
            self.design.cancel();
            self.retouch.reset_source();
            self.select.deselect();
            self.crop = Default::default();
            self.canvas_zoom = CanvasZoom::Fit;
        }
        self.previews.clear();
        self.mask_previews.clear();
        self.thumbnails.clear();
        self.document_changed();
        self.status_message = format!("{label} · {w} × {h} px · {} dpi", self.document.dpi);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
