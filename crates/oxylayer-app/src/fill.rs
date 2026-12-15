//! Bucket clicks and one-gesture gradients on raster layers and masks.
//! The drag preview is applied only to a rendering snapshot.
use crate::{select, ActiveTool, OxyLayerApp};
use eframe::egui::{self, Color32, Rect, Stroke};
use glam::Vec2;
use oxylayer_core::{
    fill::{Fill, Paint},
    Document, Layer, LayerId, Rgba8, Selection,
};
use oxylayer_vector::{GradientKind, Spread};

#[derive(Clone, Copy)]
struct Drag {
    target: LayerId,
    mask: bool,
    points: [Vec2; 2],
}

pub(super) struct Settings {
    tolerance: u8,
    contiguous: bool,
    opacity: u8,
    hide: bool,
    transparent: bool,
    reverse: bool,
    kind: GradientKind,
    spread: Spread,
    drag: Option<Drag>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tolerance: 12,
            contiguous: true,
            opacity: 100,
            hide: false,
            transparent: false,
            reverse: false,
            kind: GradientKind::Linear,
            spread: Spread::Pad,
            drag: None,
        }
    }
}

impl Settings {
    fn gradient(&self, points: [Vec2; 2]) -> Fill {
        Fill::Gradient {
            points,
            kind: self.kind,
            spread: if self.kind == GradientKind::Angular {
                Spread::Pad
            } else {
                self.spread
            },
            reverse: self.reverse,
        }
    }
}

fn apply(doc: &mut Document, selection: Option<&Selection>, paint: Paint) -> bool {
    let Some(layer) = doc.selected_layer_mut() else {
        return false;
    };
    let transform = layer.transform;
    let placement = if paint.mask {
        layer.mask_matrix()
    } else {
        None
    };
    let editing = paint.mask.then_some(layer.id);
    let Some(buffer) = select::paint_target(layer, editing) else {
        return false;
    };
    let matrix = placement
        .unwrap_or_else(|| transform.to_affine2(buffer.width() as f32, buffer.height() as f32));
    paint.apply(buffer, matrix, selection)
}

// Keep preview work proportional to the viewport. Resizing around the layer's
// pivot keeps canvas-space endpoints aligned even under rotation and flips.
fn shrink(layer: &mut Layer) {
    let Some(size) = layer.transform_size() else {
        return;
    };
    let ratio = 768. / size.max_element();
    if ratio >= 1. {
        return;
    }
    let small = (size * ratio).round().max(Vec2::ONE);
    if let Some(buffer) = layer.as_raster_mut() {
        *buffer = buffer.resize_bilinear(small.x as u32, small.y as u32);
    } else if let oxylayer_core::LayerKind::Fill(f) = &layer.kind {
        // Shrink the temporary paint surface with the mask. Keeping the
        // original fill dimensions here would apply the preview scale twice.
        layer.kind = oxylayer_core::LayerKind::Raster(f.drawing().render(ratio));
    }
    layer.resize_mask(small.x as u32, small.y as u32);
    layer.transform.translation += (size - small) * layer.transform.pivot;
    layer.transform.scale *= size / small;
}

impl OxyLayerApp {
    fn paint_for(&self, fill: Fill) -> Paint {
        let mask = self.select.editing.is_some();
        let gradient = matches!(fill, Fill::Gradient { .. });
        let mut start = self.brush_settings.color;
        start.a = 255;
        let end = if mask {
            start = if self.fill.hide && !gradient {
                Rgba8::TRANSPARENT
            } else {
                Rgba8::WHITE
            };
            Rgba8::TRANSPARENT
        } else if gradient && self.fill.transparent {
            Rgba8 { a: 0, ..start }
        } else {
            self.colors.background()
        };
        Paint {
            fill,
            start,
            end,
            opacity: self.fill.opacity as f32 / 100.,
            mask,
            lock_alpha: !mask && self.document.selected_layer().is_some_and(|l| l.lock_alpha),
        }
    }

    fn fill_target(&self) -> Option<LayerId> {
        let layer = self.document.selected_layer()?;
        let state = self.document.state(layer.id)?;
        (state.visible
            && !state.locked
            && self.select.can_paint(layer)
            && self
                .select
                .editing
                .is_none_or(|id| id == layer.id && layer.mask.is_some()))
        .then_some(layer.id)
    }

    fn commit_fill(&mut self, fill: Fill) {
        let Some(id) = self.fill_target() else {
            self.status_message = "Select a visible, unlocked image or mask.".into();
            return;
        };
        let paint = self.paint_for(fill);
        let before = self.snapshot();
        if !apply(&mut self.document, self.select.pixels.as_ref(), paint) {
            self.status_message =
                "No pixels changed. Check the target, selection and opacity.".into();
            return;
        }
        let label = if matches!(fill, Fill::Gradient { .. }) {
            "Gradient"
        } else {
            "Fill"
        };
        self.history.push_named(&before, label);
        if paint.mask {
            self.mask_previews.remove(&id);
        } else {
            self.thumbnails.remove(&id);
            self.remember_ink();
        }
        self.status_message = label.into();
        self.document_changed();
    }

    pub(super) fn cancel_gradient(&mut self) -> bool {
        let had_drag = self.fill.drag.take().is_some();
        self.needs_recomposite |= had_drag;
        had_drag
    }

    pub(super) fn preview_gradient(&self, doc: &mut Document) -> bool {
        let Some(drag) = self.fill.drag else {
            return false;
        };
        let Some(layer) = doc.selected_layer_mut().filter(|l| l.id == drag.target) else {
            return false;
        };
        shrink(layer);
        apply(
            doc,
            self.select.pixels.as_ref(),
            self.paint_for(self.fill.gradient(drag.points)),
        );
        true
    }

    pub(super) fn fill_canvas(&mut self, response: &egui::Response, canvas: Rect) {
        let gradient = self.active_tool == ActiveTool::Gradient;
        if !gradient && self.active_tool != ActiveTool::Fill {
            return;
        }
        let ctx = &response.ctx;
        let primary = egui::PointerButton::Primary;
        let blocked = ctx.input(|i| {
            !i.focused || i.key_down(egui::Key::Space) || i.key_pressed(egui::Key::Escape)
        }) || self.brushes.browsing()
            || self.show_shortcuts
            || self.export.is_some()
            || self.new_canvas.is_some()
            || self.layer_rename.is_some()
            || egui::Popup::is_any_open(ctx);
        if blocked {
            self.cancel_gradient();
            return;
        }
        let zoom = self.zoom;
        let world = |pos: egui::Pos2| {
            let p = (pos - canvas.min) / zoom;
            Vec2::new(p.x, p.y)
        };
        let inside = |pos: egui::Pos2| {
            canvas.contains(pos)
                && response.rect.contains(pos)
                && !self.paint_exclusions.iter().any(|r| r.contains(pos))
        };
        if response.hover_pos().is_some_and(inside) {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if !gradient {
            if let Some(pos) = response
                .interact_pointer_pos()
                .filter(|p| response.clicked_by(primary) && inside(*p))
            {
                self.commit_fill(Fill::Bucket {
                    seed: world(pos),
                    tolerance: self.fill.tolerance,
                    contiguous: self.fill.contiguous,
                });
            }
            return;
        }

        // Use the actual button positions, even if press, motion and release
        // arrive together or the pointer moves again after release.
        let (origin, release, pos, down, shift) = ctx.input(|i| {
            let button = |pressed| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::PointerButton {
                        pos,
                        button,
                        pressed: state,
                        ..
                    } if *button == primary && *state == pressed => Some(*pos),
                    _ => None,
                })
            };
            (
                button(true),
                button(false),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.modifiers.shift,
            )
        });
        if let Some(start) = origin
            .filter(|p| inside(*p) && (response.is_pointer_button_down_on() || release.is_some()))
            .map(world)
        {
            let Some(target) = self.fill_target() else {
                self.status_message = "Select a visible, unlocked image or mask.".into();
                return;
            };
            self.fill.drag = Some(Drag {
                target,
                mask: self.select.editing.is_some(),
                points: [start, start],
            });
        }
        let Some(mut drag) = self.fill.drag else {
            return;
        };
        if self.fill_target() != Some(drag.target)
            || drag.mask != self.select.editing.is_some()
            || (!down && release.is_none())
        {
            self.cancel_gradient();
            return;
        }
        let a = drag.points[0];
        let Some(mut b) = release.or(pos).map(world) else {
            self.cancel_gradient();
            return;
        };
        if shift {
            let v = b - a;
            let step = std::f32::consts::FRAC_PI_4;
            b = a + Vec2::from_angle((v.to_angle() / step).round() * step) * v.length();
        }
        if release.is_some() {
            self.cancel_gradient();
            if a.distance(b) * zoom >= 1. {
                self.commit_fill(self.fill.gradient([a, b]));
            }
        } else if b != drag.points[1] {
            drag.points[1] = b;
            self.fill.drag = Some(drag);
            self.needs_recomposite = true;
        }
    }

    pub(super) fn gradient_guide(&self, p: &egui::Painter, canvas: Rect) {
        let Some(drag) = self.fill.drag else {
            return;
        };
        let points = drag
            .points
            .map(|pt| canvas.min + egui::vec2(pt.x, pt.y) * self.zoom);
        p.line_segment(points, Stroke::new(3., Color32::BLACK));
        p.line_segment(points, Stroke::new(1., Color32::WHITE));
        for pt in points {
            p.circle(pt, 5., Color32::WHITE, Stroke::new(1.5, Color32::BLACK));
        }
    }

    fn gradient_strip(&self, ui: &mut egui::Ui) {
        let paint = self.paint_for(self.fill.gradient([Vec2::ZERO, Vec2::X]));
        let colors = if paint.mask {
            [Color32::WHITE, Color32::BLACK]
        } else {
            [paint.start, paint.end].map(|c| Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a))
        };
        let (r, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 16.), egui::Sense::hover());
        if !paint.mask && self.fill.transparent {
            egui::color_picker::show_color_at(ui.painter(), Color32::TRANSPARENT, r);
        }
        let [a, b] = if self.fill.reverse {
            [colors[1], colors[0]]
        } else {
            colors
        };
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(r.left_top(), a);
        mesh.colored_vertex(r.right_top(), b);
        mesh.colored_vertex(r.right_bottom(), b);
        mesh.colored_vertex(r.left_bottom(), a);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(mesh);
    }

    pub(super) fn fill_controls(&mut self, ui: &mut egui::Ui) {
        let mask = self.select.editing.is_some();
        ui.separator();
        ui.add(
            egui::Slider::new(&mut self.fill.opacity, 0..=100)
                .text("Opacity")
                .suffix("%"),
        );
        if self.active_tool == ActiveTool::Fill {
            if mask {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.fill.hide, false, "Reveal");
                    ui.selectable_value(&mut self.fill.hide, true, "Hide");
                });
            }
            ui.add(
                egui::Slider::new(&mut self.fill.tolerance, 0..=100)
                    .text("Tolerance")
                    .suffix("%"),
            );
            ui.checkbox(&mut self.fill.contiguous, "Contiguous pixels only");
            ui.label("Click to fill similar pixels on the selected target.");
            let label = if self.select.pixels.is_some() {
                "Fill selection"
            } else if mask {
                "Fill whole mask"
            } else {
                "Fill whole layer"
            };
            if ui.button(label).clicked() {
                self.commit_fill(Fill::Solid);
            }
        } else {
            ui.horizontal(|ui| {
                for (kind, name) in [
                    (GradientKind::Linear, "Linear"),
                    (GradientKind::Radial, "Radial"),
                    (GradientKind::Angular, "Angular"),
                ] {
                    ui.selectable_value(&mut self.fill.kind, kind, name);
                }
            });
            if self.fill.kind != GradientKind::Angular {
                ui.horizontal(|ui| {
                    ui.label("Edges");
                    for (spread, name) in [
                        (Spread::Pad, "Extend"),
                        (Spread::Repeat, "Repeat"),
                        (Spread::Reflect, "Mirror"),
                    ] {
                        ui.selectable_value(&mut self.fill.spread, spread, name);
                    }
                });
            }
            if mask {
                ui.label("White reveals and black hides.");
            } else {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.fill.transparent, false, "To background");
                    ui.selectable_value(&mut self.fill.transparent, true, "To transparent");
                });
            }
            ui.checkbox(&mut self.fill.reverse, "Reverse");
            self.gradient_strip(ui);
            ui.label("Drag on the canvas to preview. Release to apply, hold Shift to snap or press Esc to cancel.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layer_ui::Action;
    use oxylayer_core::PixelBuffer;
    use oxylayer_io::{ImageCodec, Project, ProjectFile};

    #[test]
    fn transparency_lock_survives_save_and_protects_fill_and_gradient() {
        let mut image = PixelBuffer::new(9, 3);
        image.set_pixel(4, 1, Rgba8::new(20, 30, 40, 88));
        let mut app = OxyLayerApp::new(None);
        app.replace_project(Project::from_image("Edges", image), None);
        app.document.selected_layer_mut().unwrap().lock_alpha = true;
        app.choose_tool(ActiveTool::Fill);
        app.brush_settings.color = Rgba8::RED;
        app.commit_fill(Fill::Solid);
        let image = app.document.layers[0].as_raster().unwrap();
        assert_eq!(image.get_pixel(0, 1), Some(Rgba8::TRANSPARENT));
        assert_eq!(image.get_pixel(4, 1), Some(Rgba8::new(255, 0, 0, 88)));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lock.oxy");
        ProjectFile::save_project(&app.snapshot(), &path).unwrap();
        app.replace_project(ProjectFile::load_project(path).unwrap(), None);
        app.choose_tool(ActiveTool::Gradient);
        app.commit_fill(app.fill.gradient([Vec2::ZERO, Vec2::new(8., 0.)]));
        let image = app.document.layers[0].as_raster().unwrap();
        assert_eq!(image.get_pixel(8, 1), Some(Rgba8::TRANSPARENT));
        let p = image.get_pixel(4, 1).unwrap();
        assert_eq!(p.a, 88);
        assert!(p.g > 0);
    }

    #[test]
    fn image_fill_and_gradient_mask_survive_save_reopen_and_export() {
        let mut app = OxyLayerApp::new(None);
        app.replace_project(Project::from_image("Wash", PixelBuffer::new(9, 3)), None);
        let id = app.document.selected_layer_id.unwrap();
        app.document.selected_layer_mut().unwrap().mask =
            Some(PixelBuffer::filled(9, 3, Rgba8::WHITE));
        app.choose_tool(ActiveTool::Fill);
        app.brush_settings.color = Rgba8::BLUE;
        app.commit_fill(Fill::Solid);
        let solid = app.snapshot();
        app.choose_tool(ActiveTool::Gradient);
        app.layer_action(id, Action::EditMask);
        assert_eq!(app.active_tool, ActiveTool::Gradient);
        app.commit_fill(app.fill.gradient([Vec2::splat(0.5), Vec2::new(8.5, 0.5)]));
        let layer = app.document.selected_layer().unwrap();
        assert_eq!(
            layer.as_raster(),
            solid.document.selected_layer().unwrap().as_raster()
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Wash.oxy");
        ProjectFile::save_project(&app.snapshot(), &file).unwrap();
        let reopened = ProjectFile::load_project(file).unwrap();
        assert_eq!(reopened, app.snapshot());
        let png = dir.path().join("Wash.png");
        ImageCodec::save_png(&reopened.effects.render(&reopened.document), &png).unwrap();
        let pixels = ImageCodec::load_image(png).unwrap();
        assert_eq!(pixels.get_pixel(0, 1), Some(Rgba8::BLUE));
        assert_eq!(pixels.get_pixel(4, 1).unwrap().a, 128);
        assert_eq!(pixels.get_pixel(8, 1).unwrap().a, 0);
        app.travel_history(false);
        assert_eq!(app.snapshot(), solid);
    }

    #[test]
    fn isolated_gradient_tracks_a_moved_mask_without_touching_the_project() {
        let mut app = OxyLayerApp::new(None);
        app.replace_project(
            Project::from_image("Mask", PixelBuffer::filled(16, 4, Rgba8::RED)),
            None,
        );
        let layer = app.document.selected_layer_mut().unwrap();
        layer.mask = Some(PixelBuffer::filled(16, 4, Rgba8::WHITE));
        layer.offset_mask(Vec2::new(4., 0.));
        let id = layer.id;
        app.toggle_mask_view(id);
        app.choose_tool(ActiveTool::Gradient);
        let before = app.snapshot();
        let points = [Vec2::new(4.5, 0.5), Vec2::new(12.5, 0.5)];
        app.fill.drag = Some(Drag {
            target: id,
            mask: true,
            points,
        });
        app.update_texture(&egui::Context::default());
        let preview = app.rendered.clone().unwrap();
        assert_eq!(preview.get_pixel(2, 0), Some(Rgba8::BLACK));
        assert_eq!(preview.get_pixel(4, 0), Some(Rgba8::WHITE));
        assert_eq!(preview.get_pixel(12, 0), Some(Rgba8::BLACK));
        assert_eq!(app.snapshot(), before);
        app.cancel_gradient();
        app.commit_fill(app.fill.gradient(points));
        assert_eq!(
            app.document.selected_layer().unwrap().mask_preview(16, 4),
            Some(preview)
        );
    }

    #[test]
    fn fill_mask_preview_preserves_local_bounds_without_resizing_the_document() {
        let mut app = OxyLayerApp::new(None);
        app.replace_project(
            Project::from_image("Large", PixelBuffer::new(1536, 16)),
            None,
        );
        let mut layer = Layer::new_fill(
            "Sky",
            oxylayer_vector::FillLayer::solid(1536, 16, Rgba8::RED),
        );
        layer.mask = Some(PixelBuffer::filled(1536, 16, Rgba8::WHITE));
        let id = app.document.add_layer(layer);
        app.choose_tool(ActiveTool::Gradient);
        app.layer_action(id, Action::EditMask);
        app.fill.drag = Some(Drag {
            target: id,
            mask: true,
            points: [Vec2::ZERO, Vec2::new(1536., 0.)],
        });
        let mut preview = app.document.clone();
        assert!(app.preview_gradient(&mut preview));
        let image = preview.composite();
        for (x, alpha) in [(1, 255), (768, 128), (1534, 0)] {
            assert!(image.get_pixel(x, 8).unwrap().a.abs_diff(alpha) <= 1);
        }
        let original = app.document.selected_layer().unwrap();
        assert!(original.is_fill());
        assert_eq!(original.mask.as_ref().unwrap().width(), 1536);
    }

    #[test]
    fn reduced_gradient_preview_keeps_the_original_canvas_endpoints() {
        let mut app = OxyLayerApp::new(None);
        app.replace_project(
            Project::from_image("Large", PixelBuffer::new(2048, 32)),
            None,
        );
        app.choose_tool(ActiveTool::Gradient);
        app.reset_colors();
        let layer = app.document.selected_layer_mut().unwrap();
        layer.transform.translation = Vec2::new(100., -25.);
        layer.transform.pivot = Vec2::new(0.25, 0.75);
        layer.transform.rotation = 0.9;
        layer.transform.scale = Vec2::new(-1.25, 2.);
        let matrix = layer.transform.to_affine2(2048., 32.);
        let points = [0., 2048.].map(|x| matrix.transform_point2(Vec2::new(x, 0.)));
        app.fill.drag = Some(Drag {
            target: layer.id,
            mask: false,
            points,
        });
        let mut preview = app.snapshot();
        assert!(app.preview_gradient(&mut preview.document));
        let layer = preview.document.selected_layer().unwrap();
        let pixels = layer.as_raster().unwrap();
        let w = pixels.width();
        assert!(w < 2048);
        let reduced = layer.transform.to_affine2(w as f32, pixels.height() as f32);
        assert!(reduced.transform_point2(Vec2::ZERO).distance(points[0]) < 0.001);
        assert!(
            reduced
                .transform_point2(Vec2::new(w as f32, 0.))
                .distance(points[1])
                < 0.001
        );
        assert_eq!(pixels.get_pixel(0, 0), Some(Rgba8::BLACK));
        assert_eq!(pixels.get_pixel(w - 1, 0), Some(Rgba8::WHITE));
        assert_eq!(
            app.document
                .selected_layer()
                .unwrap()
                .as_raster()
                .unwrap()
                .width(),
            2048
        );
    }

    #[test]
    fn hidden_locked_and_unchanged_fills_keep_redo() {
        let mut app = OxyLayerApp::new(None);
        app.replace_project(
            Project::from_image("Wash", PixelBuffer::filled(4, 4, Rgba8::WHITE)),
            None,
        );
        app.choose_tool(ActiveTool::Fill);
        app.brush_settings.color = Rgba8::BLACK;
        app.commit_fill(Fill::Solid);
        app.travel_history(false);
        let before = app.snapshot();
        app.document.selected_layer_mut().unwrap().locked = true;
        app.commit_fill(Fill::Solid);
        app.document.selected_layer_mut().unwrap().locked = false;
        app.document.selected_layer_mut().unwrap().visible = false;
        app.commit_fill(Fill::Solid);
        app.document.selected_layer_mut().unwrap().visible = true;
        app.brush_settings.color = Rgba8::WHITE;
        app.commit_fill(Fill::Solid);
        assert_eq!(app.snapshot(), before);
        assert!(app.history.can_redo());
        assert!(!app.history.can_undo());
    }
}
