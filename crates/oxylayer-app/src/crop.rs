use crate::{ActiveTool, CanvasZoom, OxyLayerApp};
use eframe::egui::{self, Color32, Key, PointerButton, Pos2, Rect, Stroke, Vec2};

#[derive(Default)]
pub(super) struct CropState {
    area: Option<Rect>,
    ratio: Option<f32>,
    drag: Option<Drag>,
}

enum Drag {
    Corner(Pos2),
    Move { origin: Pos2, original: Rect },
}

fn corners(area: Rect) -> [Pos2; 4] {
    [
        area.left_top(),
        area.right_top(),
        area.right_bottom(),
        area.left_bottom(),
    ]
}

// Both coordinates are pixel edges. Limit the moving corner before rounding,
// keeping the opposite corner fixed even for a reverse drag.
fn constrained(anchor: Pos2, p: Pos2, size: Vec2, ratio: Option<f32>) -> Rect {
    let mut delta = p - anchor;
    if let Some(ratio) = ratio {
        let room = Vec2::new(
            if delta.x < 0. {
                anchor.x
            } else {
                size.x - anchor.x
            },
            if delta.y < 0. {
                anchor.y
            } else {
                size.y - anchor.y
            },
        );
        let w = delta
            .x
            .abs()
            .max(delta.y.abs() * ratio)
            .min(room.x)
            .min(room.y * ratio);
        delta = Vec2::new(w * delta.x.signum(), w / ratio * delta.y.signum());
    }
    let end = anchor + delta;
    Rect::from_two_pos(
        anchor,
        Pos2::new(
            end.x.round().clamp(0., size.x),
            end.y.round().clamp(0., size.y),
        ),
    )
}

impl OxyLayerApp {
    fn canvas_pixels(&self) -> Vec2 {
        Vec2::new(self.document.width as f32, self.document.height as f32)
    }

    pub(super) fn crop_to_selection(&mut self) {
        let Some(sel) = &self.select.pixels else {
            return;
        };
        if let Some([x, y, w, h]) = sel.bounds() {
            let bounds =
                Rect::from_min_size(Pos2::new(x as f32, y as f32), Vec2::new(w as f32, h as f32));
            self.choose_tool(ActiveTool::Crop);
            self.crop.area = Some(bounds);
        }
    }

    pub(super) fn apply_crop(&mut self) {
        let Some(area) = self.crop.area else { return };
        let before = self.snapshot();
        if self.document.crop(
            area.min.x as u32,
            area.min.y as u32,
            area.width() as u32,
            area.height() as u32,
        ) {
            self.history.push_named(&before, "Crop");
            self.select.deselect();
            self.canvas_zoom = CanvasZoom::Fit;
            self.document_changed();
            self.status_message = format!(
                "Cropped to {} × {} px",
                self.document.width, self.document.height
            );
            self.choose_tool(ActiveTool::Arrange);
        }
    }

    pub(super) fn crop_canvas(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
    ) {
        let ctx = &response.ctx;
        let size = self.canvas_pixels();
        let view = self.projection(canvas);
        let to_pixel = |p: Pos2| {
            let d = (p - canvas.min) / self.zoom;
            Pos2::new(d.x.round().clamp(0., size.x), d.y.round().clamp(0., size.y))
        };
        let screen = |area: Rect| {
            Rect::from_min_max(
                canvas.min + area.min.to_vec2() * self.zoom,
                canvas.min + area.max.to_vec2() * self.zoom,
            )
        };
        let crop = &mut self.crop;
        let (space, origin, pointer, down) = ctx.input(|i| {
            (
                i.key_down(Key::Space),
                i.pointer.press_origin().map(|p| view.flat(p)),
                i.pointer.interact_pos().map(|p| view.flat(p)),
                i.pointer.primary_down(),
            )
        });
        if !space {
            if let Some(p) = response
                .hover_pos()
                .map(|p| view.flat(p))
                .filter(|p| canvas.contains(*p))
            {
                ctx.set_cursor_icon(if crop.area.is_some_and(|a| screen(a).contains(p)) {
                    egui::CursorIcon::Move
                } else {
                    egui::CursorIcon::Crosshair
                });
            }
            if response.drag_started_by(PointerButton::Primary) {
                if let Some(p) = origin.filter(|p| canvas.expand(6.).contains(*p)) {
                    let start = to_pixel(p);
                    crop.drag = Some(if let Some(area) = crop.area {
                        if let Some(i) = corners(screen(area))
                            .iter()
                            .position(|corner| corner.distance(p) < 10.)
                        {
                            Drag::Corner(corners(area)[(i + 2) % 4])
                        } else if area.contains(start) {
                            Drag::Move {
                                origin: start,
                                original: area,
                            }
                        } else {
                            Drag::Corner(start)
                        }
                    } else {
                        Drag::Corner(start)
                    });
                }
            }
            if let (Some(drag), Some(p)) = (&crop.drag, pointer) {
                let end = to_pixel(p);
                let area = match drag {
                    Drag::Corner(anchor) => constrained(*anchor, end, size, crop.ratio),
                    Drag::Move { origin, original } => {
                        let delta = (end - *origin)
                            .clamp(-original.min.to_vec2(), size - original.max.to_vec2());
                        original.translate(delta)
                    }
                };
                if area.is_positive() {
                    crop.area = Some(area);
                }
            }
        }
        if !down {
            crop.drag = None;
        }
        let Some(area) = crop.area.map(screen) else {
            return;
        };
        for rect in [
            Rect::from_min_max(canvas.min, Pos2::new(canvas.right(), area.top())),
            Rect::from_min_max(Pos2::new(canvas.left(), area.bottom()), canvas.max),
            Rect::from_min_max(Pos2::new(canvas.left(), area.top()), area.left_bottom()),
            Rect::from_min_max(area.right_top(), Pos2::new(canvas.right(), area.bottom())),
        ] {
            if rect.is_positive() {
                painter.add(egui::Shape::convex_polygon(
                    view.corners(rect).to_vec(),
                    Color32::from_black_alpha(165),
                    Stroke::NONE,
                ));
            }
        }
        for i in [1., 2.] {
            let p = area.min + area.size() * (i / 3.);
            let stroke = Stroke::new(1., Color32::from_white_alpha(145));
            for line in [
                [Pos2::new(p.x, area.top()), Pos2::new(p.x, area.bottom())],
                [Pos2::new(area.left(), p.y), Pos2::new(area.right(), p.y)],
            ] {
                painter.line_segment(line.map(|pt| view.turn(pt)), stroke);
            }
        }
        painter.add(egui::Shape::closed_line(
            view.corners(area).to_vec(),
            Stroke::new(1.5, Color32::WHITE),
        ));
        for p in view.corners(area) {
            painter.rect_filled(
                Rect::from_center_size(p, Vec2::splat(9.)),
                2.,
                Color32::WHITE,
            );
        }
    }

    pub(super) fn crop_controls(&mut self, ui: &mut egui::Ui) {
        let size = self.canvas_pixels();
        ui.weak("Drag a crop area. Move it from inside or resize at the corners.");
        ui.horizontal(|ui| {
            for (label, ratio) in [
                ("Free", None),
                ("1:1", Some(1.)),
                ("4:3", Some(4. / 3.)),
                ("16:9", Some(16. / 9.)),
                ("3:4", Some(3. / 4.)),
            ] {
                if ui
                    .selectable_value(&mut self.crop.ratio, ratio, label)
                    .changed()
                {
                    if let Some(r) = ratio {
                        let a = self
                            .crop
                            .area
                            .unwrap_or(Rect::from_min_size(Pos2::ZERO, size));
                        let w = a.width().min(a.height() * r);
                        let dims = Vec2::new(w.round().max(1.), (w / r).round().max(1.));
                        let min = a.center() - dims * 0.5;
                        self.crop.area = Some(Rect::from_min_size(
                            Pos2::new(min.x.round(), min.y.round()),
                            dims,
                        ));
                    }
                }
            }
        });
        if let Some(area) = &mut self.crop.area {
            ui.horizontal(|ui| {
                ui.label(format!("{} × {} px", area.width(), area.height()));
                ui.weak(format!("X {}   Y {}", area.left(), area.top()));
            });
        }
        ui.horizontal(|ui| {
            let valid = self
                .crop
                .area
                .is_some_and(|a| a.is_positive() && a.size() != size);
            if ui
                .add_enabled(valid, egui::Button::new("Apply crop"))
                .clicked()
            {
                self.apply_crop();
            }
            if ui.button("Reset").clicked() {
                self.crop = CropState::default();
            }
            if ui.button("Cancel").clicked() {
                self.choose_tool(ActiveTool::Arrange);
            }
        });
        ui.weak(
            "Enter applies the crop. Esc cancels. Layer pixels outside the canvas are retained.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_ratio_drag_respects_canvas_and_anchor() {
        let anchor = Pos2::new(80., 70.);
        let rect = constrained(
            anchor,
            Pos2::new(30., 0.),
            Vec2::splat(100.),
            Some(16. / 9.),
        );
        assert_eq!(rect.max, anchor);
        assert_eq!(rect.min, Pos2::new(0., 25.));
    }

    #[test]
    fn origin_crop_marks_dirty_even_without_moving_layers() {
        let mut app = OxyLayerApp::new(None);
        app.crop.area = Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(200.)));
        app.apply_crop();
        app.travel_history(false);
        assert!(!app.has_unsaved_changes());
        app.travel_history(true);
        assert!(app.has_unsaved_changes());
    }
}
