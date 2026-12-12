//! A draft is transient until it becomes one undoable shape layer.
use super::*;
use oxylayer_vector::{Command, PathData};

#[derive(Clone, Copy)]
struct Anchor {
    point: Vec2,
    tangent: Vec2,
}

#[derive(Default)]
pub(crate) struct Pen {
    anchors: Vec<Anchor>,
    dragging: bool,
}

impl Pen {
    pub(crate) fn undo(&mut self) -> bool {
        self.dragging = false;
        self.anchors.pop().is_some()
    }

    fn path(&self, closed: bool) -> Option<(PathData, Vec2)> {
        let first = *self.anchors.first()?;
        if self.anchors.len() < if closed { 3 } else { 2 } {
            return None;
        }
        let mut commands = vec![Command::Move(first.point)];
        let mut prev = first;
        for &next in self.anchors.iter().skip(1).chain(closed.then_some(&first)) {
            if prev.tangent != Vec2::ZERO || next.tangent != Vec2::ZERO {
                commands.push(Command::Cubic(
                    prev.point + prev.tangent,
                    next.point - next.tangent,
                    next.point,
                ));
            } else if !closed || next.point != first.point {
                commands.push(Command::Line(next.point));
            }
            prev = next;
        }
        if closed {
            commands.push(Command::Close);
        }
        PathData::from_commands(commands)
    }
}

impl OxyLayerApp {
    pub(crate) fn finish_pen(&mut self, closed: bool) {
        let Some((data, origin)) = self.design.pen.path(closed) else {
            self.status_message = "Add more anchors or reduce the path size".into();
            return;
        };
        let ink = self.brush_settings.color;
        let style = Style {
            stroke: (!closed).then_some(Outline {
                color: ink,
                width: 3.,
            }),
            ..Default::default()
        };
        let mut layer = Layer::new_shape(
            "Pen path",
            ShapeData {
                shape: VectorShape::Path(data),
                color: if closed { ink } else { Rgba8::TRANSPARENT },
                style,
            },
        );
        layer.transform.translation = origin - layer.drawing().unwrap().offset;
        self.checkpoint("Draw path");
        let id = layer.id;
        self.document.insert_above_selection(layer);
        self.edit_design(id);
        self.document_changed();
    }

    pub(crate) fn pen_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Ink");
            swatch(ui, &mut self.brush_settings.color);
            ui.label(format!("{} anchors", self.design.pen.anchors.len()));
        });
        ui.label("Click for a corner. Drag for a curve. Click the first anchor to close and fill.");
        let n = self.design.pen.anchors.len();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(n >= 2, egui::Button::new("Finish open"))
                .clicked()
            {
                self.finish_pen(false);
            }
            if ui
                .add_enabled(n >= 3, egui::Button::new("Close path"))
                .clicked()
            {
                self.finish_pen(true);
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(n > 0, egui::Button::new("Remove last"))
                .clicked()
            {
                self.design.pen.undo();
            }
            if ui.button("Cancel").clicked() {
                self.choose_tool(ActiveTool::Arrange);
            }
        });
        ui.weak("Enter finishes a stroke. Backspace takes back one point. Esc cancels.");
    }

    pub(super) fn pen_canvas(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
    ) {
        let zoom = self.zoom;
        let screen = |p: Vec2| canvas.min + egui::vec2(p.x, p.y) * zoom;
        let world = |p: Pos2| Vec2::new(p.x - canvas.min.x, p.y - canvas.min.y) / zoom;
        let (origin, pos, pan, held) = response.ctx.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.key_down(egui::Key::Space),
                i.pointer.primary_down(),
            )
        });
        let pen = &mut self.design.pen;
        let primary = egui::PointerButton::Primary;
        if response.hovered() && !pan {
            response.ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let closes = |mouse: Pos2| {
            pen.anchors.len() >= 3 && mouse.distance(screen(pen.anchors[0].point)) < 9.
        };
        let click = response.clicked_by(primary);
        if !pan && (click || response.drag_started_by(primary)) {
            if let Some(mouse) = (if click { pos } else { origin }).filter(|p| canvas.contains(*p))
            {
                if closes(mouse) {
                    self.finish_pen(true);
                    return;
                }
                if pen.anchors.len() < 4096
                    && pen
                        .anchors
                        .last()
                        .is_none_or(|a| mouse.distance(screen(a.point)) > 1.)
                {
                    pen.anchors.push(Anchor {
                        point: world(mouse),
                        tangent: Vec2::ZERO,
                    });
                    pen.dragging = !click;
                }
            }
        }
        if pen.dragging {
            if let (Some(last), Some(mouse)) = (pen.anchors.last_mut(), pos) {
                last.tangent = world(mouse) - last.point;
            }
            pen.dragging = held && !pan;
        }
        let blue = Color32::from_rgb(47, 160, 255);
        let line = Stroke::new(1.5, blue);
        let mut prev: Option<Anchor> = None;
        let preview = pos
            .filter(|_| response.hovered() && !pen.dragging && !pan)
            .map(|p| {
                if pen.anchors.len() >= 3 && p.distance(screen(pen.anchors[0].point)) < 9. {
                    pen.anchors[0]
                } else {
                    Anchor {
                        point: world(p),
                        tangent: Vec2::ZERO,
                    }
                }
            });
        for (i, a) in pen.anchors.iter().copied().chain(preview).enumerate() {
            if let Some(b) = prev {
                let points =
                    [b.point, b.point + b.tangent, a.point - a.tangent, a.point].map(screen);
                painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    points,
                    false,
                    Color32::TRANSPARENT,
                    line,
                ));
            }
            if i == pen.anchors.len() {
                break;
            }
            if a.tangent != Vec2::ZERO {
                let ends = [screen(a.point - a.tangent), screen(a.point + a.tangent)];
                painter.line_segment(ends, Stroke::new(1., blue));
                for p in ends {
                    painter.circle(p, 3., blue, Stroke::new(1., Color32::WHITE));
                }
            }
            painter.rect(
                Rect::from_center_size(
                    screen(a.point),
                    egui::Vec2::splat(if i == 0 { 10. } else { 7. }),
                ),
                1.,
                Color32::WHITE,
                line,
                egui::StrokeKind::Middle,
            );
            prev = Some(a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    use oxylayer_core::Document;
    use oxylayer_vector::NodeEdit;

    fn anchor(x: f32, y: f32) -> Anchor {
        Anchor {
            point: vec2(x, y),
            tangent: Vec2::ZERO,
        }
    }

    #[test]
    fn draft_becomes_one_undoable_layer_and_can_be_edited() {
        let mut app = OxyLayerApp::new(None);
        app.document = Document::empty("pen", 32, 32);
        app.choose_tool(ActiveTool::Pen);
        app.design.pen.anchors = vec![anchor(4., 4.), anchor(28., 4.), anchor(15., 28.)];
        app.design.pen.anchors[1].tangent = vec2(3., 6.);
        app.finish_pen(true);
        assert_eq!(app.active_tool, ActiveTool::Shape);
        let layer = app.document.selected_layer().unwrap();
        let id = layer.id;
        assert_eq!(app.document.composite().get_pixel(14, 12).unwrap().a, 255);
        let shape = app.document.clone();
        app.design.anchor = Some((id, 0));
        assert!(app.edit_anchor(NodeEdit::Split));
        assert_ne!(app.document, shape);
        app.travel_history(false);
        assert_eq!(app.document, shape);
        app.travel_history(false);
        assert!(app.document.layers.is_empty());
        app.travel_history(true);
        assert_eq!(app.document, shape);
    }

    #[test]
    fn open_strokes_keep_world_placement_and_abandoned_drafts_do_not_modify_history() {
        let mut app = OxyLayerApp::new(None);
        app.document = Document::empty("stroke", 32, 32);
        app.choose_tool(ActiveTool::Pen);
        app.design.pen.anchors.push(anchor(3., 8.));
        app.finish_pen(false);
        assert!(!app.history.can_undo());
        app.design.pen.anchors.push(anchor(21., 8.));
        app.design.pen.anchors.push(anchor(9., 14.));
        assert!(app.design.pen.undo());
        app.finish_pen(false);
        let img = app.document.composite();
        assert_eq!(img.get_pixel(4, 8).unwrap().a, 255);
        assert_eq!(img.get_pixel(4, 12).unwrap().a, 0);
        assert_eq!(img.get_pixel(22, 8).unwrap().a, 0);
    }
}
