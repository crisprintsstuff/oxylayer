//! An isolated selection editor. Paint into a temporary alpha plane, never
//! the selected layer or its mask. A session belongs to the current tab.
use super::*;
use oxylayer_core::HistoryManager;

pub(super) struct Brush {
    size: f32,
    hardness: u8,
    subtract: bool,
    opacity: u8,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            size: 48.,
            hardness: 80,
            subtract: false,
            opacity: 55,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    Red,
    Dark,
    Matte,
}

struct StrokeState {
    before: Selection,
    last: Option<Vec2>,
    subtract: bool,
    changed: bool,
}

pub(super) struct Session {
    previous: ActiveTool,
    coverage: Selection,
    history: HistoryManager<Selection>,
    stroke: Option<StrokeState>,
    view: View,
    texture: Option<egui::TextureHandle>,
    dirty: Option<[usize; 4]>,
}

impl Session {
    fn cancel_stroke(&mut self) -> bool {
        let Some(stroke) = self.stroke.take() else {
            return false;
        };
        self.coverage = stroke.before;
        self.texture = None;
        true
    }

    fn finish_stroke(&mut self) {
        if let Some(stroke) = self.stroke.take().filter(|s| s.changed) {
            self.history.push_named(
                &stroke.before,
                if stroke.subtract { "Subtract" } else { "Add" },
            );
        }
    }

    fn point(&mut self, pos: Vec2, brush: &Brush) {
        let Some(stroke) = &mut self.stroke else {
            return;
        };
        let start = stroke.last.replace(pos).unwrap_or(pos);
        if let Some([x, y, w, h]) = self.coverage.paint_segment(
            start,
            pos,
            brush.size,
            brush.hardness as f32 / 100.,
            stroke.subtract,
        ) {
            stroke.changed = true;
            let [l, t, r, b] = self.dirty.unwrap_or([x, y, x + w, y + h]);
            self.dirty = Some([l.min(x), t.min(y), r.max(x + w), b.max(y + h)]);
        }
    }

    fn change(&mut self, name: &'static str, edit: impl FnOnce(&mut Selection)) {
        self.cancel_stroke();
        let before = self.coverage.clone();
        edit(&mut self.coverage);
        if before.alpha() != self.coverage.alpha() {
            self.history.push_named(&before, name);
            self.texture = None;
        }
    }

    fn undo(&mut self, redo: bool) {
        if self.cancel_stroke() {
            return;
        }
        if redo {
            self.history.redo(&mut self.coverage);
        } else {
            self.history.undo(&mut self.coverage);
        }
        self.texture = None;
    }

    fn draw(&mut self, p: &egui::Painter, canvas: Rect, width: usize, opacity: u8) {
        // Refresh only the touched rectangle while dragging. The matte is
        // rendered directly from coverage, even over transparent artwork.
        let dirty = self.dirty.take();
        let image = |[x, y, right, bottom]: [usize; 4]| {
            let mut image = egui::ColorImage::filled([right - x, bottom - y], Color32::TRANSPARENT);
            for (i, row) in image.pixels.chunks_mut(right - x).enumerate() {
                let start = (y + i) * width + x;
                for (pixel, &a) in row.iter_mut().zip(&self.coverage.alpha()[start..]) {
                    let alpha = ((255 - a) as u16 * opacity as u16 / 100) as u8;
                    *pixel = match self.view {
                        View::Red => Color32::from_rgba_unmultiplied(245, 20, 55, alpha),
                        View::Dark => Color32::from_black_alpha(alpha),
                        View::Matte => Color32::from_gray(a),
                    };
                }
            }
            image
        };
        let options = egui::TextureOptions::LINEAR;
        let texture = if let Some(texture) = &mut self.texture {
            if let Some(rect) = dirty {
                texture.set_partial([rect[0], rect[1]], image(rect), options);
            }
            texture
        } else {
            let full = image([0, 0, width, self.coverage.alpha().len() / width]);
            self.texture
                .insert(p.ctx().load_texture("Quick Mask", full, options))
        };
        p.image(
            texture.id(),
            canvas,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
    }
}

impl OxyLayerApp {
    pub(crate) fn start_quick(&mut self, red: bool) {
        if self.select.painting_selection() {
            return;
        }
        self.cancel_mask_drag();
        if self.select.mask_view.take().is_some() {
            self.needs_recomposite = true;
        }
        self.cancel_gradient();
        self.cancel_move();
        self.select.cancel_drag();
        let (w, h) = (self.document.width, self.document.height);
        let coverage = self
            .select
            .pixels
            .clone()
            .unwrap_or_else(|| Selection::empty(w, h));
        // Limit saved planes on large canvases. A snapshot shares the plane
        // until the first pixel of a stroke changes.
        let depth = ((64 * 1024 * 1024) / coverage.alpha().len().max(1)).clamp(1, 32);
        self.select.quick = Some(Session {
            previous: self.active_tool,
            coverage,
            history: HistoryManager::new(depth),
            stroke: None,
            view: if red { View::Red } else { View::Dark },
            texture: None,
            dirty: None,
        });
        self.active_tool = ActiveTool::Select;
        self.show_inspector = true;
        self.status_message = "Paint the selection • Enter to apply • Esc to cancel".into();
    }

    pub(crate) fn finish_quick(&mut self, apply: bool) {
        let Some(session) = self.select.quick.take() else {
            return;
        };
        self.active_tool = session.previous;
        self.brush_settings.is_eraser = self.active_tool == ActiveTool::Eraser;
        // The oldest undo entry can be newer than the original selection
        // when a long session exhausts the history budget.
        let changed = || match &self.select.pixels {
            Some(original) => original.alpha() != session.coverage.alpha(),
            None => session.coverage.alpha().iter().any(|&a| a != 0),
        };
        if apply && changed() {
            self.select.deselect();
            self.select.reset_edges();
            if session.coverage.alpha().iter().any(|&a| a != 0) {
                self.select
                    .apply_selection(session.coverage, Combine::Replace);
            }
        }
        self.status_message = if apply {
            "Selection ready"
        } else {
            "Selection restored"
        }
        .into();
    }

    pub(crate) fn quick_history(&self) -> Option<(bool, bool)> {
        self.select
            .quick
            .as_ref()
            .map(|s| (s.history.can_undo(), s.history.can_redo()))
    }

    pub(crate) fn quick_undo(&mut self, redo: bool) {
        if let Some(s) = &mut self.select.quick {
            s.undo(redo);
        }
    }

    pub(crate) fn quick_key(&mut self, key: Key, mods: egui::Modifiers) {
        let Some(s) = &mut self.select.quick else {
            return;
        };
        if mods.command {
            match key {
                Key::Z => s.undo(mods.shift),
                Key::Y => s.undo(true),
                Key::I if mods.shift => s.change("Invert", Selection::invert),
                Key::D => s.change("Clear", |v| {
                    *v = Selection::empty(self.document.width, self.document.height)
                }),
                Key::A => s.change("Select all", |v| {
                    *v = Selection::all(self.document.width, self.document.height)
                }),
                _ => {}
            }
            return;
        }
        let brush = &mut self.select.brush;
        match key {
            Key::Escape => {
                if !s.cancel_stroke() {
                    self.finish_quick(false);
                }
            }
            Key::Q | Key::Enter => self.finish_quick(true),
            Key::B => brush.subtract = false,
            Key::E => brush.subtract = true,
            Key::X => brush.subtract = !brush.subtract,
            Key::OpenBracket => brush.size = (brush.size - 4.).max(1.),
            Key::CloseBracket => brush.size = (brush.size + 4.).min(512.),
            _ => {}
        }
    }

    pub(super) fn quick_controls(&mut self, ui: &mut egui::Ui) {
        let s = self.select.quick.as_mut().unwrap();
        let brush = &mut self.select.brush;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut brush.subtract, false, "Add  ·  B");
            ui.selectable_value(&mut brush.subtract, true, "Subtract  ·  E");
        });
        ui.add(
            egui::Slider::new(&mut brush.size, 1.0..=512.)
                .integer()
                .suffix(" px")
                .text("Size"),
        );
        ui.add(
            egui::Slider::new(&mut brush.hardness, 0..=100)
                .suffix("%")
                .text("Hardness"),
        );
        ui.weak("Hold Alt/Option to switch for one stroke.");
        ui.separator();
        ui.strong("Preview");
        ui.horizontal(|ui| {
            for (view, label) in [
                (View::Red, "Red overlay"),
                (View::Dark, "Darken"),
                (View::Matte, "Black & white"),
            ] {
                if ui.selectable_value(&mut s.view, view, label).changed() {
                    s.texture = None;
                }
            }
        });
        if s.view != View::Matte {
            if ui
                .add(
                    egui::Slider::new(&mut brush.opacity, 10..=90)
                        .suffix("%")
                        .text("Overlay"),
                )
                .changed()
            {
                s.texture = None;
            }
            ui.weak("The overlay marks protected pixels.");
        } else {
            ui.weak("White is selected. Gray is partially selected.");
        }
        ui.horizontal(|ui| {
            if ui.button("Invert").clicked() {
                s.change("Invert", Selection::invert);
            }
            if ui.button("Select all").clicked() {
                s.change("Select all", |v| {
                    *v = Selection::all(self.document.width, self.document.height)
                });
            }
            if ui.button("Clear").clicked() {
                s.change("Clear", |v| {
                    *v = Selection::empty(self.document.width, self.document.height)
                });
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Apply selection").clicked() {
                self.finish_quick(true);
            }
            if ui.button("Cancel").clicked() {
                self.finish_quick(false);
            }
        });
        ui.weak("Q or Enter applies. Esc cancels.");
    }

    pub(super) fn quick_canvas(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
    ) {
        let Some(session) = self.select.quick.as_mut() else {
            return;
        };
        let brush = &self.select.brush;
        let ctx = &response.ctx;
        let area = canvas.intersect(response.rect);
        let allowed = |p| area.contains(p) && !self.paint_exclusions.iter().any(|r| r.contains(p));
        let world = |p: Pos2| Vec2::new(p.x - canvas.left(), p.y - canvas.top()) / self.zoom;
        let blocked = self.show_shortcuts
            || self.brushes.browsing()
            || self.export.is_some()
            || self.new_canvas.is_some()
            || self.layer_rename.is_some()
            || egui::Popup::is_any_open(ctx)
            || ctx.input(|i| !i.focused || i.key_down(Key::Space) || i.key_pressed(Key::Escape));
        if blocked {
            session.cancel_stroke();
        } else {
            let primary = PointerButton::Primary;
            let pressed_here = response.is_pointer_button_down_on()
                || response.clicked_by(primary)
                || response.drag_stopped_by(primary)
                || ctx.input(|i| i.pointer.button_pressed(primary) && i.pointer.primary_released());
            ctx.input(|i| {
                for event in &i.events {
                    match *event {
                        egui::Event::PointerButton {
                            button: PointerButton::Primary,
                            pressed: true,
                            pos,
                            modifiers,
                        } if pressed_here && allowed(pos) => {
                            session.stroke = Some(StrokeState {
                                before: session.coverage.clone(),
                                last: None,
                                subtract: brush.subtract ^ modifiers.alt,
                                changed: false,
                            });
                            session.point(world(pos), brush);
                        }
                        egui::Event::PointerMoved(pos) if session.stroke.is_some() => {
                            if allowed(pos) {
                                session.point(world(pos), brush);
                            } else if let Some(stroke) = &mut session.stroke {
                                stroke.last = None;
                            }
                        }
                        egui::Event::PointerButton {
                            button: PointerButton::Primary,
                            pressed: false,
                            pos,
                            ..
                        } => {
                            if allowed(pos) {
                                session.point(world(pos), brush);
                            }
                            session.finish_stroke();
                        }
                        _ => {}
                    }
                }
                if !i.pointer.primary_down() {
                    session.cancel_stroke();
                }
            });
        }
        session.draw(painter, canvas, self.document.width as usize, brush.opacity);
        if !blocked {
            if let Some(pos) = response.hover_pos().filter(|&p| allowed(p)) {
                ctx.set_cursor_icon(egui::CursorIcon::None);
                let radius = (brush.size * self.zoom * 0.5).max(1.);
                let subtract = session.stroke.as_ref().map_or_else(
                    || brush.subtract ^ ctx.input(|i| i.modifiers.alt),
                    |s| s.subtract,
                );
                for (width, color) in [(3., Color32::BLACK), (1., Color32::WHITE)] {
                    let pen = Stroke::new(width, color);
                    painter.circle_stroke(pos, radius, pen);
                    painter.line_segment([pos - egui::vec2(4., 0.), pos + egui::vec2(4., 0.)], pen);
                    if !subtract {
                        painter.line_segment(
                            [pos - egui::vec2(0., 4.), pos + egui::vec2(0., 4.)],
                            pen,
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
