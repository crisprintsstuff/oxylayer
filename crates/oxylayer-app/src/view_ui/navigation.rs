//! Navigation belongs to the tab, never to the undo stack or saved project.
use super::{CanvasZoom, ViewCommand};
use crate::OxyLayerApp;
use eframe::egui::{self, emath::Rot2, Event, Key, PointerButton, Pos2, Rect, Vec2};

#[derive(Default)]
pub(crate) struct Navigation {
    pub angle: f32,
    pub steps: i32,
    pub pivot: Vec2,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
struct Drag {
    button: PointerButton,
    rotate: bool,
    cancelled: bool,
    start: Pos2,
    pan: Vec2,
    angle: f32,
    mode: CanvasZoom,
}

fn wrapped(degrees: f32) -> f32 {
    (degrees + 180.).rem_euclid(360.) - 180.
}

impl OxyLayerApp {
    pub(crate) fn navigating(&self) -> bool {
        self.navigation.drag.is_some()
    }

    pub(super) fn set_view_angle(&mut self, degrees: f32) {
        if !degrees.is_finite() {
            return;
        }
        let change = Rot2::from_angle((degrees - self.navigation.angle).to_radians());
        let pivot = self.navigation.pivot;
        self.pan = pivot + change * (self.pan - pivot);
        self.navigation.angle = wrapped(degrees);
    }

    pub(crate) fn view_controls(&mut self, ui: &mut egui::Ui) {
        if ui
            .small_button("Reset angle")
            .on_hover_text("Reset view rotation")
            .clicked()
        {
            self.run_view_command(ViewCommand::ResetRotation);
        }
        let mut angle = self.navigation.angle;
        if ui
            .add(
                egui::DragValue::new(&mut angle)
                    .speed(0.5)
                    .suffix("°")
                    .range(-180.0..=180.0)
                    .max_decimals(1),
            )
            .on_hover_text("Drag or type a view angle. Hold R and drag on the canvas to rotate.")
            .changed()
        {
            self.set_view_angle(angle);
        }
        ui.separator();
        if ui.small_button("+").on_hover_text("Zoom in").clicked() {
            self.run_view_command(ViewCommand::ZoomIn);
        }
        let percent = self.zoom * ui.ctx().pixels_per_point() * 100.;
        if ui
            .small_button(format!("{percent:.0}%"))
            .on_hover_text("Show at 100%")
            .clicked()
        {
            self.run_view_command(ViewCommand::ActualSize);
        }
        if ui.small_button("−").on_hover_text("Zoom out").clicked() {
            self.run_view_command(ViewCommand::ZoomOut);
        }
        if ui
            .small_button("Fit")
            .on_hover_text("Fit canvas to workspace")
            .clicked()
        {
            self.run_view_command(ViewCommand::FitCanvas);
        }
    }

    fn zoom_at(&mut self, factor: f32, point: Pos2, viewport: Rect, dpi: f32) {
        if !factor.is_finite() || factor <= 0. || factor == 1. {
            return;
        }
        let next = (self.zoom * factor).clamp(0.001 / dpi, 64. / dpi);
        // Preserve the document pixel below the pointer, at any view angle.
        let delta = point - (viewport.center() + self.pan);
        self.pan += delta * (1. - next / self.zoom);
        self.zoom = next;
        self.canvas_zoom = CanvasZoom::Manual;
    }

    /// Capture navigation on press and keep it until release, even if the
    /// modifier is lifted first. Never let the same press reach a paint tool.
    pub(crate) fn navigate(&mut self, response: &egui::Response, viewport: Rect) -> bool {
        let ctx = &response.ctx;
        let dpi = ctx.pixels_per_point();
        let center = self.canvas_area(viewport).center();
        let steps = std::mem::take(&mut self.navigation.steps);
        if steps != 0 {
            self.zoom_at(1.25_f32.powi(steps.clamp(-40, 40)), center, viewport, dpi);
            ctx.request_repaint();
        }
        let blocked = self.show_shortcuts
            || self.brushes.browsing()
            || self.export.is_some()
            || self.new_canvas.is_some()
            || self.layer_rename.is_some()
            || egui::Popup::is_any_open(ctx);
        let ready = !blocked && !ctx.egui_wants_keyboard_input();
        let allowed =
            |p| viewport.contains(p) && !self.paint_exclusions.iter().any(|r| r.contains(p));
        let (pan, press, position, shift, cancel, wheel, pinch, twist) = ctx.input(|i| {
            // A complete key/press/move/release sequence can arrive in one
            // frame. Reconstruct the held keys at the press, not at frame end.
            let held_before =
                |key| ready && !i.key_pressed(key) && (i.key_down(key) || i.key_released(key));
            let mut rotate = held_before(Key::R);
            let mut space = held_before(Key::Space);
            let mut press = None;
            let mut wheel = 0.;
            let mut pan = Vec2::ZERO;
            let mut pinch = 1.;
            let mut twist = 0.;
            // Only physical wheel events count. Inspector inertia must not
            // zoom the canvas when the cursor moves out of a scrolling panel.
            for event in &i.events {
                match *event {
                    Event::Key {
                        key: Key::R,
                        pressed,
                        ..
                    } => rotate = ready && pressed,
                    Event::Key {
                        key: Key::Space,
                        pressed,
                        ..
                    } => space = ready && pressed,
                    Event::PointerButton {
                        pos,
                        button,
                        pressed: true,
                        modifiers,
                    } if allowed(pos)
                        && (button == PointerButton::Middle
                            || (button == PointerButton::Primary
                                && (rotate && !modifiers.command || space))) =>
                    {
                        press = Some((button, pos, rotate && button == PointerButton::Primary));
                    }
                    Event::MouseWheel {
                        unit,
                        delta,
                        source,
                        modifiers,
                        ..
                    } if source != egui::MouseWheelSource::Momentum => {
                        let lines = match unit {
                            egui::MouseWheelUnit::Point => delta / 40.,
                            egui::MouseWheelUnit::Line => delta,
                            egui::MouseWheelUnit::Page => delta * 6.,
                        };
                        if space
                            || (source == egui::MouseWheelSource::Trackpad && !modifiers.command)
                        {
                            pan += lines * 40.;
                        } else {
                            wheel += lines.y;
                            pan.x += lines.x * 40.;
                        }
                    }
                    Event::Zoom(z) => pinch *= z,
                    Event::Rotate(r) => twist += r.to_degrees(),
                    _ => {}
                }
            }
            (
                pan,
                press,
                i.pointer.interact_pos(),
                i.modifiers.shift,
                blocked || !i.focused || i.key_pressed(Key::Escape),
                wheel,
                pinch,
                twist,
            )
        });
        if !blocked
            && !self.navigating()
            && self.gesture.is_none()
            && self.painting.is_none()
            && !self.retouch.painting()
            && !self.moving_pixels()
        {
            if let Some((button, start, rotate)) = press.filter(|(button, _, _)| {
                response.is_pointer_button_down_on()
                    || ctx.input(|i| i.pointer.button_released(*button))
            }) {
                self.navigation.drag = Some(Drag {
                    start,
                    button,
                    rotate,
                    cancelled: false,
                    angle: self.navigation.angle,
                    pan: self.pan,
                    mode: self.canvas_zoom,
                });
            }
        }
        if let Some(drag) = self.navigation.drag {
            let (down, release) = ctx.input(|i| {
                let release = i.events.iter().find_map(|e| match e {
                    Event::PointerButton {
                        button,
                        pos,
                        pressed: false,
                        ..
                    } if *button == drag.button => Some(*pos),
                    _ => None,
                });
                (i.pointer.button_down(drag.button), release)
            });
            if cancel || drag.cancelled {
                self.pan = drag.pan;
                self.canvas_zoom = drag.mode;
                self.navigation.angle = drag.angle;
                self.navigation.drag = Some(Drag {
                    cancelled: true,
                    ..drag
                });
            } else if let Some(pos) = release.or(position) {
                if drag.rotate {
                    let a = drag.start - center;
                    let b = pos - center;
                    let turn = if a.length() < 12. {
                        pos.x - drag.start.x
                    } else {
                        (b.angle() - a.angle()).to_degrees()
                    };
                    let angle = drag.angle + turn;
                    self.navigation.angle = wrapped(if shift {
                        (angle / 15.).round() * 15.
                    } else {
                        angle
                    });
                    // In a panned view, rotate around the visible work area's
                    // center even when the canvas center itself is off screen.
                    let offset = center - viewport.center();
                    self.pan = offset
                        + Rot2::from_angle((self.navigation.angle - drag.angle).to_radians())
                            * (drag.pan - offset);
                } else if pos != drag.start {
                    self.canvas_zoom = CanvasZoom::Manual;
                    self.pan = drag.pan + (pos - drag.start);
                }
            }
            if !down || release.is_some() {
                self.navigation.drag = None;
            }
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            ctx.request_repaint();
            return true;
        }
        if !blocked && response.hovered() {
            if let Some(p) = response.hover_pos().filter(|&p| allowed(p)) {
                if !ctx.input(|i| i.pointer.any_down()) {
                    if pan != Vec2::ZERO {
                        self.pan += pan;
                        self.canvas_zoom = CanvasZoom::Manual;
                    }
                    self.zoom_at(
                        1.08_f32.powf(wheel.clamp(-20., 20.)) * pinch,
                        p,
                        viewport,
                        dpi,
                    );
                    if twist != 0. && twist.is_finite() {
                        self.set_view_angle(self.navigation.angle + twist);
                    }
                    if pan != Vec2::ZERO || wheel != 0. || pinch != 1. || twist != 0. {
                        ctx.request_repaint();
                    }
                }
            }
        }
        false
    }
}
