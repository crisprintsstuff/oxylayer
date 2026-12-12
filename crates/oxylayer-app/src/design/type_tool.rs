//! Share selection and keyboard/clipboard handling with the inspector. The canvas
//! uses document glyph metrics even when the inspector wraps at a different width.
use super::*;
use egui::text::{CCursor, CCursorRange};
use oxylayer_vector::{Caret, TextLayout};

#[derive(Default)]
pub(super) struct TypeTool {
    pub browser: fonts::Browser,
    pub edit_curve: bool,
    pub canvas_focus: bool,
    pub range: Option<CCursorRange>,
    pub pending: Option<CCursorRange>,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
enum Drag {
    Width,
    Selection(usize),
}

impl TypeTool {
    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }
    pub fn reset(&mut self) {
        self.canvas_focus = false;
        self.drag = None;
        self.edit_curve = false;
        self.range = None;
        self.pending = None;
    }
}

fn cursor_for(layout: &TextLayout, index: CCursor) -> Option<&Caret> {
    let mut positions = layout.carets.iter().filter(|c| c.index == index.index.0);
    if index.prefer_next_row {
        positions.next_back()
    } else {
        positions.next()
    }
}

fn cursor_at(layout: &TextLayout, target: &Caret) -> CCursor {
    let mut cursor = CCursor::new(target.index);
    cursor.prefer_next_row = cursor_for(layout, cursor).is_some_and(|c| c.line != target.line);
    cursor
}

// Up/down and line ends follow the document's soft wraps, not the inspector width.
fn navigate(ctx: &egui::Context, layout: &TextLayout, range: CCursorRange) -> Option<CCursorRange> {
    use egui::Key::{ArrowDown, ArrowUp, End, Home};
    let current = cursor_for(layout, range.primary)?;
    let (key, shift) = ctx.input_mut(|i| {
        let mods = i.modifiers;
        if mods.command || mods.alt || mods.ctrl {
            return None;
        }
        [Home, End, ArrowUp, ArrowDown]
            .into_iter()
            .find(|k| i.consume_key(mods, *k))
            .map(|k| (k, mods.shift))
    })?;
    let line = match key {
        ArrowUp => current.line.saturating_sub(1),
        ArrowDown => (current.line + 1).min(layout.carets.last()?.line),
        _ => current.line,
    };
    let mut positions = layout.carets.iter().filter(|c| c.line == line);
    let target = match key {
        Home => positions.next(),
        End => positions.next_back(),
        _ => positions.min_by(|a, b| {
            (a.top.x - current.top.x)
                .abs()
                .total_cmp(&(b.top.x - current.top.x).abs())
        }),
    }?;
    let cursor = cursor_at(layout, target);
    Some(CCursorRange::two(
        if shift { range.secondary } else { cursor },
        cursor,
    ))
}

fn local_origin(layer: &Layer) -> Vec2 {
    let d = layer.drawing().unwrap();
    layer
        .transform
        .to_affine2(d.size.x, d.size.y)
        .transform_point2(d.offset)
}

pub(super) fn anchor_frame(before: &Layer, edited: &mut Layer) {
    edited.transform.translation += local_origin(before) - local_origin(edited);
}

impl OxyLayerApp {
    pub(super) fn attach_text(&mut self, source: LayerId) {
        let Some(shape) = self.document.find_layer(source) else {
            return;
        };
        let Some(path) = shape.drawing().and_then(|d| d.editable_path()) else {
            self.status_message = "Cannot use this path as a text baseline".into();
            return;
        };
        let Some(current) = self
            .document
            .selected_layer()
            .filter(|l| self.document.unlocked(l.id))
        else {
            return;
        };
        let new = current.id == source;
        let mut layer = if new {
            let size = (self.document.width.min(self.document.height) as f32 * 0.07)
                .clamp(8., 200.)
                .round();
            Layer::new_text("Text", "Text", size)
        } else {
            current.clone()
        };
        let LayerKind::Text(t) = &mut layer.kind else {
            return;
        };
        if new {
            t.alignment = Alignment::Center;
        }
        t.baseline = Some(path);
        t.reverse_path = false;
        t.path_offset = 0.;
        layer.transform = shape.transform;
        anchor_frame(shape, &mut layer);
        let id = layer.id;
        self.checkpoint("Type on path");
        if new {
            self.document.insert_above_selection(layer);
        } else {
            *self.document.selected_layer_mut().unwrap() = layer;
        }
        self.thumbnails.remove(&id);
        self.edit_design(id);
        self.document_changed();
    }

    pub(super) fn type_actions(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self
            .document
            .selected_layer()
            .filter(|l| self.document.unlocked(l.id))
        else {
            return;
        };
        let LayerKind::Text(t) = &layer.kind else {
            return;
        };
        let on_path = t.baseline.is_some();
        let mut source = None;
        let mut convert = false;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("baseline")
                .selected_text(if on_path {
                    "Change path"
                } else {
                    "Type on path"
                })
                .show_ui(ui, |ui| {
                    ui.weak("Copy a shape’s first contour");
                    for shape in self
                        .document
                        .layers
                        .iter()
                        .filter(|l| matches!(l.kind, LayerKind::Shape(_)))
                    {
                        if ui.button(&shape.name).clicked() {
                            source = Some(shape.id);
                        }
                    }
                });
            convert = ui.button("Convert to outlines").clicked();
        });
        if let Some(id) = source {
            self.attach_text(id);
        } else if convert {
            self.convert_path();
        } else if on_path {
            ui.checkbox(&mut self.design.type_tool.edit_curve, "Edit baseline nodes");
            if self.design.type_tool.edit_curve {
                self.node_controls(ui);
            }
        }
    }

    pub(super) fn text_overlay(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
    ) -> bool {
        let Some(layer) = self.document.selected_layer().filter(|l| {
            self.document
                .state(l.id)
                .is_some_and(|s| s.visible && !s.locked)
        }) else {
            return false;
        };
        let LayerKind::Text(t) = &layer.kind else {
            return false;
        };
        if self.design.type_tool.edit_curve && t.baseline.is_some() {
            return self.path_handles(response, painter, canvas);
        }
        let layout = t.layout();
        let d = &layout.drawing;
        let size = d.size;
        let frame = size - 2. * d.offset;
        let matrix = layer.transform.to_affine2(size.x, size.y);
        let Some(inv) = layer.transform.to_inverse_affine2(size.x, size.y) else {
            return false;
        };
        let zoom = self.zoom;
        let screen = |p: Vec2| {
            let v = matrix.transform_point2(p + d.offset) * zoom;
            canvas.min + egui::vec2(v.x, v.y)
        };
        let local = |p: Pos2| {
            let v = (p - canvas.min) / zoom;
            inv.transform_point2(Vec2::new(v.x, v.y)) - d.offset
        };
        let tool = &mut self.design.type_tool;
        let blue = Color32::from_rgb(65, 176, 255);
        let handle = screen(Vec2::new(frame.x, frame.y * 0.5));
        let straight = t.baseline.is_none();
        if straight {
            let corners = [Vec2::ZERO, Vec2::X * frame.x, frame, Vec2::Y * frame.y].map(screen);
            painter.add(egui::Shape::closed_line(
                corners.to_vec(),
                Stroke::new(1., blue),
            ));
            painter.rect_filled(
                Rect::from_center_size(handle, egui::vec2(9., 13.)),
                2.,
                blue,
            );
        }
        if let Some(range) = tool.range.filter(|_| self.show_inspector) {
            if tool.canvas_focus && straight && response.ctx.egui_wants_keyboard_input() {
                tool.pending = navigate(&response.ctx, &layout, range);
            }
            let selected = range.as_sorted_char_range();
            for pair in layout.carets.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if a.line == b.line && selected.contains(&a.index.min(b.index).into()) {
                    let quad = [a.top, b.top, b.bottom, a.bottom].map(screen);
                    painter.add(egui::Shape::convex_polygon(
                        quad.to_vec(),
                        Color32::from_rgba_unmultiplied(41, 145, 255, 100),
                        Stroke::NONE,
                    ));
                }
            }
            if let Some(c) = cursor_for(&layout, range.primary) {
                let line = [screen(c.top), screen(c.bottom)];
                painter.line_segment(line, Stroke::new(3., Color32::BLACK));
                painter.line_segment(line, Stroke::new(1.5, Color32::WHITE));
            }
        }

        let (pointer, origin, down, shift) = response.ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.press_origin(),
                i.pointer.primary_down(),
                i.modifiers.shift,
            )
        });
        let Some(pos) = pointer else {
            tool.drag = None;
            return false;
        };
        let primary = egui::PointerButton::Primary;
        let start = response.drag_started_by(primary);
        let hit = if start { origin.unwrap_or(pos) } else { pos };
        let p = local(hit);
        let resize = straight && hit.distance(handle) <= 9.;
        let caret = layout.nearest(p);
        let inside = if straight {
            p.cmpge(Vec2::ZERO).all() && p.cmple(frame).all()
        } else {
            p.distance((caret.top + caret.bottom) * 0.5) <= t.font_size * 0.85
        };
        if response.hovered() && (resize || inside) {
            response.ctx.set_cursor_icon(if resize {
                egui::CursorIcon::ResizeHorizontal
            } else {
                egui::CursorIcon::Text
            });
        }
        if start && resize {
            tool.drag = Some(Drag::Width);
        } else if (response.clicked_by(primary) || start) && (inside || resize) {
            self.show_inspector = true;
            let anchor = if shift {
                tool.range.map_or(caret.index, |r| r.secondary.index.0)
            } else {
                caret.index
            };
            tool.drag = Some(Drag::Selection(anchor));
        }
        let Some(drag) = tool.drag.take() else {
            return false;
        };
        if down {
            tool.drag = Some(drag);
        }
        match drag {
            Drag::Selection(anchor) => {
                let cursor = cursor_at(&layout, layout.nearest(local(pos)));
                tool.canvas_focus = true;
                tool.pending = Some(CCursorRange::two(CCursor::new(anchor), cursor));
                response.ctx.request_repaint();
            }
            Drag::Width => {
                let mut edited = layer.clone();
                if let LayerKind::Text(text) = &mut edited.kind {
                    text.box_width = Some(local(pos).x.round().clamp(1., 16384.));
                }
                if &edited != layer {
                    anchor_frame(layer, &mut edited);
                    self.record_control(&self.snapshot(), &response.ctx);
                    self.thumbnails.remove(&edited.id);
                    *self.document.selected_layer_mut().unwrap() = edited;
                    self.document_changed();
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxylayer_core::Document;
    use oxylayer_vector::NodeEdit;

    #[test]
    fn path_text_keeps_the_source_and_outlines_undo_back_to_editable_type() {
        let mut app = OxyLayerApp::new(None);
        app.document = Document::empty("Type", 300, 300);
        let mut circle = Primitive::Ellipse.layer(Vec2::splat(160.));
        circle.transform.translation = Vec2::splat(70.);
        circle.transform.rotation = 0.4;
        let source = app.document.add_layer(circle.clone());
        app.attach_text(source);
        let layer = app.document.selected_layer().unwrap();
        let id = layer.id;
        assert_ne!(id, source);
        assert!(local_origin(&circle).distance(local_origin(layer)) < 0.001);
        assert_eq!(arrange::hit(&app.document, Vec2::splat(150.)), Some(source));
        app.design.anchor = Some((id, 0));
        assert!(app.edit_anchor(NodeEdit::Split));
        assert_eq!(app.document.find_layer(source), Some(&circle));
        let before = app.snapshot();
        let image = before.document.composite();
        app.convert_path();
        assert_eq!(app.active_tool, ActiveTool::Shape);
        assert!(matches!(
            app.document.selected_layer().unwrap().kind,
            LayerKind::Shape(ShapeData {
                shape: VectorShape::Path(_),
                ..
            })
        ));
        assert_eq!(image, app.document.composite());
        app.travel_history(false);
        assert_eq!(app.snapshot(), before);
    }

    #[test]
    fn wrapping_anchors_the_top_left_of_a_transformed_frame() {
        let mut a = Layer::new_text("Test", "A long label", 24.);
        a.transform.rotation = 0.7;
        a.transform.scale = Vec2::new(-1.5, 0.75);
        let mut b = a.clone();
        if let LayerKind::Text(t) = &mut b.kind {
            t.box_width = Some(48.);
        }
        anchor_frame(&a, &mut b);
        assert!(local_origin(&a).distance(local_origin(&b)) < 0.001);
    }

    #[test]
    fn soft_wrap_carets_remember_which_row_was_clicked() {
        let layout = TextData {
            text: "abcd".into(),
            font: Font::Hack,
            box_width: Some(30.),
            ..Default::default()
        }
        .layout();
        let end = cursor_at(&layout, &layout.carets[2]);
        let start = cursor_at(&layout, &layout.carets[3]);
        assert_eq!(end.index, start.index);
        assert_eq!(cursor_for(&layout, end).unwrap().line, 0);
        assert_eq!(cursor_for(&layout, start).unwrap().line, 1);
    }
}
