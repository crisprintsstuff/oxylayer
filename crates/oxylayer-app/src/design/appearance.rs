use super::*;
use oxylayer_vector::{ColorStop, GradientKind, Pattern, PatternKind, Spread, StrokePosition};

#[derive(Default)]
pub(super) struct Editor {
    clipboard: Option<(Rgba8, Style)>,
    handles: Option<LayerId>,
    selected: usize,
    dragging: Option<usize>,
}

fn rgb(c: Rgba8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

fn insert(g: &mut Gradient, start: Rgba8, position: f32) -> Option<usize> {
    if g.stops.len() >= Gradient::MAX_INTERIOR {
        return None;
    }
    let color = g.sample(start, position);
    let index = g.stops.partition_point(|s| s.position < position);
    g.stops.insert(index, ColorStop { position, color });
    Some(index + 1)
}

fn limits(g: &Gradient, index: usize) -> (f32, f32) {
    let left = index.checked_sub(2).map_or(0., |i| g.stops[i].position);
    let right = g.stops.get(index).map_or(1., |s| s.position);
    (left, right)
}

fn move_stop(g: &mut Gradient, index: usize, pos: f32) {
    if index > 0 && index <= g.stops.len() {
        let (left, right) = limits(g, index);
        g.stops[index - 1].position = pos.clamp(left, right);
    }
}

fn strip(ui: &egui::Ui, r: Rect, fill: Rgba8, g: &Gradient) {
    let paint = ui.painter();
    let step = r.width() / 96.;
    for i in 0..96 {
        let left = r.left() + i as f32 * step;
        let c = g.sample(fill, (i as f32 + 0.5) / 96.);
        let block = Rect::from_min_max(
            egui::pos2(left, r.top()),
            egui::pos2(left + step + 0.5, r.bottom()),
        );
        paint.rect_filled(block, 0., rgb(c));
    }
}

impl Editor {
    pub(super) fn reset(&mut self) {
        self.handles = None;
        self.dragging = None;
        self.selected = 0;
    }

    fn ramp(&mut self, ui: &mut egui::Ui, start: &mut Rgba8, g: &mut Gradient) {
        self.selected = self.selected.min(g.stops.len() + 1);
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 35.),
            egui::Sense::click_and_drag(),
        );
        let ramp = Rect::from_min_max(
            rect.min + egui::vec2(7., 2.),
            rect.max - egui::vec2(7., 12.),
        );
        let position = |p: Pos2| ((p.x - ramp.left()) / ramp.width()).clamp(0., 1.);
        if response.clicked() || response.drag_started() {
            let pos = if response.drag_started() {
                ui.input(|i| i.pointer.press_origin())
            } else {
                response.interact_pointer_pos()
            };
            if let Some(p) = pos {
                let x = position(p);
                // Adjacent stops can share an offset for a hard transition.
                // Repeated clicks cycle through coincident handles.
                let near: Vec<_> = g
                    .colors(*start)
                    .enumerate()
                    .filter(|(_, s)| (s.position - x).abs() * ramp.width() <= 7.)
                    .map(|(i, _)| i)
                    .collect();
                if let Some(&first) = near.first() {
                    self.selected = if response.clicked() {
                        near.iter()
                            .copied()
                            .find(|&i| i > self.selected)
                            .unwrap_or(first)
                    } else if near.contains(&self.selected) {
                        self.selected
                    } else {
                        first
                    };
                } else if let Some(i) = insert(g, *start, x) {
                    self.selected = i;
                }
            }
        }
        if response.dragged() {
            if let Some(p) = response.interact_pointer_pos() {
                move_stop(g, self.selected, position(p));
            }
        }
        response.on_hover_text("Click to add a color stop. Drag a stop to move it.");
        let painter = ui.painter();
        for i in 0..(ramp.width() / 7.).ceil() as usize {
            for row in 0..3 {
                let col = if (row + i) % 2 == 0 { 85 } else { 148 };
                painter.rect_filled(
                    Rect::from_min_size(
                        ramp.min + egui::vec2(7. * i as f32, 7. * row as f32),
                        egui::Vec2::splat(7.),
                    )
                    .intersect(ramp),
                    0.,
                    Color32::from_gray(col),
                );
            }
        }
        strip(ui, ramp, *start, g);
        for (i, s) in g.colors(*start).enumerate() {
            let p = egui::pos2(ramp.left() + s.position * ramp.width(), ramp.bottom() + 4.);
            painter.circle_filled(
                p,
                7.,
                if self.selected == i {
                    Color32::LIGHT_BLUE
                } else {
                    Color32::WHITE
                },
            );
            painter.circle_filled(p, 5.5, Color32::BLACK);
            painter.circle_filled(p, 4.5, rgb(s.color));
        }
        ui.horizontal(|ui| {
            let index = self.selected;
            let n = g.stops.len();
            let inside = index > 0 && index <= n;
            let (left, right) = limits(g, index);
            let (color, mut pos) = if index == 0 {
                (&mut *start, 0.)
            } else if inside {
                let s = &mut g.stops[index - 1];
                (&mut s.color, s.position)
            } else {
                (&mut g.end, 1.)
            };
            swatch(ui, color);
            pos *= 100.;
            if ui
                .add_enabled(
                    inside,
                    egui::DragValue::new(&mut pos)
                        .range(left * 100.0..=right * 100.)
                        .suffix("%")
                        .speed(0.5),
                )
                .changed()
            {
                move_stop(g, index, pos / 100.);
            }
            if ui
                .add_enabled(n < Gradient::MAX_INTERIOR, egui::Button::new("+ Stop"))
                .clicked()
            {
                let positions: Vec<_> = g.colors(*start).map(|s| s.position).collect();
                if let Some(gap) = positions
                    .windows(2)
                    .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
                {
                    self.selected = insert(g, *start, (gap[0] + gap[1]) * 0.5).unwrap();
                }
            }
            if ui
                .add_enabled(inside, egui::Button::new("−"))
                .on_hover_text("Remove stop")
                .clicked()
            {
                g.stops.remove(index - 1);
                self.selected -= 1;
            }
            if ui.button("Reverse").clicked() {
                g.reverse(start);
                self.selected = g.stops.len() + 1 - self.selected;
            }
        });
    }

    fn gradient(&mut self, ui: &mut egui::Ui, id: LayerId, fill: &mut Rgba8, g: &mut Gradient) {
        ui.horizontal(|ui| {
            for (kind, label) in [
                (GradientKind::Linear, "Linear"),
                (GradientKind::Radial, "Radial"),
                (GradientKind::Angular, "Angular"),
            ] {
                if ui.selectable_value(&mut g.kind, kind, label).changed() {
                    g.handles = None;
                }
            }
        });
        self.ramp(ui, fill, g);
        ui.horizontal(|ui| {
            ui.label("Presets");
            for (name, colors) in [
                ("Sunset", [0x5328ae, 0xff466d, 0xffd784]),
                ("Lagoon", [0x173467, 0x008ba5, 0x79f6ca]),
                ("Dusk", [0x152045, 0x7947ba, 0xffb1cc]),
                ("Citrus", [0xfa4836, 0xff9825, 0xffeb85]),
            ] {
                let [a, b, c] =
                    colors.map(|v: u32| Rgba8::new((v >> 16) as u8, (v >> 8) as u8, v as u8, 255));
                let (r, response) =
                    ui.allocate_exact_size(egui::vec2(42., 17.), egui::Sense::click());
                let preset = Gradient {
                    end: c,
                    stops: vec![ColorStop {
                        color: b,
                        position: 0.5,
                    }],
                    ..Default::default()
                };
                strip(ui, r, a, &preset);
                if response.on_hover_text(name).clicked() {
                    *fill = a;
                    g.end = c;
                    g.stops = preset.stops;
                    self.selected = 1;
                }
            }
        });
        ui.horizontal(|ui| {
            let mut visible = self.handles == Some(id);
            if ui.checkbox(&mut visible, "Edit on canvas").changed() {
                self.handles = visible.then_some(id);
                self.dragging = None;
            }
            if ui.button("Fit to layer").clicked() {
                g.handles = None;
                g.aspect = 1.;
            }
        });
        if g.handles.is_none() {
            ui.add(
                egui::Slider::new(&mut g.angle, -180.0..=180.)
                    .suffix("°")
                    .text("Angle"),
            );
        } else if self.handles == Some(id) {
            ui.weak("Drag the endpoints or stops on the canvas.");
        } else {
            ui.weak("Enable canvas editing to change placement.");
        }
        if g.kind == GradientKind::Radial {
            ui.add(
                egui::Slider::new(&mut g.aspect, 0.1..=5.)
                    .logarithmic(true)
                    .clamping(egui::SliderClamping::Edits)
                    .text("Aspect"),
            );
        }
        if g.kind != GradientKind::Angular {
            ui.horizontal(|ui| {
                ui.label("Edges");
                ui.selectable_value(&mut g.spread, Spread::Pad, "Extend");
                ui.selectable_value(&mut g.spread, Spread::Repeat, "Repeat");
                ui.selectable_value(&mut g.spread, Spread::Reflect, "Mirror");
            });
        }
    }

    pub(super) fn show_handles(&mut self, id: LayerId) {
        self.reset();
        self.handles = Some(id);
    }

    pub(super) fn fill_controls(
        &mut self,
        ui: &mut egui::Ui,
        id: LayerId,
        fill: &mut Rgba8,
        s: &mut Style,
        colors: &mut crate::colors::Colors,
    ) {
        ui.separator();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6., 7.);
            ui.horizontal(|ui| {
                ui.strong("Fill");
                swatch(ui, fill);
                if ui
                    .selectable_label(s.gradient.is_none() && s.pattern.is_none(), "Solid")
                    .clicked()
                {
                    s.gradient = None;
                    s.pattern = None;
                    self.reset();
                }
                if ui
                    .selectable_label(s.gradient.is_some(), "Gradient")
                    .clicked()
                    && s.gradient.is_none()
                {
                    s.gradient = Some(Gradient::default());
                    s.pattern = None;
                    self.reset();
                    self.handles = Some(id);
                }
                if ui
                    .selectable_label(s.pattern.is_some(), "Pattern")
                    .clicked()
                    && s.pattern.is_none()
                {
                    s.gradient = None;
                    self.reset();
                    s.pattern = Some(Pattern {
                        kind: PatternKind::Stripes,
                        alternate: Rgba8::WHITE,
                        angle: 45.,
                        spacing: 24.,
                    });
                }
            });
            if let Some(g) = &mut s.gradient {
                self.gradient(ui, id, fill, g);
            }
            ui.collapsing("Swatches", |ui| {
                let target = match &mut s.gradient {
                    Some(g) if self.selected > g.stops.len() => &mut g.end,
                    Some(g) if self.selected > 0 => &mut g.stops[self.selected - 1].color,
                    _ => &mut *fill,
                };
                colors.palette_ui(ui, target);
            });
            if let Some(pattern) = &mut s.pattern {
                ui.horizontal(|ui| {
                    swatch(ui, &mut pattern.alternate);
                    ui.selectable_value(&mut pattern.kind, PatternKind::Stripes, "Stripes");
                    ui.selectable_value(&mut pattern.kind, PatternKind::Dots, "Dots");
                    ui.selectable_value(&mut pattern.kind, PatternKind::Checker, "Checker");
                });
                ui.add(
                    egui::Slider::new(&mut pattern.spacing, 1.0..=1024.)
                        .logarithmic(true)
                        .suffix(" px")
                        .text("Spacing"),
                );
                ui.add(
                    egui::Slider::new(&mut pattern.angle, -180.0..=180.)
                        .suffix("°")
                        .text("Angle"),
                );
            }
        });
    }

    pub(super) fn controls(
        &mut self,
        ui: &mut egui::Ui,
        id: LayerId,
        fill: &mut Rgba8,
        s: &mut Style,
        colors: &mut crate::colors::Colors,
    ) {
        self.fill_controls(ui, id, fill, s, colors);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6., 7.);
            ui.separator();
            ui.horizontal(|ui| {
                toggle(
                    ui,
                    "Stroke",
                    &mut s.stroke,
                    Outline {
                        color: Rgba8::new(34, 31, 60, 255),
                        width: 2.,
                    },
                );
                if let Some(line) = &mut s.stroke {
                    swatch(ui, &mut line.color);
                    ui.add(
                        egui::DragValue::new(&mut line.width)
                            .range(0.1..=64.)
                            .speed(0.25)
                            .suffix(" px"),
                    );
                }
            });
            if s.stroke.is_some() {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut s.stroke_position, StrokePosition::Inside, "Inside");
                    ui.selectable_value(&mut s.stroke_position, StrokePosition::Center, "Center");
                    ui.selectable_value(&mut s.stroke_position, StrokePosition::Outside, "Outside");
                });
            }
            shadow(ui, "Drop shadow", &mut s.shadow);
            shadow(ui, "Inner shadow", &mut s.inner_shadow);
            ui.horizontal(|ui| {
                toggle(
                    ui,
                    "Outer glow",
                    &mut s.glow,
                    Outline {
                        color: Rgba8::new(255, 222, 139, 220),
                        width: 16.,
                    },
                );
                if let Some(glow) = &mut s.glow {
                    swatch(ui, &mut glow.color);
                    ui.add(
                        egui::DragValue::new(&mut glow.width)
                            .range(1.0..=128.)
                            .suffix(" px"),
                    );
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Copy style").clicked() {
                    self.clipboard = Some((*fill, s.clone()));
                }
                if ui
                    .add_enabled(self.clipboard.is_some(), egui::Button::new("Paste style"))
                    .clicked()
                {
                    (*fill, *s) = self.clipboard.clone().unwrap();
                    self.reset();
                }
                if ui.button("Clear style").clicked() {
                    *s = Style::default();
                    self.reset();
                }
            });
        });
    }
}

fn shadow(ui: &mut egui::Ui, label: &str, value: &mut Option<Shadow>) {
    ui.push_id(label, |ui| {
        ui.horizontal(|ui| {
            toggle(
                ui,
                label,
                value,
                Shadow {
                    color: Rgba8::new(0, 0, 0, 145),
                    offset: Vec2::new(4., 8.),
                    blur: 10.,
                },
            );
            if let Some(s) = value {
                swatch(ui, &mut s.color);
                ui.label("Blur");
                ui.add(
                    egui::DragValue::new(&mut s.blur)
                        .range(0.0..=64.)
                        .suffix(" px"),
                );
            }
        });
        if let Some(s) = value {
            ui.horizontal(|ui| {
                for (name, v) in [("X", &mut s.offset.x), ("Y", &mut s.offset.y)] {
                    ui.label(name);
                    ui.add(egui::DragValue::new(v).range(-512.0..=512.).suffix(" px"));
                }
            });
        }
    });
}

impl OxyLayerApp {
    pub(super) fn gradient_canvas(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
    ) -> bool {
        let editor = &mut self.design.appearance;
        let Some(id) = editor.handles else {
            return false;
        };
        let Some(layer) = self.document.selected_layer().filter(|l| {
            l.id == id
                && self
                    .document
                    .state(id)
                    .is_some_and(|s| s.visible && !s.locked)
        }) else {
            return false;
        };
        let mut edited = layer.clone();
        let (fill, style) = match &mut edited.kind {
            LayerKind::Text(t) => (t.color, &mut t.style),
            LayerKind::Shape(s) => (s.color, &mut s.style),
            LayerKind::Fill(f) => (f.color, &mut f.style),
            _ => return false,
        };
        let Some(g) = &mut style.gradient else {
            return false;
        };
        let drawing = layer.drawing().unwrap();
        let Some(path) = drawing.outline() else {
            return false;
        };
        let size = drawing.size;
        let Some(inverse) = layer.transform.to_inverse_affine2(size.x, size.y) else {
            return false;
        };
        let matrix = layer.transform.to_affine2(size.x, size.y);
        let screen = |p: Vec2| {
            let world = matrix.transform_point2(p + drawing.offset) * self.zoom;
            canvas.min + egui::vec2(world.x, world.y)
        };
        let local = |pos: Pos2| {
            let v = (pos - canvas.min) / self.zoom;
            inverse.transform_point2(Vec2::new(v.x, v.y)) - drawing.offset
        };
        let bounds = path.bounds();
        let mut points = g.endpoints(bounds);
        let [from, to] = points.map(screen);
        painter.line_segment([from, to], Stroke::new(3., Color32::BLACK));
        painter.line_segment([from, to], Stroke::new(1.5, Color32::WHITE));
        let (origin, pointer, down) = response.ctx.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
            )
        });
        let button = egui::PointerButton::Primary;
        let start = response.drag_started_by(button);
        let hit = if start { origin } else { pointer };
        let mut nearest = None;
        let mut best = 11.;
        let last = g.stops.len() + 1;
        for (i, s) in g.colors(fill).enumerate() {
            let p = from + (to - from) * s.position;
            let r = if i == 0 || i == last { 8. } else { 6. };
            painter.circle_filled(p, r + 1., Color32::BLACK);
            painter.circle_filled(
                p,
                r,
                if editor.selected == i {
                    Color32::LIGHT_BLUE
                } else {
                    Color32::WHITE
                },
            );
            painter.circle_filled(p, r - 2., rgb(s.color));
            if let Some(d) = hit.map(|h| h.distance(p)).filter(|d| *d < best) {
                nearest = Some(i);
                best = d;
            }
        }
        if response.hovered() {
            response.ctx.set_cursor_icon(if nearest.is_some() {
                egui::CursorIcon::Grab
            } else {
                egui::CursorIcon::Default
            });
        }
        if start || response.clicked_by(button) {
            if let Some(i) = nearest {
                editor.selected = i;
            }
            editor.dragging = if start { nearest } else { None };
        }
        let drag = editor.dragging;
        if !down {
            editor.dragging = None;
        }
        if let (Some(i), Some(p)) = (drag, pointer) {
            let target = local(p);
            if i == 0 || i == last {
                points[usize::from(i == last)] = target;
                if points[0].distance(points[1]) > 0.1 {
                    g.place(bounds, points);
                }
            } else {
                let delta = points[1] - points[0];
                let position = (target - points[0]).dot(delta) / delta.length_squared();
                if position.is_finite() {
                    move_stop(g, i, position);
                }
            }
            if edited != *layer {
                self.record_named_control(&self.snapshot(), &response.ctx, "Move gradient");
                self.thumbnails.remove(&id);
                *self.document.selected_layer_mut().unwrap() = edited;
                self.document_changed();
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn added_stops_preserve_color_and_cannot_cross_neighbors() {
        let mut g = Gradient {
            end: Rgba8::BLUE,
            ..Default::default()
        };
        let color = g.sample(Rgba8::RED, 0.75);
        assert_eq!(insert(&mut g, Rgba8::RED, 0.75), Some(1));
        assert_eq!(g.stops[0].color, color);
        assert_eq!(insert(&mut g, Rgba8::RED, 0.25), Some(1));
        move_stop(&mut g, 1, 0.9);
        assert_eq!(g.stops[0].position, 0.75);
        move_stop(&mut g, 2, 0.1);
        assert_eq!(g.stops[1].position, 0.75);
        for i in 2..Gradient::MAX_INTERIOR {
            insert(&mut g, Rgba8::RED, i as f32 / 16.).unwrap();
        }
        assert_eq!(insert(&mut g, Rgba8::RED, 0.7), None);
        assert!(g.valid());
    }
}
