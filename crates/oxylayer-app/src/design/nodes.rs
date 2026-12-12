//! Edit imported contours in local coordinates, including rotated/flipped layers.
use super::*;
use oxylayer_vector::{Command, NodeEdit};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) struct Drag {
    layer: LayerId,
    command: usize,
    point: usize,
    start: Vec2,
}

fn set_point(command: &mut Command, point: usize, value: Vec2) {
    let target = match (command, point) {
        (
            Command::Move(p) | Command::Line(p) | Command::Quad(_, p) | Command::Cubic(_, _, p),
            0,
        ) => p,
        (Command::Quad(c, _) | Command::Cubic(c, _, _), 1) => c,
        (Command::Cubic(_, c, _), 2) => c,
        _ => return,
    };
    *target = value;
}

impl OxyLayerApp {
    pub(super) fn node_controls(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self
            .document
            .selected_layer()
            .filter(|l| self.document.unlocked(l.id))
        else {
            return;
        };
        if matches!(&layer.kind, LayerKind::Shape(s) if !matches!(s.shape, VectorShape::Path(_))) {
            if ui.button("Convert to path").clicked() {
                self.convert_path();
            }
            return;
        }
        let selected = self.design.anchor.filter(|(id, _)| *id == layer.id);
        if selected.is_none() {
            ui.weak("Select an anchor to edit the next segment.");
        }
        ui.add_enabled_ui(selected.is_some(), |ui| {
            ui.horizontal(|ui| {
                for (label, edit) in [
                    ("Split", NodeEdit::Split),
                    ("Line / Curve", NodeEdit::ToggleCurve),
                    ("Delete node", NodeEdit::Delete),
                ] {
                    if ui.button(label).clicked() {
                        self.edit_anchor(edit);
                    }
                }
            });
        });
    }

    pub(crate) fn edit_anchor(&mut self, edit: NodeEdit) -> bool {
        let Some((id, index)) = self
            .design
            .anchor
            .filter(|(id, _)| Some(*id) == self.document.selected_layer_id)
        else {
            return false;
        };
        if !self.document.unlocked(id) {
            return true;
        }
        let before = self.snapshot();
        let layer = self.document.selected_layer_mut().unwrap();
        let size = layer.size().unwrap();
        let (LayerKind::Shape(ShapeData {
            shape: VectorShape::Path(data),
            ..
        })
        | LayerKind::Text(TextData {
            baseline: Some(data),
            ..
        })) = &mut layer.kind
        else {
            return false;
        };
        if let Some(i) = data.edit_node(index, edit) {
            layer.transform.translation += (size - layer.size().unwrap()) * 0.5;
            self.design.anchor = Some((id, i));
            self.history.push_named(&before, "Edit path");
            self.thumbnails.remove(&id);
            self.document_changed();
        } else {
            self.status_message =
                "Choose another anchor or keep enough points for this contour".into();
        }
        true
    }

    pub(super) fn path_handles(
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
        let (LayerKind::Shape(ShapeData {
            shape: VectorShape::Path(data),
            ..
        })
        | LayerKind::Text(TextData {
            baseline: Some(data),
            ..
        })) = &layer.kind
        else {
            return false;
        };
        let drawing = layer.drawing().unwrap();
        let size = drawing.size;
        let transform = layer.transform.to_affine2(size.x, size.y);
        let Some(inv) = layer.transform.to_inverse_affine2(size.x, size.y) else {
            return false;
        };
        let screen = |p: Vec2| {
            let position = transform.transform_point2(p + drawing.offset) * self.zoom;
            canvas.min + egui::vec2(position.x, position.y)
        };
        let (pointer, origin, held) = response.ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.press_origin(),
                i.pointer.primary_down(),
            )
        });
        let hit = if response.drag_started_by(egui::PointerButton::Primary) {
            origin
        } else {
            pointer
        };
        let mut best = 7.;
        let mut nearest = None;
        let blue = Color32::from_rgb(60, 171, 255);
        let edge = Stroke::new(1.3, blue);
        let mut previous = Vec2::ZERO;
        let mut first = Vec2::ZERO;
        for (command, cmd) in data.commands.iter().enumerate() {
            let mut handle = |point: usize, p: Vec2| {
                let pos = screen(p);
                if !painter.clip_rect().expand(6.).contains(pos) {
                    return;
                }
                let distance = hit.map_or(f32::MAX, |mouse| mouse.distance(pos));
                if distance < best {
                    best = distance;
                    nearest = Some(Drag {
                        layer: layer.id,
                        command,
                        point,
                        start: p,
                    });
                }
                if point == 0 {
                    painter.rect(
                        Rect::from_center_size(pos, egui::Vec2::splat(7.)),
                        1.,
                        if self.design.anchor == Some((layer.id, command)) {
                            blue
                        } else {
                            Color32::WHITE
                        },
                        edge,
                        egui::StrokeKind::Middle,
                    );
                } else {
                    painter.circle(pos, 3.2, blue, Stroke::new(1., Color32::WHITE));
                }
            };
            let end = match *cmd {
                Command::Move(p) => {
                    first = p;
                    p
                }
                Command::Line(p) => p,
                Command::Quad(a, p) => {
                    painter.line_segment([screen(previous), screen(a)], edge);
                    painter.line_segment([screen(a), screen(p)], edge);
                    handle(1, a);
                    p
                }
                Command::Cubic(a, b, p) => {
                    painter.line_segment([screen(previous), screen(a)], edge);
                    painter.line_segment([screen(p), screen(b)], edge);
                    if a != previous {
                        handle(1, a);
                    }
                    if b != p {
                        handle(2, b);
                    }
                    p
                }
                Command::Close => {
                    previous = first;
                    continue;
                }
            };
            if matches!(cmd, Command::Move(_))
                || end != first
                || !matches!(data.commands.get(command + 1), Some(Command::Close))
            {
                handle(0, end);
            }
            previous = end;
        }
        if response.clicked_by(egui::PointerButton::Primary)
            || response.drag_started_by(egui::PointerButton::Primary)
        {
            self.design.anchor = nearest
                .filter(|d| d.point == 0)
                .map(|d| (d.layer, d.command));
        }
        if nearest.is_some() && response.hovered() {
            response.ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.design.node = nearest;
            if nearest.is_some() {
                self.checkpoint("Move path point");
            }
        }
        let Some(drag) = self.design.node else {
            return nearest.is_some() && response.clicked();
        };
        if !held {
            self.design.node = None;
        }
        let Some(layer) = self
            .document
            .selected_layer_mut()
            .filter(|l| l.id == drag.layer)
        else {
            return false;
        };
        if let (Some(pos), Some(start)) = (pointer, origin) {
            let delta = (pos - start) / self.zoom;
            let target = drag.start + inv.transform_vector2(Vec2::new(delta.x, delta.y));
            if target.is_finite() && target.abs().max_element() <= 16384. {
                let (LayerKind::Shape(ShapeData {
                    shape: VectorShape::Path(data),
                    ..
                })
                | LayerKind::Text(TextData {
                    baseline: Some(data),
                    ..
                })) = &mut layer.kind
                else {
                    return false;
                };
                let mut commands = data.commands.clone();
                let cmds = Arc::make_mut(&mut commands);
                let Some(command) = cmds.get_mut(drag.command) else {
                    return false;
                };
                let delta = target - command.end().unwrap();
                set_point(command, drag.point, target);
                if drag.point == 0 {
                    if let Command::Cubic(_, incoming, _) = command {
                        *incoming += delta;
                    }
                    if matches!(command, Command::Move(_)) {
                        // A curved closing segment repeats the start anchor.
                        let end = drag.command
                            + 1
                            + cmds[drag.command + 1..]
                                .iter()
                                .take_while(|c| !matches!(c, Command::Move(_) | Command::Close))
                                .count();
                        if matches!(cmds.get(end), Some(Command::Close))
                            && data.commands[end - 1].end() == data.commands[drag.command].end()
                        {
                            if let Command::Cubic(_, incoming, _) = &mut cmds[end - 1] {
                                *incoming += delta;
                            }
                            set_point(&mut cmds[end - 1], 0, target);
                        }
                    }
                    if let Some(Command::Cubic(outgoing, _, _)) = cmds.get_mut(drag.command + 1) {
                        *outgoing += delta;
                    }
                }
                let revised = oxylayer_vector::PathData {
                    commands,
                    ..data.clone()
                };
                if !revised.valid() {
                    return true;
                }
                *data = revised;
                // Drawing padding is symmetric. Compensate for any expansion.
                layer.transform.translation += (size - layer.size().unwrap()) * 0.5;
                self.thumbnails.remove(&drag.layer);
                self.editing_control = held;
                self.document_changed();
            }
        }
        true
    }
}
