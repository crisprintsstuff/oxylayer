//! Layer and whole-canvas adjustments share controls and ordered effect entries.
use crate::{ActiveTool, OxyLayerApp};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use oxylayer_core::{LayerId, PixelBuffer};
use oxylayer_filter::{ColorAdjustments, Curve, Effect, Filter, Levels};
use oxylayer_io::Effects;

#[derive(Default)]
pub(super) struct Enhance {
    pub canvas: bool,
    pub comparing: bool,
    target: Option<LayerId>,
    index: usize,
    channel: usize,
    dragging: Option<usize>,
}

impl OxyLayerApp {
    pub(super) fn effects_controls(&mut self, ui: &mut egui::Ui) {
        let adjustment = self
            .document
            .selected_layer()
            .is_some_and(|l| l.is_adjustment());
        let state = &mut self.enhance;
        ui.horizontal(|ui| {
            let target = if adjustment {
                "Adjustment"
            } else if self.document.selected_layer().is_some_and(|l| l.is_group()) {
                "Group"
            } else {
                "Layer"
            };
            ui.selectable_value(&mut state.canvas, false, target);
            ui.selectable_value(&mut state.canvas, true, "Canvas");
            let compare = ui
                .button("Hold to compare")
                .on_hover_text("Temporarily bypass edits on this target");
            let down = compare.is_pointer_button_down_on();
            if state.comparing != down {
                state.comparing = down;
                self.needs_recomposite = true;
            }
        });
        let id = if state.canvas {
            None
        } else {
            self.document.selected_layer_id
        };
        if state.target != id {
            state.target = id;
            state.index = 0;
            state.channel = 0;
            state.dragging = None;
        }
        if !state.canvas {
            let Some(l) = self.document.selected_layer() else {
                ui.weak("Select a layer or choose Canvas.");
                return;
            };
            ui.add(egui::Label::new(egui::RichText::new(&l.name).strong()).truncate());
            let Some(info) = self.document.state(l.id) else {
                return;
            };
            if info.locked {
                ui.weak("Unlock this layer to edit its effects.");
                return;
            }
            if !info.visible {
                ui.weak("This layer is hidden.");
            }
            if adjustment {
                let scope = if l.is_clipping_mask {
                    if let Some(base) = info.clip_base {
                        format!("Clipped to {}", self.document.layers[base].name)
                    } else {
                        "Missing clipping base".into()
                    }
                } else if let Some(parent) = info.parent {
                    format!("Layers below in {}", self.document.layers[parent].name)
                } else {
                    "All layers below".into()
                };
                ui.add(egui::Label::new(egui::RichText::new(scope).weak()).truncate());
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.active_tool, ActiveTool::ColorGrading, "Color");
                    ui.selectable_value(&mut self.active_tool, ActiveTool::Effects, "Effects");
                    ui.menu_button("Mask", |ui| self.mask_controls(ui));
                });
                if !matches!(
                    self.active_tool,
                    ActiveTool::ColorGrading | ActiveTool::Effects
                ) {
                    return;
                }
            }
        } else {
            ui.weak("Applies after all layers are composited.");
        }
        ui.separator();
        let before = self.snapshot();
        let state = &mut self.enhance;
        let (color, stack) = if let Some(layer) = id.and_then(|id| self.document.find_layer_mut(id))
        {
            (&mut layer.adjustments, &mut layer.effects)
        } else {
            (&mut self.effects.color_adjustments, &mut self.effects.stack)
        };
        let output = self.rendered.as_ref();
        if self.active_tool == ActiveTool::ColorGrading {
            ui.horizontal(|ui| {
                for (name, filter) in [
                    ("Levels", Filter::Levels(Default::default())),
                    ("Curves", Filter::Curves(Default::default())),
                ] {
                    if ui.button(name).clicked() {
                        state.index = stack
                            .iter()
                            .position(|e| {
                                std::mem::discriminant(&e.filter) == std::mem::discriminant(&filter)
                            })
                            .unwrap_or_else(|| {
                                stack.push(Effect::new(filter));
                                stack.len() - 1
                            });
                        state.channel = 0;
                        self.active_tool = ActiveTool::Effects;
                    }
                }
                if ui.button("Reset color").clicked() {
                    *color = ColorAdjustments::default();
                }
            });
            histogram(ui, output, 0);
            color_controls(ui, color);
        } else {
            state.stack_controls(ui, stack, output);
            if state.canvas {
                ui.separator();
                egui::CollapsingHeader::new("Canvas vignette and focus")
                    .default_open(true)
                    .show(ui, |ui| canvas_controls(ui, &mut self.effects));
            }
        }
        if let Some(id) = id {
            if self.document.find_layer(id) != before.document.find_layer(id) {
                self.record_control(&before, ui.ctx());
                self.thumbnails.remove(&id);
                self.document_changed();
            }
        } else if self.effects != before.effects {
            self.record_control(&before, ui.ctx());
        }
    }
}

fn color_controls(ui: &mut egui::Ui, c: &mut ColorAdjustments) {
    ui.add(
        egui::Slider::new(&mut c.exposure, -3.0..=3.)
            .text("Exposure")
            .suffix(" EV"),
    );
    for (name, value) in [
        ("Brightness", &mut c.brightness),
        ("Contrast", &mut c.contrast),
        ("Highlights", &mut c.highlights),
        ("Shadows", &mut c.shadows),
        ("Saturation", &mut c.saturation),
        ("Vibrance", &mut c.vibrance),
        ("Temperature", &mut c.temperature),
        ("Tint", &mut c.tint),
    ] {
        ui.add(egui::Slider::new(value, -1.0..=1.).text(name));
    }
    ui.horizontal(|ui| {
        ui.checkbox(&mut c.black_and_white, "Black & white");
        ui.checkbox(&mut c.invert, "Invert");
    });
}

fn canvas_controls(ui: &mut egui::Ui, e: &mut Effects) {
    ui.checkbox(&mut e.vignette_enabled, "Vignette");
    if e.vignette_enabled {
        ui.add(egui::Slider::new(&mut e.vignette_radius, 0.0..=1.).text("Radius"));
        let mut strength = e.vignette_strength();
        if ui
            .add(egui::Slider::new(&mut strength, 0.0..=1.).text("Intensity"))
            .changed()
        {
            e.vignette_mix = Some(strength);
        }
        ui.add(egui::Slider::new(&mut e.vignette_falloff, 0.0..=1.).text("Falloff"));
    }
    ui.checkbox(&mut e.focus_enabled, "Focus");
    if e.focus_enabled {
        ui.add(
            egui::Slider::new(&mut e.focus_blur, 0.0..=20.)
                .text("Blur")
                .suffix(" px"),
        );
        ui.add(egui::Slider::new(&mut e.focus_transition, 0.0..=1.).text("Transition"));
    }
}

fn choices() -> [(&'static str, Filter); 6] {
    [
        ("Levels", Filter::Levels(Default::default())),
        ("Curves", Filter::Curves(Default::default())),
        ("Gaussian blur", Filter::Blur { radius: 4. }),
        ("Sharpen", Filter::Sharpen { amount: 1. }),
        ("Pixelate", Filter::Pixelate { size: 12 }),
        (
            "Vignette",
            Filter::Vignette {
                radius: 0.55,
                softness: 0.45,
            },
        ),
    ]
}

fn label(filter: &Filter) -> &'static str {
    match filter {
        Filter::Levels(_) => "Levels",
        Filter::Curves(_) => "Curves",
        Filter::Blur { .. } => "Gaussian blur",
        Filter::Sharpen { .. } => "Sharpen",
        Filter::Pixelate { .. } => "Pixelate",
        Filter::Vignette { .. } => "Vignette",
    }
}

impl Enhance {
    fn stack_controls(
        &mut self,
        ui: &mut egui::Ui,
        stack: &mut Vec<Effect>,
        output: Option<&PixelBuffer>,
    ) {
        ui.horizontal(|ui| {
            ui.menu_button("+ Add effect", |ui| {
                for (name, filter) in choices() {
                    if ui.button(name).clicked() {
                        self.index = stack.len();
                        self.channel = 0;
                        stack.push(Effect::new(filter));
                        ui.close();
                    }
                }
            });
            ui.weak("Runs top to bottom");
        });
        if stack.is_empty() {
            ui.weak("Add a filter, Levels or Curves to start.");
            return;
        }
        self.index = self.index.min(stack.len() - 1);
        let mut move_to = None;
        let mut remove = None;
        let count = stack.len();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5., 4.);
            for (index, effect) in stack.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut effect.enabled, "")
                            .on_hover_text("Enable effect");
                        if ui
                            .add_sized(
                                [133., 23.],
                                egui::Button::selectable(
                                    self.index == index,
                                    label(&effect.filter),
                                ),
                            )
                            .clicked()
                        {
                            self.index = index;
                            self.channel = 0;
                        }
                        if ui
                            .add_enabled(index > 0, egui::Button::new("↑"))
                            .on_hover_text("Apply earlier")
                            .clicked()
                        {
                            move_to = Some((index, index - 1));
                        }
                        if ui
                            .add_enabled(index + 1 < count, egui::Button::new("↓"))
                            .on_hover_text("Apply later")
                            .clicked()
                        {
                            move_to = Some((index, index + 1));
                        }
                        if ui.button("✕").on_hover_text("Remove effect").clicked() {
                            remove = Some(index);
                        }
                    })
                });
            }
        });
        if let Some((from, to)) = move_to {
            stack.swap(from, to);
            self.index = to;
        }
        if let Some(i) = remove {
            stack.remove(i);
            if i < self.index {
                self.index -= 1;
            }
            return;
        }
        ui.separator();
        let effect = &mut stack[self.index];
        ui.horizontal(|ui| {
            ui.strong(label(&effect.filter));
            if ui.button("Reset").clicked() {
                if let Some((_, filter)) = choices()
                    .into_iter()
                    .find(|(name, _)| *name == label(&effect.filter))
                {
                    *effect = Effect::new(filter);
                }
            }
        });
        ui.add_enabled_ui(effect.enabled, |ui| {
            ui.add(egui::Slider::new(&mut effect.mix, 0.0..=1.).text("Mix"));
            match &mut effect.filter {
                Filter::Levels(levels) => {
                    histogram(ui, output, 0);
                    levels_controls(ui, levels);
                }
                Filter::Curves(curves) => {
                    ui.horizontal(|ui| {
                        for (i, name) in ["RGB", "Red", "Green", "Blue"].iter().enumerate() {
                            ui.selectable_value(&mut self.channel, i, *name);
                        }
                    });
                    let curve = &mut curves.channels[self.channel];
                    self.curve_editor(ui, curve, output);
                    if ui.button("Reset channel").clicked() {
                        *curve = Curve::default();
                    }
                }
                Filter::Blur { radius } => {
                    ui.add(
                        egui::Slider::new(radius, 0.0..=40.)
                            .suffix(" px")
                            .text("Radius"),
                    );
                }
                Filter::Sharpen { amount } => {
                    ui.add(egui::Slider::new(amount, 0.0..=5.).text("Amount"));
                }
                Filter::Pixelate { size } => {
                    ui.add(
                        egui::Slider::new(size, 1..=256)
                            .suffix(" px")
                            .text("Block size"),
                    );
                }
                Filter::Vignette { radius, softness } => {
                    ui.add(egui::Slider::new(radius, 0.0..=1.).text("Radius"));
                    ui.add(egui::Slider::new(softness, 0.01..=1.).text("Falloff"));
                }
            }
        });
    }

    fn curve_editor(&mut self, ui: &mut egui::Ui, curve: &mut Curve, output: Option<&PixelBuffer>) {
        if !curve.valid() {
            ui.weak("Reset this channel to edit the curve.");
            return;
        }
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), 155.),
            Sense::click_and_drag(),
        );
        let rect = rect.shrink(5.);
        let painter = ui.painter();
        draw_histogram(painter, rect, output, self.channel);
        let pos = |[x, y]: [u8; 2]| {
            Pos2::new(
                rect.left() + rect.width() * x as f32 / 255.,
                rect.bottom() - rect.height() * y as f32 / 255.,
            )
        };
        let data = |p: Pos2| {
            [
                ((p.x - rect.left()) * 255. / rect.width()).round() as u8,
                ((rect.bottom() - p.y) * 255. / rect.height()).round() as u8,
            ]
        };
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let points = &mut curve.points;
        if response.clicked() || response.drag_started() || response.secondary_clicked() {
            let origin = ui
                .input(|i| i.pointer.press_origin())
                .or(response.interact_pointer_pos());
            if let Some(p) = origin {
                let near = points.iter().position(|v| pos(*v).distance(p) < 9.);
                if response.secondary_clicked() {
                    if let Some(i) = near.filter(|&i| i > 0 && i + 1 < points.len()) {
                        points.remove(i);
                    }
                } else {
                    let point = data(p);
                    let index = near.unwrap_or_else(|| {
                        match points.binary_search_by_key(&point[0], |v| v[0]) {
                            Ok(i) => i,
                            Err(i) => {
                                points.insert(i, point);
                                i
                            }
                        }
                    });
                    self.dragging = Some(index);
                }
            }
        }
        if let (Some(i), Some(p)) = (self.dragging, response.interact_pointer_pos()) {
            if i < points.len() {
                let [x, y] = data(p);
                if i > 0 && i + 1 < points.len() {
                    points[i][0] = x.clamp(points[i - 1][0] + 1, points[i + 1][0] - 1);
                }
                points[i][1] = y;
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.dragging = None;
        }
        for i in [64, 128, 192] {
            let grid = Stroke::new(1., Color32::from_white_alpha(30));
            painter.line_segment([pos([0, i]), pos([255, i])], grid);
            painter.line_segment([pos([i, 0]), pos([i, 255])], grid);
        }
        painter.line_segment(
            [pos([0, 0]), pos([255, 255])],
            Stroke::new(1., Color32::GRAY),
        );
        let color = [
            Color32::WHITE,
            Color32::LIGHT_RED,
            Color32::LIGHT_GREEN,
            Color32::LIGHT_BLUE,
        ][self.channel];
        let line = curve
            .table()
            .into_iter()
            .enumerate()
            .map(|(i, y)| pos([i as u8, y]))
            .collect();
        painter.add(egui::Shape::line(line, Stroke::new(2., color)));
        for &point in &curve.points {
            painter.circle(
                pos(point),
                4.,
                Color32::from_rgb(255, 59, 92),
                Stroke::new(1., Color32::WHITE),
            );
        }
        ui.weak("Click to add · Drag to move · Right-click to remove");
    }
}

fn levels_controls(ui: &mut egui::Ui, l: &mut Levels) {
    ui.add(egui::Slider::new(&mut l.black, 0..=l.white.saturating_sub(1)).text("Black"));
    ui.add(
        egui::Slider::new(&mut l.gamma, 0.1..=10.)
            .logarithmic(true)
            .text("Gamma"),
    );
    ui.add(egui::Slider::new(&mut l.white, l.black.saturating_add(1)..=255).text("White"));
    ui.add(egui::Slider::new(&mut l.output_black, 0..=255).text("Output low"));
    ui.add(egui::Slider::new(&mut l.output_white, 0..=255).text("Output high"));
}

fn histogram(ui: &mut egui::Ui, output: Option<&PixelBuffer>, channel: usize) {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 60.), Sense::hover());
    response.on_hover_text("Canvas output histogram");
    draw_histogram(ui.painter(), rect, output, channel);
}

// Bound the sample count on large photos. Transparent pixels don't contribute.
fn draw_histogram(
    painter: &egui::Painter,
    rect: Rect,
    output: Option<&PixelBuffer>,
    channel: usize,
) {
    painter.rect_filled(rect, 4., Color32::from_gray(18));
    let Some(buf) = output else { return };
    let mut bins = [0u32; 128];
    let stride = buf.pixel_count().div_ceil(32768).max(1);
    for p in buf.as_raw().as_chunks::<4>().0.iter().step_by(stride) {
        let value = if channel == 0 {
            (54 * p[0] as usize + 183 * p[1] as usize + 19 * p[2] as usize) / 256
        } else {
            p[channel - 1] as usize
        };
        bins[value / 2] += p[3] as u32;
    }
    let high = (*bins.iter().max().unwrap()).max(1) as f32;
    let width = rect.width() / 128.;
    for (i, count) in bins.into_iter().enumerate() {
        let x = rect.left() + width * (i as f32 + 0.5);
        let y = rect.bottom() - rect.height() * (count as f32 / high).sqrt();
        painter.vline(
            x,
            y..=rect.bottom(),
            Stroke::new(width, Color32::from_rgb(70, 74, 91)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layer_ui::Action;
    use oxylayer_core::Rgba8;
    use oxylayer_io::Project;

    #[test]
    fn compare_is_preview_only_and_bypasses_one_target() {
        let mut app = OxyLayerApp::new(None);
        let mut project = Project::from_image("Color", PixelBuffer::filled(1, 1, Rgba8::RED));
        project.document.layers[0].adjustments.invert = true;
        project
            .effects
            .stack
            .push(Effect::new(Filter::Levels(Levels {
                output_white: 100,
                ..Default::default()
            })));
        app.replace_project(project.clone(), None);
        let ctx = egui::Context::default();
        ctx.run_ui(Default::default(), |ui| {
            for (compare, canvas, expected) in [
                (true, false, Rgba8::new(100, 0, 0, 255)),
                (true, true, Rgba8::new(0, 255, 255, 255)),
                (false, false, Rgba8::new(0, 100, 100, 255)),
            ] {
                app.enhance.comparing = compare;
                app.enhance.canvas = canvas;
                app.update_texture(ui.ctx());
                assert_eq!(
                    app.rendered.as_ref().unwrap().get_pixel(0, 0),
                    Some(expected)
                );
            }
        })
        .textures_delta
        .clear();
        assert_eq!(app.snapshot(), project);
        assert!(!app.has_unsaved_changes());
        assert!(!app.history.can_undo());
    }

    #[test]
    fn a_continuous_adjustment_undoes_once_and_duplicates_are_independent() {
        let mut app = OxyLayerApp::new(None);
        let project = Project::from_image("Test", PixelBuffer::filled(1, 1, Rgba8::RED));
        app.replace_project(project.clone(), None);
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::PointerButton {
            pos: Pos2::ZERO,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        });
        ctx.run_ui(input, |ui| {
            for value in [0.4, 0.8] {
                let before = app.snapshot();
                app.document.layers[0].adjustments.exposure = value;
                app.record_control(&before, ui.ctx());
                app.document_changed();
            }
        })
        .textures_delta
        .clear();
        app.editing_control = false;
        assert!(app.has_unsaved_changes());
        app.travel_history(false);
        assert_eq!(app.snapshot(), project);
        assert!(!app.has_unsaved_changes());
        app.travel_history(true);
        assert_eq!(app.document.layers[0].adjustments.exposure, 0.8);
        app.document.layers[0]
            .effects
            .push(Effect::new(Filter::Sharpen { amount: 1. }));
        app.layer_action(app.document.layers[0].id, Action::Duplicate);
        assert_eq!(
            app.document.layers[1].effects,
            app.document.layers[0].effects
        );
        app.document.layers[1].effects.clear();
        assert_eq!(app.document.layers[0].effects.len(), 1);
    }
}
