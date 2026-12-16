mod controls;
mod smart;
pub(super) use controls::Transforms;

use crate::{ActiveTool, OxyLayerApp};
use eframe::egui::{self, Color32, PointerButton, Pos2, Rect, Stroke};
use glam::Vec2;
use oxylayer_core::{Document, LayerId, Transform2D};
use oxylayer_io::Project;

fn canvas_size(doc: &Document) -> Vec2 {
    Vec2::new(doc.width as f32, doc.height as f32)
}

pub(super) fn hit(doc: &Document, point: Vec2) -> Option<LayerId> {
    let tree = doc.layer_tree()?;
    let mut bases = std::collections::HashMap::new();
    (0..tree.len()).rev().find_map(|i| {
        let layer = &doc.layers[i];
        if tree[i].locked
            || !tree[i].visible
            || layer.is_group()
            || layer.opacity <= 0.
            || !covers(layer, point, true)
        {
            return None;
        }
        let mut current = Some(i);
        while let Some(j) = current {
            let ancestor = &doc.layers[j];
            if ancestor.opacity <= 0. || (ancestor.is_group() && !covers(ancestor, point, false)) {
                return None;
            }
            if ancestor.is_clipping_mask {
                let base = tree[j].clip_base?;
                if !*bases
                    .entry(base)
                    .or_insert_with(|| base_covers(doc, &tree, base, point))
                {
                    return None;
                }
            }
            current = tree[j].parent;
        }
        Some(layer.id)
    })
}

// Clipped siblings never add coverage to their base. A locked base still
// supplies coverage even though it cannot be selected directly.
fn base_covers(doc: &Document, tree: &[oxylayer_core::LayerInfo], i: usize, point: Vec2) -> bool {
    let layer = &doc.layers[i];
    if !tree[i].visible || layer.opacity <= 0. || !covers(layer, point, false) {
        return false;
    }
    !layer.is_group()
        || (tree[i].first..i).any(|j| {
            tree[j].parent == Some(i)
                && !doc.layers[j].is_clipping_mask
                && base_covers(doc, tree, j, point)
        })
}

fn covers(layer: &oxylayer_core::Layer, point: Vec2, select_text: bool) -> bool {
    if layer.is_group() {
        return layer.mask_covers(point);
    }
    let Some(size) = layer.transform_size() else {
        return false;
    };
    let Some(inverse) = layer.transform.to_inverse_affine2(size.x, size.y) else {
        return false;
    };
    let local = inverse.transform_point2(point);
    if local.min_element() < 0. || local.cmpge(size).any() {
        return false;
    }
    let opaque = |b: &oxylayer_core::PixelBuffer| {
        b.get_pixel(local.x as u32, local.y as u32)
            .is_some_and(|p| p.a > 0)
    };
    if !layer.mask_covers(point) {
        return false;
    }
    if let Some(buffer) = layer.as_raster() {
        return opaque(buffer);
    }
    // Text whitespace is selectable, but holes in a text clipping base
    // must not expose the overlay.
    if let oxylayer_core::LayerKind::Text(text) = &layer.kind {
        if select_text {
            if text.baseline.is_none() {
                return true;
            }
            // A curved title should not block picking through the middle of its guide.
            let layout = text.layout();
            let p = local - layout.drawing.offset;
            let nearest = layout.nearest(p);
            return p.distance((nearest.top + nearest.bottom) * 0.5) <= text.font_size * 0.85;
        }
    }
    layer.drawing().is_some_and(|drawing| {
        let preview = drawing.render((512. / size.max_element()).min(1.));
        let p = local / size * Vec2::new(preview.width() as f32, preview.height() as f32);
        preview
            .get_pixel(p.x as u32, p.y as u32)
            .is_some_and(|p| p.a > 0)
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

pub(super) fn bounds(t: Transform2D, size: Vec2) -> [Vec2; 3] {
    let matrix = t.to_affine2(size.x, size.y);
    let corners =
        [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE].map(|p| matrix.transform_point2(p * size));
    let min = corners.into_iter().reduce(Vec2::min).unwrap();
    let max = corners.into_iter().reduce(Vec2::max).unwrap();
    [min, (min + max) * 0.5, max]
}

pub(super) fn multiple(doc: &Document) -> bool {
    !doc.additional_layers.is_empty() || doc.selected_layer().is_some_and(|l| l.is_group())
}

/// Individual layers retain their oriented handles. A collection starts
/// each gesture with one canvas-aligned frame around all member corners.
pub(super) fn frame(doc: &Document) -> Option<(Transform2D, Vec2)> {
    let active = doc.selected_layer()?;
    if !multiple(doc) {
        let info = doc.state(active.id)?;
        if !info.visible || info.locked {
            return None;
        }
        return Some((active.transform, active.size()?));
    }
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    let mut visible = false;
    for (layer, state) in doc.layers.iter().zip(doc.layer_tree()?) {
        if !state.included {
            continue;
        }
        if state.locked {
            return None;
        }
        if let Some(size) = layer.size() {
            visible |= state.visible;
            let [lo, _, hi] = bounds(layer.transform, size);
            min = min.min(lo);
            max = max.max(hi);
        }
    }
    (visible && min.is_finite() && max.is_finite())
        .then_some((Transform2D::new(min.x, min.y), (max - min).max(Vec2::ONE)))
}

/// Place each member's pivot with the shared frame, then compose its
/// basis. Check all transforms before changing any member of the selection.
pub(super) fn apply_frame(
    doc: &mut Document,
    before: &Document,
    target: Transform2D,
    (initial, size): (Transform2D, Vec2),
) -> bool {
    let valid = |t: Transform2D, dims: Vec2| {
        t.to_inverse_affine2(dims.x, dims.y)
            .is_some_and(|m| m.is_finite())
    };
    if !valid(target, size) {
        return false;
    }
    if !multiple(before) {
        if let Some(layer) = doc.selected_layer_mut() {
            layer.transform = target;
            return true;
        }
        return false;
    }
    let Some(tree) = before.layer_tree() else {
        return false;
    };
    let matrix = target.to_affine2(size.x, size.y);
    let moving = target.scale == Vec2::ONE && target.rotation == 0. && target.shear == 0.;
    let mut changes = Vec::new();
    for (i, (old, state)) in before.layers.iter().zip(tree).enumerate() {
        if !state.included || (old.is_group() && old.mask.is_none()) {
            continue;
        }
        let mut t = old.transform;
        if moving {
            t.translation += target.translation - initial.translation;
        } else if let Some(dims) = old.transform_size() {
            let pivot = t.pivot * dims;
            t.translation =
                matrix.transform_point2(t.translation + pivot - initial.translation) - pivot;
            t.apply_basis(target);
            if !valid(t, dims) {
                return false;
            }
        }
        changes.push((i, t));
    }
    for (i, t) in changes {
        doc.layers[i].transform = t;
    }
    true
}

fn canvas_target(doc: &Document, hit: LayerId, drag: bool) -> Option<LayerId> {
    let tree = doc.layer_tree()?;
    let mut i = doc.layers.iter().position(|l| l.id == hit)?;
    // Dragging an explicitly selected child or collection keeps it intact.
    if drag && tree[i].included {
        return doc.selected_layer_id;
    }
    while let Some(parent) = tree[i].parent {
        i = parent;
    }
    Some(doc.layers[i].id)
}

#[derive(Clone, Copy)]
enum Mode {
    Move,
    Rotate,
    Pivot,
    Resize { index: usize, linked: bool },
}

pub(super) struct Gesture {
    before: Project,
    initial: (Transform2D, Vec2),
    start: Vec2,
    mode: Mode,
    references: smart::References,
}

impl Gesture {
    fn transform(
        &self,
        p: Vec2,
        snap_distance: Option<(f32, crate::layout::Targets)>,
    ) -> Transform2D {
        let doc = &self.before.document;
        let (mut t, size) = self.initial;
        let matrix = t.to_affine2(size.x, size.y);
        match self.mode {
            Mode::Move => {
                t.translation += p - self.start;
                if let Some((threshold, targets)) = snap_distance {
                    self.references.snap(doc, &mut t, size, threshold, targets);
                }
            }
            Mode::Rotate => {
                let pivot = matrix.transform_point2(size * t.pivot);
                t.rotation += (self.start - pivot).angle_to(p - pivot);
            }
            Mode::Pivot => {
                if let Some(inverse) = t.to_inverse_affine2(size.x, size.y) {
                    let delta = inverse.transform_vector2(p - self.start) / size;
                    t.set_pivot(size, (t.pivot + delta).clamp(Vec2::ZERO, Vec2::ONE));
                }
            }
            Mode::Resize { index, linked } => {
                let handle = HANDLES[index] * size;
                let anchor = size - handle;
                let fixed = matrix.transform_point2(anchor);
                let minimum = Vec2::ONE / (size * t.scale.abs()).max(Vec2::ONE);
                if linked {
                    let axis = matrix.transform_point2(handle) - fixed;
                    let ratio = 1. + (p - self.start).dot(axis) / axis.length_squared().max(1e-8);
                    t.scale *= ratio.max(minimum.max_element());
                } else if let Some(inverse) = t.to_inverse_affine2(size.x, size.y) {
                    // Work in the original, unskewed local frame. Midpoints
                    // affect only one dimension, corners can change both.
                    let delta = inverse.transform_vector2(p - self.start);
                    let ratio = Vec2::ONE + delta / size * (2. * HANDLES[index] - Vec2::ONE);
                    t.scale *= ratio.max(minimum);
                }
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
        let view = self.projection(canvas);
        if self.gesture.is_none() && self.show_inspector {
            self.browser
                .alignment
                .draw_key(&self.document, painter, view);
        }
        let screen = |v| view.screen(v);
        let world = |p| view.world(p);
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
        let extend = ctx.input(|i| i.modifiers.command || i.modifiers.shift);
        if !space && !extend && response.double_clicked() {
            if let Some(id) = pos
                .filter(|p| view.contains(*p))
                .and_then(|p| hit(&self.document, world(p)))
            {
                self.reveal_layer(id);
                if self
                    .document
                    .find_layer(id)
                    .and_then(crate::design::editor)
                    .is_some()
                {
                    self.edit_design(id);
                    return;
                }
                self.document.select_only(Some(id));
                return;
            }
        }
        let mut mode = None;
        let snap_distance =
            (self.snapping && !alt).then(|| (5. / zoom, self.layout.options.targets(zoom)));
        let mut motion = self
            .gesture
            .as_ref()
            .and_then(|g| pos.map(|p| g.transform(world(p), snap_distance)));
        let current = if let Some(g) = &self.gesture {
            Some((motion.unwrap_or(g.initial.0), g.initial.1))
        } else {
            self.transforms.frame(&self.document)
        };
        if let Some((t, size)) = current {
            let matrix = t.to_affine2(size.x, size.y);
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
            if down && !escape && self.layout.options.smart {
                if let Some(g) = self
                    .gesture
                    .as_ref()
                    .filter(|g| matches!(g.mode, Mode::Move))
                {
                    g.references.draw(
                        painter,
                        view,
                        bounds(t, size),
                        &self.document,
                        self.layout.options.targets(zoom),
                        pts.into_iter().chain([rotate]),
                    );
                }
            }
            let pivot = screen(t.translation + size * t.pivot);
            let editing_pivot = self.transforms.edit_pivot && !multiple(&self.document);
            if editing_pivot
                || t.pivot != Vec2::splat(0.5)
                || matches!(self.gesture.as_ref().map(|g| g.mode), Some(Mode::Rotate))
            {
                let color = Color32::from_rgb(255, 196, 79);
                painter.circle(
                    pivot,
                    5.,
                    Color32::from_black_alpha(175),
                    Stroke::new(1.5, color),
                );
                for axis in [egui::Vec2::X, egui::Vec2::Y] {
                    painter.line_segment(
                        [pivot - axis * 8., pivot + axis * 8.],
                        Stroke::new(1., color),
                    );
                }
            }
            let handle = |p: Pos2| {
                if editing_pivot && p.distance(pivot) < 10. {
                    Some(Mode::Pivot)
                } else if p.distance(rotate) < 10. {
                    Some(Mode::Rotate)
                } else {
                    pts.iter()
                        .position(|h| h.distance(p) < 9.)
                        .map(|index| Mode::Resize {
                            index,
                            linked: self.transforms.linked,
                        })
                }
            };
            mode = origin.and_then(handle);
            if response.hover_pos().and_then(handle).is_some() {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
        }
        if !space && self.gesture.is_none() {
            let drag = response.drag_started_by(PointerButton::Primary);
            if drag || response.clicked_by(PointerButton::Primary) {
                if let Some(start) = origin.or(pos) {
                    if (mode.is_none() || extend) && view.contains(start) {
                        let target = hit(&self.document, world(start))
                            .and_then(|id| canvas_target(&self.document, id, drag && !extend));
                        if extend {
                            if let Some(id) = target {
                                self.toggle_selection(id);
                            }
                        } else if !drag || target != self.document.selected_layer_id {
                            self.document.select_only(target);
                        }
                        mode = Some(Mode::Move);
                        ctx.request_repaint();
                    }
                    if let (true, Some(mode)) = (drag, mode) {
                        if let Some(initial) = self.transforms.frame(&self.document) {
                            let g = Gesture {
                                references: if matches!(mode, Mode::Move) {
                                    smart::References::new(&self.document)
                                } else {
                                    smart::References::default()
                                },
                                before: self.snapshot(),
                                initial,
                                start: world(start),
                                mode,
                            };
                            motion = pos.map(|p| g.transform(world(p), snap_distance));
                            self.gesture = Some(g);
                        }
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
            if let Some(t) = motion {
                if apply_frame(&mut self.document, &g.before.document, t, g.initial) {
                    self.document_changed();
                } else {
                    self.status_message = "Transform would make a layer too small".into();
                }
            }
            if down {
                self.gesture = Some(g);
            } else if self.document.layers != g.before.document.layers {
                let label = if matches!(g.mode, Mode::Pivot) {
                    "Move pivot"
                } else {
                    "Transform"
                };
                self.history.push_named(&g.before, label);
            } else {
                self.history_changed();
            }
        }
    }

    pub(super) fn nudge(&mut self, delta: Vec2) {
        if let Some((mut t, size)) = frame(&self.document) {
            let before = self.snapshot();
            self.history.push_named(&before, "Nudge");
            let initial = (t, size);
            t.translation += delta;
            apply_frame(&mut self.document, &before.document, t, initial);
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
                initial: frame(&before.document).unwrap(),
                before: before.clone(),
                start,
                mode: Mode::Resize {
                    index,
                    linked: true,
                },
                references: Default::default(),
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
            initial: frame(&before.document).unwrap(),
            before,
            start: Vec2::new(50., 0.),
            mode: Mode::Rotate,
            references: Default::default(),
        };
        let rotated = gesture.transform(Vec2::new(100., 50.), None);
        assert!((rotated.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        gesture.mode = Mode::Move;
        let end = gesture.start + Vec2::new(4., 10.);
        assert_eq!(
            gesture
                .transform(end, Some((5., Default::default())))
                .translation,
            Vec2::new(0., 10.)
        );
        assert_eq!(gesture.transform(end, None).translation, Vec2::new(4., 10.));
    }

    #[test]
    fn visible_layout_lines_compete_per_axis_with_canvas_snapping() {
        use crate::layout::Options;
        let mut doc = Document::empty("Layout", 400, 300);
        doc.guides = vec![
            oxylayer_core::Guide {
                vertical: true,
                position: 41.,
            },
            oxylayer_core::Guide {
                vertical: false,
                position: 99.,
            },
        ];
        let mut options = Options::default();
        let snapped = |options: Options| {
            let mut t = Transform2D::new(40., 102.);
            smart::References::new(&doc).snap(
                &doc,
                &mut t,
                Vec2::splat(8.),
                5.,
                options.targets(1.),
            );
            t.translation
        };
        assert_eq!(snapped(options), Vec2::new(41., 99.));
        options.locked = true;
        assert_eq!(snapped(options), Vec2::new(41., 99.));
        options.grid = true;
        assert_eq!(snapped(options), Vec2::new(41., 100.));
        options.guides = false;
        assert_eq!(snapped(options), Vec2::new(42., 100.));
        options.grid = false;
        assert_eq!(snapped(options), Vec2::new(40., 102.));
    }
}
