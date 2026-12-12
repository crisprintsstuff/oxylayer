use crate::{ActiveTool, OxyLayerApp};
use eframe::egui::{self, Color32, PointerButton, Pos2, Rect, Stroke};
use glam::Vec2;
use oxylayer_core::{Document, LayerId, Transform2D};
use oxylayer_io::Project;

fn canvas_size(doc: &Document) -> Vec2 {
    Vec2::new(doc.width as f32, doc.height as f32)
}

pub(super) fn hit(doc: &Document, point: Vec2) -> Option<LayerId> {
    doc.layers.iter().rev().find_map(|layer| {
        if !layer.visible || layer.locked || layer.opacity <= 0.0 {
            return None;
        }
        let size = layer.size()?;
        let local = layer
            .transform
            .to_inverse_affine2(size.x, size.y)?
            .transform_point2(point);
        if local.min_element() < 0.0 {
            return None;
        }
        if local.x >= size.x || local.y >= size.y {
            return None;
        }
        let visible = if let Some(buffer) = layer.as_raster() {
            buffer.get_pixel(local.x as u32, local.y as u32)?.a > 0
        } else if matches!(layer.kind, oxylayer_core::LayerKind::Text(_)) {
            // Make whitespace between letters selectable too.
            true
        } else {
            let preview = layer.drawing()?.render((512. / size.max_element()).min(1.));
            let p = local / size * Vec2::new(preview.width() as f32, preview.height() as f32);
            preview.get_pixel(p.x as u32, p.y as u32)?.a > 0
        };
        (visible
            && layer.mask.as_ref().is_none_or(|m| {
                m.get_pixel(local.x as u32, local.y as u32)
                    .is_some_and(|p| p.a > 0)
            }))
        .then_some(layer.id)
    })
}

// Corners alternate with edge midpoints. The opposite handle stays fixed.
const HANDLES: [Vec2; 8] = [
    Vec2::ZERO,
    Vec2::new(0.5, 0.),
    Vec2::X,
    Vec2::new(1., 0.5),
    Vec2::ONE,
    Vec2::new(0.5, 1.),
    Vec2::Y,
    Vec2::new(0., 0.5),
];

fn bounds(t: Transform2D, size: Vec2) -> [Vec2; 3] {
    let matrix = t.to_affine2(size.x, size.y);
    let corners =
        [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE].map(|p| matrix.transform_point2(p * size));
    let min = corners.into_iter().reduce(Vec2::min).unwrap();
    let max = corners.into_iter().reduce(Vec2::max).unwrap();
    [min, (min + max) * 0.5, max]
}

fn snap(doc: &Document, t: &mut Transform2D, size: Vec2, threshold: f32) {
    let edges = bounds(*t, size);
    let canvas = canvas_size(doc);
    let mut best = Vec2::splat(threshold);
    let mut compare = |targets: [Vec2; 3]| {
        for edge in edges {
            for target in targets {
                let d = target - edge;
                best = Vec2::select(d.abs().cmplt(best.abs()), d, best);
            }
        }
    };
    compare([Vec2::ZERO, canvas * 0.5, canvas]);
    for l in &doc.layers {
        if l.visible && Some(l.id) != doc.selected_layer_id {
            if let Some(s) = l.size() {
                compare(bounds(l.transform, s));
            }
        }
    }
    t.translation += Vec2::select(best.abs().cmplt(Vec2::splat(threshold)), best, Vec2::ZERO);
}

#[derive(Clone, Copy)]
enum Mode {
    Move,
    Rotate,
    Resize(usize),
}

pub(super) struct Gesture {
    before: Project,
    start: Vec2,
    mode: Mode,
}

impl Gesture {
    fn transform(&self, p: Vec2, snap_distance: Option<f32>) -> Transform2D {
        let doc = &self.before.document;
        let layer = doc.selected_layer().unwrap();
        let size = layer.size().unwrap();
        let mut t = layer.transform;
        let matrix = t.to_affine2(size.x, size.y);
        match self.mode {
            Mode::Move => {
                t.translation += p - self.start;
                if let Some(threshold) = snap_distance {
                    snap(doc, &mut t, size, threshold);
                }
            }
            Mode::Rotate => {
                let pivot = matrix.transform_point2(size * t.pivot);
                t.rotation += (self.start - pivot).angle_to(p - pivot);
            }
            Mode::Resize(index) => {
                let handle = HANDLES[index] * size;
                let anchor = size - handle;
                let fixed = matrix.transform_point2(anchor);
                let axis = matrix.transform_point2(handle) - fixed;
                let ratio = 1. + (p - self.start).dot(axis) / axis.length_squared().max(1e-8);
                let min_ratio = 1.0 / (size * t.scale.abs()).min_element().max(1.);
                t.scale *= ratio.max(min_ratio);
                t.translation += fixed - t.to_affine2(size.x, size.y).transform_point2(anchor);
            }
        }
        t
    }
}

impl OxyLayerApp {
    pub(super) fn arrange_canvas(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
    ) {
        if self.active_tool != ActiveTool::Arrange {
            return;
        }
        let ctx = &response.ctx;
        let zoom = self.zoom;
        let screen = |v: Vec2| canvas.min + egui::vec2(v.x, v.y) * zoom;
        let world = |p: Pos2| Vec2::new(p.x - canvas.min.x, p.y - canvas.min.y) / zoom;
        let (origin, pos, space, escape, alt, down) = ctx.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.key_down(egui::Key::Space),
                i.key_pressed(egui::Key::Escape),
                i.modifiers.alt,
                i.pointer.primary_down(),
            )
        });
        if !space && response.double_clicked() {
            if let Some(id) = pos
                .filter(|p| canvas.contains(*p))
                .and_then(|p| hit(&self.document, world(p)))
            {
                if self
                    .document
                    .find_layer(id)
                    .and_then(crate::design::editor)
                    .is_some()
                {
                    self.edit_design(id);
                    return;
                }
            }
        }
        let mut mode = None;
        if let Some(l) = self
            .document
            .selected_layer()
            .filter(|l| l.visible && !l.locked)
        {
            if let Some(size) = l.size() {
                let matrix = l.transform.to_affine2(size.x, size.y);
                let pts = HANDLES.map(|v| screen(matrix.transform_point2(size * v)));
                let stroke = Stroke::new(1.5, Color32::from_rgb(99, 185, 255));
                let rotate = pts[1] + (pts[1] - pts[5]).normalized() * 24.;
                painter.line_segment([pts[1], rotate], stroke);
                painter.circle(rotate, 5., Color32::WHITE, stroke);
                for i in 0..8 {
                    painter.line_segment([pts[i], pts[(i + 1) % 8]], stroke);
                    painter.rect_filled(
                        Rect::from_center_size(pts[i], egui::Vec2::splat(8.)),
                        2.,
                        Color32::WHITE,
                    );
                }
                let handle = |p: Pos2| {
                    if p.distance(rotate) < 10. {
                        Some(Mode::Rotate)
                    } else {
                        pts.iter()
                            .position(|h| h.distance(p) < 9.)
                            .map(Mode::Resize)
                    }
                };
                mode = origin.and_then(handle);
                if response.hover_pos().and_then(handle).is_some() {
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
        }
        if !space && self.gesture.is_none() {
            let drag = response.drag_started_by(PointerButton::Primary);
            if drag || response.clicked_by(PointerButton::Primary) {
                if let Some(start) = origin.or(pos) {
                    if mode.is_none() && canvas.contains(start) {
                        self.document.selected_layer_id = hit(&self.document, world(start));
                        if self.document.selected_layer_id.is_some() {
                            mode = Some(Mode::Move);
                        }
                        ctx.request_repaint();
                    }
                    if let (true, Some(mode)) = (drag, mode) {
                        self.gesture = Some(Gesture {
                            before: self.snapshot(),
                            start: world(start),
                            mode,
                        });
                    }
                }
            }
        }
        if let Some(g) = self.gesture.take() {
            if escape {
                self.document = g.before.document;
                self.thumbnails.clear();
                self.history_changed();
                return;
            }
            if let Some(p) = pos {
                let t = g.transform(world(p), (self.snapping && !alt).then_some(5. / zoom));
                if let Some(l) = self.document.selected_layer_mut() {
                    if l.transform != t {
                        l.transform = t;
                        self.document_changed();
                    }
                }
            }
            if down {
                self.gesture = Some(g);
            } else if self.document.selected_layer() != g.before.document.selected_layer() {
                self.history.push_named(&g.before, "Transform");
            } else {
                self.history_changed();
            }
        }
    }

    pub(super) fn nudge(&mut self, delta: Vec2) {
        if self
            .document
            .selected_layer()
            .is_some_and(|l| !l.locked && l.visible && l.size().is_some())
        {
            self.checkpoint("Nudge");
            self.document
                .selected_layer_mut()
                .unwrap()
                .transform
                .translation += delta;
            self.document_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxylayer_core::{Layer, PixelBuffer, Rgba8};

    #[test]
    fn select_through_transparent_locked_and_hidden_layers() {
        let mut doc = Document::new("Test", 20, 20);
        let bottom = doc.selected_layer_id;
        let mut overlay = Layer::new_raster("Top", PixelBuffer::new(4, 4));
        overlay.as_raster_mut().unwrap().set_pixel(1, 1, Rgba8::RED);
        overlay.transform.translation = Vec2::splat(2.);
        let id = doc.add_layer(overlay);
        let point = Vec2::splat(3.5);
        assert_eq!(hit(&doc, point), Some(id));
        assert_eq!(hit(&doc, point + Vec2::X), bottom);
        doc.layers[1].locked = true;
        assert_eq!(hit(&doc, point), bottom);
        doc.layers[1].locked = false;
        doc.layers[1].visible = false;
        assert_eq!(hit(&doc, point), bottom);
    }

    #[test]
    fn all_handles_hold_opposite_anchor_on_rotated_layer() {
        let mut before = Project::from_image("Rotate", PixelBuffer::new(200, 100));
        let size = Vec2::new(200., 100.);
        let t = &mut before.document.layers[0].transform;
        t.rotation = 0.45;
        t.scale = Vec2::new(-0.5, 0.5);
        let matrix = t.to_affine2(size.x, size.y);
        for (index, h) in HANDLES.into_iter().enumerate() {
            let start = matrix.transform_point2(h * size);
            let anchor = (1. - h) * size;
            let fixed = matrix.transform_point2(anchor);
            let gesture = Gesture {
                before: before.clone(),
                start,
                mode: Mode::Resize(index),
            };
            let changed = gesture.transform(start + (start - fixed), None);
            assert!(changed.scale.abs_diff_eq(Vec2::new(-1., 1.), 1e-5));
            assert!(changed
                .to_affine2(size.x, size.y)
                .transform_point2(anchor)
                .abs_diff_eq(fixed, 1e-4));
        }
    }

    #[test]
    fn rotation_and_snap_use_canvas_coordinates() {
        let before = Project::from_image("Rotate", PixelBuffer::new(100, 100));
        let mut gesture = Gesture {
            before,
            start: Vec2::new(50., 0.),
            mode: Mode::Rotate,
        };
        let rotated = gesture.transform(Vec2::new(100., 50.), None);
        assert!((rotated.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        gesture.mode = Mode::Move;
        let end = gesture.start + Vec2::new(4., 10.);
        assert_eq!(
            gesture.transform(end, Some(5.)).translation,
            Vec2::new(0., 10.)
        );
        assert_eq!(gesture.transform(end, None).translation, Vec2::new(4., 10.));
    }
}
