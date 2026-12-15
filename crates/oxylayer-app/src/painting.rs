//! Route ordered canvas samples to a single undoable brush or eraser gesture.
use crate::{select, ActiveTool, OxyLayerApp};
use eframe::egui::{self, Event, PointerButton, Pos2, Rect, TouchPhase};
use glam::Vec2;
use oxylayer_brush::{BrushSettings, BrushStroke, StrokeInk};
use oxylayer_core::{LayerId, Rgba8};

// Wait briefly for a third point before treating a two-point span as a line.
const IDLE_DELAY: f64 = 0.040;
const FOLLOW_INTERVAL: f64 = 0.016;
type Contact = Option<(egui::TouchDeviceId, egui::TouchId)>;

pub(super) struct Gesture {
    contact: Contact,
    layer: LayerId,
    mask: bool,
    before: Option<oxylayer_io::Project>,
    stroke: Option<BrushStroke>,
    ink: StrokeInk,
    tick: Option<f64>,
}

enum Action {
    Point(Vec2, Option<f32>),
    Pause,
    Tick,
    End,
}

impl OxyLayerApp {
    fn begin_paint(&mut self, contact: Contact) {
        let Some(layer) = self.document.selected_layer().filter(|layer| {
            self.document
                .state(layer.id)
                .is_some_and(|s| s.visible && !s.locked)
                && self.select.can_paint(layer)
        }) else {
            self.status_message = "Select a visible, unlocked image or mask to paint".into();
            return;
        };
        let mask = self.select.editing == Some(layer.id) && layer.mask.is_some();
        let target = if mask {
            layer.mask.as_ref()
        } else {
            layer.as_raster()
        };
        let Some(target) = target else {
            return;
        };
        self.painting = Some(Gesture {
            contact,
            layer: layer.id,
            mask,
            ink: StrokeInk::with_seed(
                target,
                self.stroke_options.tip,
                uuid::Uuid::new_v4().as_u128() as u32,
            ),
            before: Some(self.snapshot()),
            stroke: None,
            tick: None,
        });
    }

    fn paint_action(&mut self, mut action: Action, now: f64) {
        let Some(mut gesture) = self.painting.take() else {
            return;
        };
        let Some(layer) = self
            .document
            .selected_layer()
            .filter(|l| l.id == gesture.layer)
        else {
            return;
        };
        if gesture.mask != (self.select.editing == Some(layer.id) && layer.mask.is_some()) {
            return;
        }
        let Some(size) = layer.transform_size() else {
            return;
        };
        let forward = if gesture.mask {
            layer.mask_matrix().unwrap()
        } else {
            layer.transform.to_affine2(size.x, size.y)
        };
        if let Action::Point(world, force) = action {
            if forward.matrix2.determinant().abs() < 1e-12 {
                return;
            }
            let inverse = forward.inverse();
            let local = inverse.transform_point2(world);
            action = if local.is_finite() && local.min_element() >= 0. && local.cmplt(size).all() {
                Action::Point(local, force)
            } else {
                Action::Pause
            };
        }

        // Do not touch redo or dirty state for a protected stroke.
        let selection = self.select.pixels.as_ref();
        let Some(buffer) = self
            .document
            .selected_layer_mut()
            .and_then(|l| select::paint_target(l, self.select.editing))
        else {
            return;
        };
        let mut changed = false;
        let mut stamp = |pos, settings: &BrushSettings| {
            changed |= gesture.ink.stamp(buffer, pos, settings, |local| {
                selection.map_or(1., |s| {
                    s.sample(forward.transform_point2(local)) as f32 / 255.
                })
            });
        };
        match action {
            Action::Point(local, force) => {
                let stroke = gesture.stroke.get_or_insert_with(|| {
                    let mut settings = self.brush_settings.clone();
                    if gesture.mask {
                        settings.color = Rgba8::WHITE;
                    }
                    BrushStroke::new(settings, self.stroke_options)
                });
                if stroke.sample(local, force, &mut stamp) && self.stroke_options.smoothing {
                    gesture.tick = Some(now + IDLE_DELAY);
                }
            }
            Action::Tick => {
                // Bound work after the window has been asleep.
                if let (Some(tick), Some(stroke)) = (gesture.tick.take(), &mut gesture.stroke) {
                    let steps = 1 + ((now - tick) / FOLLOW_INTERVAL).clamp(0., 7.) as usize;
                    if (0..steps).all(|_| stroke.idle(&mut stamp)) {
                        let next = tick + steps as f64 * FOLLOW_INTERVAL;
                        gesture.tick = Some(if next > now {
                            next
                        } else {
                            now + FOLLOW_INTERVAL
                        });
                    }
                }
            }
            Action::Pause | Action::End => {
                if let Some(stroke) = gesture.stroke.take() {
                    stroke.finish(&mut stamp);
                }
                gesture.tick = None;
            }
        }
        if changed {
            if let Some(before) = gesture.before.take() {
                let label = if self.brush_settings.is_eraser {
                    "Erase"
                } else {
                    "Brush stroke"
                };
                if !gesture.mask && !self.brush_settings.is_eraser {
                    self.remember_ink();
                }
                self.history.push_named(&before, label);
                self.status_message = "Ready".into();
            }
            if gesture.mask {
                self.mask_previews.remove(&gesture.layer);
            } else {
                self.thumbnails.remove(&gesture.layer);
            }
            self.document_changed();
        }
        if !matches!(action, Action::End) {
            self.painting = Some(gesture);
        }
    }

    #[cfg(test)]
    pub(super) fn paint_at(&mut self, world: Vec2) {
        if self.painting.is_none() {
            self.begin_paint(None);
        }
        self.paint_action(Action::Point(world, None), 0.);
        self.paint_action(Action::Tick, 0.04);
    }

    pub(super) fn paint_canvas(&mut self, response: &egui::Response, canvas: Rect) {
        if !matches!(self.active_tool, ActiveTool::Brush | ActiveTool::Eraser) {
            self.painting = None;
            return;
        }
        let ctx = &response.ctx;
        let (now, pan, down) = ctx.input(|i| {
            (
                i.time,
                i.key_down(egui::Key::Space),
                i.pointer.primary_down(),
            )
        });
        if pan
            || self.quick_sample(ctx)
            || self.brushes.browsing()
            || self.show_shortcuts
            || self.export.is_some()
            || self.new_canvas.is_some()
            || self.layer_rename.is_some()
            || egui::Popup::is_any_open(ctx)
        {
            self.paint_action(Action::End, now);
            return;
        }
        let primary = PointerButton::Primary;
        // A complete drag can arrive between frames. egui may then report
        // neither a click nor a drag, so hit-test the original press against
        // the panel bounds from the frame the user actually saw.
        let owns_press = response.is_pointer_button_down_on()
            || response.clicked_by(primary)
            || response.drag_stopped_by(primary)
            || ctx
                .input(|i| i.pointer.button_pressed(primary) && i.pointer.button_released(primary));
        let area = canvas.intersect(response.rect);
        let zoom = self.zoom;
        let point = |pos: Pos2, force| {
            let d = (pos - canvas.min) / zoom;
            if area.contains(pos) {
                Action::Point(Vec2::new(d.x, d.y), force)
            } else {
                Action::Pause
            }
        };

        // egui-winit emits a Touch before its synthetic pointer events. Follow
        // only the initiating contact, keeping force paired with its position.
        ctx.input(|input| {
            for event in &input.events {
                let (contact, phase, pos, force) = match *event {
                    Event::Touch {
                        device_id,
                        id,
                        phase,
                        pos,
                        force,
                    } => (Some((device_id, id)), phase, pos, force),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        ..
                    } => (
                        None,
                        if pressed {
                            TouchPhase::Start
                        } else {
                            TouchPhase::End
                        },
                        pos,
                        None,
                    ),
                    Event::PointerMoved(pos) => (None, TouchPhase::Move, pos, None),
                    Event::PointerGone | Event::WindowFocused(false) => {
                        self.paint_action(Action::End, now);
                        continue;
                    }
                    _ => continue,
                };
                if phase == TouchPhase::Start
                    && self.painting.is_none()
                    && owns_press
                    && area.contains(pos)
                    && !self.paint_exclusions.iter().any(|r| r.contains(pos))
                {
                    self.begin_paint(contact);
                }
                if self.painting.as_ref().is_none_or(|g| g.contact != contact) {
                    continue;
                }
                if phase != TouchPhase::Cancel {
                    self.paint_action(point(pos, force), now);
                }
                if matches!(phase, TouchPhase::End | TouchPhase::Cancel) {
                    self.paint_action(Action::End, now);
                }
            }
        });
        if !down {
            self.paint_action(Action::End, now);
        } else if self
            .painting
            .as_ref()
            .and_then(|g| g.tick)
            .is_some_and(|t| now >= t)
        {
            self.paint_action(Action::Tick, now);
        }
        if let Some(tick) = self.painting.as_ref().and_then(|g| g.tick) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((tick - now).max(0.)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Context, RawInput, Sense};
    use oxylayer_core::PixelBuffer;
    use oxylayer_io::Project;

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Default::default(),
        }
    }
    fn frame(ctx: &Context, app: &mut OxyLayerApp, events: Vec<Event>) {
        let rect = Rect::from_min_size(Pos2::ZERO, egui::Vec2::splat(96.));
        ctx.run_ui(
            RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            },
            |ui| {
                let response = ui.allocate_rect(rect, Sense::click_and_drag());
                app.paint_canvas(&response, rect);
                app.fill_canvas(&response, rect);
            },
        )
        .textures_delta
        .clear();
    }
    fn editor() -> (Context, OxyLayerApp) {
        let ctx = Context::default();
        let mut app = OxyLayerApp::new(None);
        app.replace_project(Project::from_image("Ink", PixelBuffer::new(96, 96)), None);
        app.choose_tool(ActiveTool::Brush);
        app.zoom = 1.;
        app.brush_settings.size = 4.;
        frame(&ctx, &mut app, vec![]);
        (ctx, app)
    }
    #[test]
    fn gradient_uses_batched_release_and_undoes_in_one_step() {
        let (ctx, mut app) = editor();
        app.choose_tool(ActiveTool::Gradient);
        app.brush_settings.color = Rgba8::BLUE;
        let before = app.snapshot();
        let a = pos2(10.5, 20.5);
        let b = pos2(70.5, 20.5);
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(a),
                button(a, true),
                Event::PointerMoved(b),
                button(b, false),
                Event::PointerMoved(pos2(90., 90.)),
            ],
        );
        let pixels = app.document.composite();
        assert_eq!(pixels.get_pixel(10, 20), Some(Rgba8::BLUE));
        assert_eq!(pixels.get_pixel(70, 20), Some(app.colors.background()));
        app.travel_history(false);
        assert_eq!(app.snapshot(), before);
        assert!(!app.history.can_undo());
        app.travel_history(true);
        assert_eq!(app.document.composite(), pixels);
    }

    #[test]
    fn cancelled_preview_does_not_paint_on_release() {
        let (ctx, mut app) = editor();
        app.choose_tool(ActiveTool::Gradient);
        let before = app.snapshot();
        let a = pos2(10., 20.);
        let b = pos2(70., 20.);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(a), button(a, true)],
        );
        frame(&ctx, &mut app, vec![Event::PointerMoved(b)]);
        let mut preview = app.snapshot();
        assert!(app.preview_gradient(&mut preview.document));
        assert_ne!(preview, before);
        assert_eq!(app.snapshot(), before);
        assert!(app.cancel_gradient());
        frame(&ctx, &mut app, vec![button(b, false)]);
        assert_eq!(app.snapshot(), before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn clicks_in_the_library_do_not_paint_through_to_the_canvas() {
        let (ctx, mut app) = editor();
        app.brushes.open_browser();
        let p = pos2(30., 30.);
        let before = app.snapshot();
        frame(&ctx, &mut app, vec![button(p, true), button(p, false)]);
        assert_eq!(app.snapshot(), before);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn fast_stroke_keeps_batched_turns_release_and_one_undo() {
        let (ctx, mut app) = editor();
        let a = pos2(10., 10.);
        let b = pos2(80., 10.);
        let c = pos2(80., 80.);
        let before = app.snapshot();
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(a),
                button(a, true),
                Event::PointerMoved(b),
                button(c, false),
            ],
        );
        assert!(app.painting.is_none());
        let image = app.document.composite();
        for (x, y) in [(10, 10), (48, 10), (80, 10), (80, 48), (80, 79)] {
            assert_eq!(image.get_pixel(x, y).unwrap().a, 255, "at {x},{y}");
        }
        assert_eq!(image.get_pixel(45, 45).unwrap().a, 0);
        assert_eq!(app.history.position(), 1);
        app.travel_history(false);
        assert_eq!(app.snapshot(), before);
    }
    #[test]
    fn touch_pressure_ignores_emulated_pointer_and_other_contacts() {
        let (ctx, mut app) = editor();
        app.stroke_options.pressure_opacity = true;
        let p = pos2(20.5, 20.5);
        let touch = |id, phase, pos| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos,
            force: Some(0.25),
        };
        frame(
            &ctx,
            &mut app,
            vec![
                touch(1, TouchPhase::Start, p),
                Event::PointerMoved(p),
                button(p, true),
            ],
        );
        frame(
            &ctx,
            &mut app,
            vec![
                touch(2, TouchPhase::Start, pos2(40., 40.)),
                Event::PointerMoved(p),
            ],
        );
        frame(
            &ctx,
            &mut app,
            vec![
                touch(1, TouchPhase::End, p),
                button(p, false),
                Event::PointerGone,
            ],
        );
        let image = app.document.composite();
        assert_eq!(image.get_pixel(20, 20).unwrap().a, 64);
        assert_eq!(image.get_pixel(40, 40).unwrap().a, 0);
        assert_eq!(app.history.position(), 1);
    }
    #[test]
    fn reentry_does_not_bridge_a_gap_or_split_undo() {
        let (ctx, mut app) = editor();
        let p = pos2(12., 12.);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(p), button(p, true)],
        );
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(pos2(-10., 40.)),
                Event::PointerMoved(pos2(70., 70.)),
            ],
        );
        frame(&ctx, &mut app, vec![button(pos2(88., 70.), false)]);
        let image = app.document.composite();
        assert_eq!(image.get_pixel(12, 12).unwrap().a, 255);
        assert_eq!(image.get_pixel(41, 41).unwrap().a, 0);
        assert_eq!(image.get_pixel(86, 70).unwrap().a, 255);
        assert_eq!(app.history.position(), 1);
    }

    #[test]
    fn batched_press_on_panel_or_locked_layer_cannot_paint() {
        let (ctx, mut app) = editor();
        let p = pos2(16., 16.);
        let events = vec![
            Event::PointerMoved(p),
            button(p, true),
            button(pos2(80., 70.), false),
        ];
        let before = app.snapshot();
        app.paint_exclusions[0] = Rect::from_center_size(p, egui::vec2(10., 10.));
        frame(&ctx, &mut app, events.clone());
        assert_eq!(before, app.snapshot());
        app.paint_exclusions[0] = Rect::NOTHING;
        app.document.layers[0].locked = true;
        frame(&ctx, &mut app, events);
        assert_eq!(before.document.layers[0].kind, app.document.layers[0].kind);
        assert!(!app.history.can_undo());
    }

    #[test]
    fn batched_eraser_follows_transformed_mask_and_undo_restores_it() {
        let (ctx, mut app) = editor();
        let layer = &mut app.document.layers[0];
        layer.mask = Some(PixelBuffer::filled(96, 96, Rgba8::WHITE));
        layer.transform.translation = Vec2::new(5., 7.);
        app.select.editing = Some(layer.id);
        app.choose_tool(ActiveTool::Eraser);
        let before = app.snapshot();
        let p = pos2(20., 20.);
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(p),
                button(p, true),
                Event::PointerMoved(pos2(35., 35.)),
                button(pos2(55., 37.), false),
            ],
        );
        let painted = &app.document.layers[0];
        assert_eq!(painted.kind, before.document.layers[0].kind);
        let mask = painted.mask.as_ref().unwrap();
        assert_eq!(mask.get_pixel(30, 28).unwrap().a, 0);
        assert_eq!(mask.get_pixel(35, 35).unwrap().a, 255);
        app.travel_history(false);
        assert_eq!(app.snapshot(), before);
    }

    #[test]
    fn opacity_is_per_gesture_across_pauses_reentry_and_undo() {
        let (ctx, mut app) = editor();
        app.brush_settings.opacity = 0.4;
        let p = pos2(15.5, 15.5);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(p), button(p, true)],
        );
        frame(
            &ctx,
            &mut app,
            vec![
                Event::PointerMoved(pos2(45., 15.5)),
                Event::PointerMoved(pos2(-5., 15.5)),
                Event::PointerMoved(p),
            ],
        );
        frame(&ctx, &mut app, vec![button(p, false)]);
        let alpha = |app: &OxyLayerApp| {
            app.document.layers[0]
                .as_raster()
                .unwrap()
                .get_pixel(15, 15)
                .unwrap()
                .a
        };
        assert_eq!(alpha(&app), 102);
        frame(&ctx, &mut app, vec![button(p, true), button(p, false)]);
        assert_eq!(alpha(&app), 163);
        app.travel_history(false);
        assert_eq!(alpha(&app), 102);
        app.travel_history(false);
        assert_eq!(alpha(&app), 0);
    }
}
