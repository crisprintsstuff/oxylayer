//! Transient source coordinates and gesture state for raster retouching.
use crate::{ActiveTool, OxyLayerApp};
use eframe::egui::{self, Color32, Key, PointerButton, Rect, Stroke};
use glam::Vec2;
use oxylayer_brush::{RetouchMode, RetouchStroke};
use oxylayer_core::LayerId;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Repair,
    Heal,
    Clone,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Repair => "Spot Repair",
            Self::Heal => "Healing Brush",
            Self::Clone => "Clone Stamp",
        }
    }
}

#[derive(Default)]
pub(super) struct Retouch {
    mode: Mode,
    visible: bool,
    aligned: bool,
    picking: bool,
    layer: Option<LayerId>,
    source: Option<Vec2>,
    offset: Option<Vec2>,
    stroke: Option<RetouchStroke>,
    recorded: bool,
}

impl Retouch {
    pub fn painting(&self) -> bool {
        self.stroke.is_some()
    }

    pub fn reset_source(&mut self) {
        self.picking = false;
        self.source = None;
        self.offset = None;
        self.stroke = None;
        self.layer = None;
    }

    fn finish(&mut self) {
        self.stroke = None;
        if !self.aligned {
            self.offset = None;
        }
    }

    fn target(&mut self, id: Option<LayerId>) {
        if self.layer != id {
            self.reset_source();
            self.layer = id;
        }
    }
}

impl OxyLayerApp {
    pub(super) fn choose_retouch(&mut self, mode: Mode) {
        self.choose_tool(ActiveTool::Retouch);
        self.retouch.picking = false;
        self.retouch.mode = mode;
    }

    pub(super) fn retouch_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (mode, label) in [
                (Mode::Repair, "Repair"),
                (Mode::Heal, "Heal"),
                (Mode::Clone, "Clone"),
            ] {
                if ui
                    .selectable_value(&mut self.retouch.mode, mode, label)
                    .changed()
                {
                    self.retouch.picking = false;
                }
            }
        });
        ui.strong(self.retouch.mode.name());
        ui.weak(match self.retouch.mode {
            Mode::Repair => "Brush over a small blemish to replace it with nearby texture.",
            Mode::Heal => "Blend sampled detail with the surrounding color.",
            Mode::Clone => "Copy pixels directly from the source.",
        });
        if self.retouch.mode != Mode::Repair {
            ui.horizontal(|ui| {
                ui.toggle_value(&mut self.retouch.picking, "Pick source");
                ui.label(if self.retouch.picking {
                    "Click the canvas"
                } else {
                    "or Alt/Option-click"
                });
            });
            ui.horizontal(|ui| {
                if ui
                    .checkbox(&mut self.retouch.aligned, "Aligned")
                    .on_hover_text("Keep the same offset between strokes")
                    .changed()
                {
                    self.retouch.offset = None;
                }
                if ui
                    .add_enabled(
                        self.retouch.source.is_some(),
                        egui::Button::new("Clear source"),
                    )
                    .clicked()
                {
                    self.retouch.reset_source();
                }
            });
        }
        ui.separator();
        self.brush_sliders(ui);
        ui.separator();
        if ui
            .checkbox(&mut self.retouch.visible, "Sample visible layers")
            .changed()
        {
            self.retouch.reset_source();
        }
        ui.weak("To keep the original, add a blank layer above it and sample visible layers.");
    }

    fn retouch_at(&mut self, point: Vec2, pick: bool) {
        self.retouch.target(self.document.selected_layer_id);
        let Some(layer) = self.document.selected_layer().filter(|l| {
            l.as_raster().is_some()
                && self
                    .document
                    .state(l.id)
                    .is_some_and(|s| s.visible && !s.locked)
        }) else {
            self.status_message = "Select a visible, unlocked image layer to retouch".into();
            return;
        };
        let id = layer.id;
        let size = layer.transform_size().unwrap();
        let forward = layer.transform.to_affine2(size.x, size.y);
        let Some(inverse) = layer.transform.to_inverse_affine2(size.x, size.y) else {
            return;
        };
        let position = inverse.transform_point2(point);
        if position.min_element() < 0. || position.cmpge(size).any() {
            if let Some(stroke) = &mut self.retouch.stroke {
                stroke.pause();
            }
            return;
        }
        let center = position.floor() + 0.5;
        if pick {
            self.retouch.picking = false;
            self.retouch.source = Some(center);
            self.retouch.offset = None;
            self.status_message = "Source set • Drag to retouch".into();
            return;
        }
        if !self.retouch.painting() {
            let mode = if self.retouch.mode == Mode::Repair {
                RetouchMode::Repair
            } else {
                let Some(source) = self.retouch.source else {
                    self.status_message = "Alt/Option-click to set a source first".into();
                    return;
                };
                let offset = *self.retouch.offset.get_or_insert(source - center);
                if self.retouch.mode == Mode::Clone {
                    RetouchMode::Clone(offset)
                } else {
                    RetouchMode::Heal(offset)
                }
            };
            let visible = self
                .retouch
                .visible
                .then(|| (self.document.composite(), forward));
            self.retouch.stroke = Some(
                RetouchStroke::new(
                    layer.as_raster().unwrap(),
                    visible,
                    mode,
                    // A dotted paint preset must not leave holes in a repair.
                    &oxylayer_brush::BrushSettings {
                        spacing: oxylayer_brush::BrushSettings::default().spacing,
                        ..self.brush_settings.clone()
                    },
                )
                .with_alpha_lock(layer.lock_alpha),
            );
            self.retouch.recorded = false;
        }
        let before = (!self.retouch.recorded).then(|| self.snapshot());
        let target = self
            .document
            .selected_layer_mut()
            .unwrap()
            .as_raster_mut()
            .unwrap();
        let selection = self.select.pixels.as_ref();
        let stroke = self.retouch.stroke.as_mut().unwrap();
        if stroke.paint(target, position, |local| {
            selection.map_or(1., |s| {
                s.sample(forward.transform_point2(local)) as f32 / 255.
            })
        }) {
            if let Some(before) = before {
                self.history.push_named(&before, self.retouch.mode.name());
                self.retouch.recorded = true;
                self.status_message = self.retouch.mode.name().into();
            }
            self.thumbnails.remove(&id);
            self.document_changed();
        }
    }

    pub(super) fn retouch_canvas(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
    ) {
        self.retouch.target(self.document.selected_layer_id);
        let ctx = &response.ctx;
        // Start at the press, before egui's drag threshold. Keep the press
        // modifiers even if the key and button are released in the same frame.
        let (down, pan, press) = ctx.input(|i| {
            let press = i.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers,
                } => Some((*pos, modifiers.alt)),
                _ => None,
            });
            (i.pointer.primary_down(), i.key_down(Key::Space), press)
        });
        let zoom = self.zoom;
        let to_canvas = |pos: egui::Pos2| {
            let d = (pos - canvas.min) / zoom;
            Vec2::new(d.x, d.y)
        };
        if let Some((pos, alt)) = press.filter(|(p, _)| {
            !pan && canvas.contains(*p)
                && (response.is_pointer_button_down_on()
                    || response.clicked_by(PointerButton::Primary)
                    || response.drag_stopped_by(PointerButton::Primary))
        }) {
            let pick = self.retouch.mode != Mode::Repair && (alt || self.retouch.picking);
            self.retouch_at(to_canvas(pos), pick);
        }
        let hover = response
            .hover_pos()
            .filter(|p| canvas.contains(*p) && !pan)
            .map(to_canvas);
        if self.retouch.painting() {
            if let Some(point) = hover {
                self.retouch_at(point, false);
            } else if let Some(stroke) = &mut self.retouch.stroke {
                stroke.pause();
            }
            if !down {
                if !self.retouch.recorded {
                    self.status_message =
                        "No pixels changed • Check source, selection and brush size".into();
                }
                self.retouch.finish();
            }
        }
        if self.retouch.mode == Mode::Repair {
            return;
        }
        let (Some(source), Some(layer)) = (self.retouch.source, self.document.selected_layer())
        else {
            return;
        };
        let Some(size) = layer.transform_size() else {
            return;
        };
        let forward = layer.transform.to_affine2(size.x, size.y);
        let point = match (hover, self.retouch.offset) {
            (Some(cursor), Some(offset)) => cursor + forward.transform_vector2(offset),
            _ => forward.transform_point2(source),
        };
        let pos = canvas.min + egui::vec2(point.x, point.y) * self.zoom;
        let painter = painter.with_clip_rect(canvas);
        for stroke in [
            Stroke::new(3., Color32::BLACK),
            Stroke::new(1., Color32::from_rgb(115, 235, 220)),
        ] {
            painter.circle_stroke(pos, 6., stroke);
            for v in [egui::vec2(10., 0.), egui::vec2(0., 10.)] {
                painter.line_segment([pos - v, pos + v], stroke);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    use oxylayer_core::{PixelBuffer, Rgba8, Selection};
    use oxylayer_io::Project;

    fn editor() -> OxyLayerApp {
        let mut app = OxyLayerApp::new(None);
        let mut image = PixelBuffer::filled(24, 12, Rgba8::WHITE);
        for x in 0..10 {
            image.set_pixel(x, 5, Rgba8::BLUE);
        }
        app.replace_project(Project::from_image("Retouch", image), None);
        app.choose_retouch(Mode::Clone);
        app.brush_settings.size = 1.;
        app
    }

    #[test]
    fn transformed_stroke_respects_selection_and_mask_and_undo_is_atomic() {
        let mut app = editor();
        let layer = app.document.selected_layer_mut().unwrap();
        let mask = PixelBuffer::filled(24, 12, Rgba8::WHITE);
        layer.mask = Some(mask.clone());
        layer.transform.scale.x = -1.;
        app.select.pixels = Selection::from_outline(
            24,
            12,
            &[vec2(5., 0.), vec2(10., 0.), vec2(10., 12.), vec2(5., 12.)],
        );
        let before = app.snapshot();
        app.retouch_at(vec2(23.5, 5.5), true);
        app.retouch_at(vec2(11.5, 5.5), false);
        assert!(!app.history.can_undo());
        app.retouch_at(vec2(2.5, 5.5), false);
        app.retouch.finish();
        let after = app.snapshot();
        let layer = after.document.selected_layer().unwrap();
        assert_eq!(layer.mask.as_ref(), Some(&mask));
        for x in 12..22 {
            let expected = if (14..19).contains(&x) {
                Rgba8::BLUE
            } else {
                Rgba8::WHITE
            };
            assert_eq!(layer.as_raster().unwrap().get_pixel(x, 5), Some(expected));
        }
        assert_eq!(app.history.position(), 1);
        app.travel_history(false);
        assert_eq!(app.snapshot(), before);
        app.retouch_at(vec2(11.5, 5.5), false);
        app.retouch.finish();
        assert!(app.history.can_redo());
        app.travel_history(true);
        assert_eq!(app.snapshot(), after);
    }

    #[test]
    fn visible_sampling_clones_to_a_translated_blank_layer_and_keeps_original() {
        let mut app = editor();
        let original = app.document.selected_layer().unwrap().clone();
        app.add_layer();
        app.document
            .selected_layer_mut()
            .unwrap()
            .transform
            .translation
            .x = 2.;
        app.retouch.visible = true;
        app.retouch_at(vec2(9.5, 5.5), true);
        app.retouch_at(vec2(16.5, 5.5), false);
        app.retouch.finish();
        assert_eq!(app.document.find_layer(original.id), Some(&original));
        assert_eq!(app.document.composite().get_pixel(16, 5), Some(Rgba8::BLUE));
        app.travel_history(false);
        assert_eq!(
            app.document.composite().get_pixel(16, 5),
            Some(Rgba8::WHITE)
        );
    }

    #[test]
    fn aligned_reuses_offset_and_unaligned_restarts_at_source() {
        for aligned in [true, false] {
            let mut app = editor();
            app.retouch.aligned = aligned;
            app.retouch_at(vec2(9., 5.), true);
            for x in [12., 14.] {
                app.retouch_at(vec2(x, 5.), false);
                app.retouch.finish();
            }
            let pixels = app.document.composite();
            assert_eq!(pixels.get_pixel(12, 5), Some(Rgba8::BLUE));
            let expected = if aligned { Rgba8::WHITE } else { Rgba8::BLUE };
            assert_eq!(pixels.get_pixel(14, 5), Some(expected));
        }
    }

    #[test]
    fn no_source_or_ineligible_layer_leaves_document_clean() {
        let mut app = editor();
        app.retouch_at(vec2(12., 5.), false);
        app.retouch_at(vec2(1., 5.), true);
        app.document.selected_layer_mut().unwrap().locked = true;
        app.retouch_at(vec2(12., 5.), false);
        let layer = app.document.selected_layer_mut().unwrap();
        layer.locked = false;
        layer.visible = false;
        app.retouch_at(vec2(12., 5.), false);
        assert!(!app.history.can_undo());
        assert!(!app.document_dirty);
        app.add_layer();
        app.retouch_at(vec2(12., 5.), false);
        assert!(app.retouch.source.is_none());
        assert!(!app.retouch.painting());
    }
}
