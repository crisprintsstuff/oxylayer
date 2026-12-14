//! Arrange drags starting inside the pixel selection lift it to its own
//! layer. Only the rendering copy changes until the pointer is released.
use super::*;
use egui::{PointerButton, Rect};

pub(super) struct Move {
    start: Vec2,
    original: Vec2,
    preview: Document,
}

impl OxyLayerApp {
    pub(crate) fn moving_pixels(&self) -> bool {
        self.edit.moving.is_some()
    }

    pub(crate) fn cancel_move(&mut self) {
        self.needs_recomposite |= self.edit.moving.take().is_some();
    }

    pub(crate) fn preview_move(&self, doc: &mut Document) -> bool {
        if let Some(m) = &self.edit.moving {
            *doc = m.preview.clone();
            return true;
        }
        false
    }

    fn begin_move(&self, start: Vec2) -> Result<Move, &'static str> {
        let sel = self.select.pixels.as_ref().ok_or(EMPTY)?;
        let (part, remaining) = sel.lift(self.pixel_source(true)?, true).ok_or(EMPTY)?;
        let mut preview = self.document.clone();
        let original = part.transform.translation;
        preview.selected_layer_mut().unwrap().kind = LayerKind::Raster(remaining.unwrap());
        preview.insert_above_selection(part);
        Ok(Move {
            start,
            original,
            preview,
        })
    }

    pub(crate) fn move_pixels(&mut self, response: &egui::Response, canvas: Rect) -> bool {
        if self.active_tool != ActiveTool::Arrange
            || self.gesture.is_some()
            || self.select.pixels.is_none()
        {
            self.cancel_move();
            return false;
        }
        let ctx = &response.ctx;
        let (origin, pos, released, down, blocked, extend) = ctx.input(|i| {
            let button = |pressed| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::PointerButton {
                        button: PointerButton::Primary,
                        pressed: state,
                        pos,
                        ..
                    } if *state == pressed => Some(*pos),
                    _ => None,
                })
            };
            let up = button(false);
            (
                i.pointer.press_origin().or_else(|| button(true)),
                up.or(i.pointer.interact_pos()),
                up.is_some(),
                i.pointer.primary_down(),
                !i.focused || i.key_down(Key::Space) || i.key_pressed(Key::Escape),
                i.modifiers.command || i.modifiers.shift,
            )
        });
        if blocked
            || self.new_canvas.is_some()
            || self.show_shortcuts
            || self.export.is_some()
            || self.layer_rename.is_some()
            || egui::Popup::is_any_open(ctx)
        {
            let moving = self.moving_pixels();
            self.cancel_move();
            return moving;
        }
        let zoom = self.zoom;
        let world = |p: egui::Pos2| {
            let d = (p - canvas.min) / zoom;
            Vec2::new(d.x, d.y)
        };
        if !self.moving_pixels() {
            if extend {
                return false;
            }
            let inside = |p| {
                canvas.contains(p)
                    && response.rect.contains(p)
                    && !self.paint_exclusions.iter().any(|r| r.contains(p))
                    && self
                        .select
                        .pixels
                        .as_ref()
                        .is_some_and(|s| s.sample(world(p)) > 0)
            };
            if response.hover_pos().is_some_and(inside) {
                ctx.set_cursor_icon(egui::CursorIcon::Move);
            }
            let Some(p) = origin.filter(|&p| inside(p)) else {
                return false;
            };
            let batched = released && pos.is_some_and(|end| p.distance(end) > 3.);
            if !response.drag_started_by(PointerButton::Primary) && !batched {
                return false;
            }
            match self.begin_move(world(p)) {
                Ok(m) => {
                    self.edit.moving = Some(m);
                    self.needs_recomposite = true;
                }
                Err(err) => {
                    self.status_message = err.into();
                    return true;
                }
            }
        }
        let Some(point) = pos.filter(|_| down || released) else {
            self.cancel_move();
            return true;
        };
        let m = self.edit.moving.as_mut().unwrap();
        let delta = (world(point) - m.start).round();
        let t = &mut m.preview.selected_layer_mut().unwrap().transform;
        let next = m.original + delta;
        self.needs_recomposite |= t.translation != next || released;
        t.translation = next;
        if released {
            let m = self.edit.moving.take().unwrap();
            if delta != Vec2::ZERO {
                self.checkpoint("Move selection");
                if let Some(id) = self.document.selected_layer_id {
                    self.thumbnails.remove(&id);
                }
                self.document = m.preview;
                self.select.deselect();
                self.document_changed();
                self.status_message = "Moved selection to a new layer".into();
            }
        }
        true
    }
}
