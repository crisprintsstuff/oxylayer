mod appearance;
mod combine;
mod fill_layer;
mod fonts;
mod nodes;
pub(crate) mod pen;
mod type_tool;
use crate::{arrange, ActiveTool, OxyLayerApp};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use glam::Vec2;
use oxylayer_core::{Layer, LayerId, LayerKind, Rgba8};
use oxylayer_vector::{
    Alignment, Font, Gradient, Outline, Shadow, ShapeData, Style, TextData, VectorShape,
};

#[derive(Default, Clone, Copy, PartialEq)]
enum Primitive {
    #[default]
    Rectangle,
    Ellipse,
    Star,
}

impl Primitive {
    fn layer(self, size: Vec2) -> Layer {
        let (w, h) = (size.x as f64, size.y as f64);
        let (name, shape) = match self {
            Self::Rectangle => (
                "Rectangle",
                VectorShape::Rectangle {
                    width: w,
                    height: h,
                    corner_radius: 0.,
                },
            ),
            Self::Ellipse => (
                "Ellipse",
                VectorShape::Ellipse {
                    rx: w / 2.,
                    ry: h / 2.,
                },
            ),
            Self::Star => (
                "Star",
                VectorShape::Star {
                    points: 5,
                    inner_radius: w.min(h) * 0.23,
                    outer_radius: w.min(h) * 0.5,
                },
            ),
        };
        Layer::new_shape(
            name,
            ShapeData {
                shape,
                color: Rgba8::new(255, 82, 110, 255),
                style: Default::default(),
            },
        )
    }
}

#[derive(Default)]
pub(super) struct Design {
    primitive: Primitive,
    pub(crate) pen: pen::Pen,
    anchor: Option<(LayerId, usize)>,
    node: Option<nodes::Drag>,
    start: Option<Pos2>,
    focus: Option<LayerId>,
    typing: Option<LayerId>,
    type_tool: type_tool::TypeTool,
    appearance: appearance::Editor,
}

impl Design {
    pub(super) fn cancel(&mut self) {
        self.start = None;
        self.anchor = None;
        self.pen = Default::default();
        self.node = None;
        self.type_tool.reset();
        self.appearance.reset();
        self.focus = None;
        self.typing = None;
    }
}

pub(super) fn editor(layer: &Layer) -> Option<ActiveTool> {
    match layer.kind {
        LayerKind::Text(_) => Some(ActiveTool::Text),
        LayerKind::Shape(_) => Some(ActiveTool::Shape),
        LayerKind::Fill(_) => Some(ActiveTool::FillLayer),
        _ => None,
    }
}

impl OxyLayerApp {
    pub(super) fn edit_design(&mut self, id: LayerId) {
        if let Some(tool) = self.document.find_layer(id).and_then(editor) {
            self.document.select_only(Some(id));
            self.reveal_layer(id);
            self.choose_tool(tool);
            if tool == ActiveTool::FillLayer {
                self.design.appearance.show_handles(id);
            } else if tool == ActiveTool::Text {
                self.design.focus = Some(id);
            } else if let Some(Layer {
                kind: LayerKind::Shape(s),
                ..
            }) = self.document.selected_layer()
            {
                self.design.primitive = match s.shape {
                    VectorShape::Star { .. } => Primitive::Star,
                    VectorShape::Ellipse { .. } | VectorShape::Circle { .. } => Primitive::Ellipse,
                    VectorShape::Rectangle { .. } | VectorShape::Path(_) => Primitive::Rectangle,
                };
            }
        }
    }

    fn insert_design(&mut self, mut layer: Layer, center: Vec2) {
        self.checkpoint(if matches!(layer.kind, LayerKind::Text(_)) {
            "Add text"
        } else {
            "Add shape"
        });
        layer.transform.translation = (center - layer.size().unwrap() * 0.5).round();
        let id = layer.id;
        self.document.insert_above_selection(layer);
        self.edit_design(id);
        self.document_changed();
    }

    fn add_text(&mut self, center: Vec2) {
        let size = (self.document.width.min(self.document.height) as f32 * 0.12)
            .clamp(8., 200.)
            .round();
        let mut layer = Layer::new_text("Text", "Text", size);
        if let LayerKind::Text(t) = &mut layer.kind {
            t.alignment = Alignment::Center;
            if self
                .rendered
                .as_ref()
                .and_then(|b| b.get_pixel(center.x as u32, center.y as u32))
                .is_some_and(|c| c.a > 100 && c.to_f32().luminance() > 0.55)
            {
                t.color = Rgba8::new(28, 29, 34, 255);
            }
        }
        self.insert_design(layer, center);
    }

    pub(super) fn design_canvas(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
    ) {
        if self.active_tool == ActiveTool::Pen {
            self.pen_canvas(response, painter, canvas);
            return;
        }
        if !matches!(
            self.active_tool,
            ActiveTool::Text | ActiveTool::Shape | ActiveTool::FillLayer
        ) {
            return;
        }
        if response.hovered() {
            response.ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let (origin, pos, pan, escape, shift) = response.ctx.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.key_down(egui::Key::Space),
                i.key_pressed(egui::Key::Escape),
                i.modifiers.shift,
            )
        });
        if pan || escape {
            self.design.start = None;
            self.design.node = None;
            self.design.type_tool.cancel_drag();
            if escape {
                self.design.appearance.reset();
            }
            return;
        }
        if self.gradient_canvas(response, painter, canvas)
            || self.active_tool == ActiveTool::FillLayer
        {
            return;
        }
        if self.active_tool == ActiveTool::Text && self.text_overlay(response, painter, canvas) {
            return;
        }
        if self.active_tool == ActiveTool::Shape && self.path_handles(response, painter, canvas) {
            return;
        }
        let view = self.projection(canvas);
        let origin = origin.map(|p| view.flat(p));
        let pos = pos.map(|p| view.flat(p));
        let zoom = self.zoom;
        let world = |pos: Pos2| Vec2::new(pos.x - canvas.left(), pos.y - canvas.top()) / zoom;
        if response.clicked_by(egui::PointerButton::Primary) {
            if let Some(point) = pos.filter(|p| canvas.contains(*p)).map(world) {
                if let Some(id) = arrange::hit(&self.document, point).filter(|id| {
                    self.document.find_layer(*id).and_then(editor) == Some(self.active_tool)
                }) {
                    self.edit_design(id);
                    if self.active_tool == ActiveTool::Text {
                        self.text_overlay(response, painter, canvas);
                    }
                } else if self.active_tool == ActiveTool::Text {
                    self.add_text(point);
                } else {
                    self.insert_design(self.design.primitive.layer(self.default_size()), point);
                }
            }
        }
        if self.active_tool != ActiveTool::Shape {
            return;
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.design.start = origin.filter(|p| canvas.contains(*p));
        }
        if let (Some(start), Some(end)) = (self.design.start, pos) {
            let mut delta = end - start;
            if shift || self.design.primitive == Primitive::Star {
                delta = egui::vec2(delta.x.signum(), delta.y.signum())
                    * delta.x.abs().max(delta.y.abs());
            }
            let rect = Rect::from_two_pos(start, start + delta);
            let stroke = Stroke::new(1.5, Color32::LIGHT_BLUE);
            match self.design.primitive {
                Primitive::Rectangle => {
                    painter.add(egui::Shape::closed_line(
                        view.corners(rect).to_vec(),
                        stroke,
                    ));
                }
                Primitive::Ellipse => {
                    let points = (0..80)
                        .map(|i| {
                            view.turn(
                                rect.center()
                                    + egui::Vec2::angled(i as f32 * std::f32::consts::TAU / 80.)
                                        * rect.size()
                                        * 0.5,
                            )
                        })
                        .collect();
                    painter.add(egui::Shape::closed_line(points, stroke));
                }
                Primitive::Star => {
                    let vertices = (0..10)
                        .map(|i| {
                            let a =
                                i as f32 * std::f32::consts::PI / 5. - std::f32::consts::FRAC_PI_2;
                            rect.center()
                                + egui::Vec2::angled(a)
                                    * rect.width()
                                    * if i % 2 == 0 { 0.5 } else { 0.23 }
                        })
                        .map(|p| view.turn(p))
                        .collect();
                    painter.add(egui::Shape::closed_line(vertices, stroke));
                }
            }
            if !response.ctx.input(|i| i.pointer.primary_down()) {
                self.design.start = None;
                let size = (world(rect.max) - world(rect.min))
                    .round()
                    .clamp(Vec2::ONE, Vec2::splat(16384.));
                self.insert_design(self.design.primitive.layer(size), world(rect.center()));
            }
        }
    }

    fn default_size(&self) -> Vec2 {
        let side = (self.document.width.min(self.document.height) as f32 * 0.4)
            .max(1.)
            .round();
        Vec2::splat(side)
    }

    pub(super) fn design_controls(&mut self, ui: &mut egui::Ui) {
        let center = Vec2::new(self.document.width as f32, self.document.height as f32) * 0.5;
        if self.active_tool == ActiveTool::Text {
            if ui.button("+ Add text").clicked() {
                self.add_text(center);
            }
            ui.weak("Click to type. Drag to select or resize the box.");
        } else {
            ui.horizontal(|ui| {
                for (kind, label) in [
                    (Primitive::Rectangle, "Rectangle"),
                    (Primitive::Ellipse, "Ellipse"),
                    (Primitive::Star, "Star"),
                ] {
                    ui.selectable_value(&mut self.design.primitive, kind, label);
                }
            });
            if ui.button("+ Add shape").clicked() {
                self.insert_design(self.design.primitive.layer(self.default_size()), center);
            }
            ui.weak("Drag to draw. Hold Shift for equal sides.");
        }
        if self.active_tool == ActiveTool::Shape {
            if let Some(id) = self
                .document
                .selected_layer()
                .filter(|l| matches!(l.kind, LayerKind::Shape(_)) && self.document.unlocked(l.id))
                .map(|l| l.id)
            {
                if ui.button("Type on path").clicked() {
                    self.attach_text(id);
                    return;
                }
            }
            self.node_controls(ui);
        }
        let Some(layer) = self
            .document
            .selected_layer()
            .filter(|l| editor(l) == Some(self.active_tool))
        else {
            return;
        };
        ui.separator();
        if !self.document.unlocked(layer.id) {
            ui.weak("Unlock this layer to edit it.");
            return;
        }
        if !layer.visible {
            ui.weak("This layer is hidden.");
        }
        let mut edited = layer.clone();
        let mut typing = false;
        ui.push_id(layer.id, |ui| match &mut edited.kind {
            LayerKind::Text(t) => {
                let old = t.text.clone();
                let focus = self.design.focus.take() == Some(layer.id);
                typing = text_controls(
                    ui,
                    t,
                    focus,
                    &mut self.design.type_tool,
                    &mut self.favorite_fonts,
                );
                if edited.name == title(&old) {
                    edited.name = title(&t.text);
                }
                self.design.appearance.controls(
                    ui,
                    layer.id,
                    &mut t.color,
                    &mut t.style,
                    &mut self.colors,
                );
            }
            LayerKind::Shape(s) => {
                geometry(ui, &mut s.shape);
                self.design.appearance.controls(
                    ui,
                    layer.id,
                    &mut s.color,
                    &mut s.style,
                    &mut self.colors,
                );
            }
            _ => {}
        });
        if !typing {
            self.design.typing = None;
        }
        if &edited != layer {
            // Preserve the layer center while typesetting or expanding a shadow.
            if matches!(&edited.kind,LayerKind::Text(t) if t.box_width.is_some() && t.baseline.is_none())
            {
                type_tool::anchor_frame(layer, &mut edited);
            } else {
                preserve_center(&mut edited, layer.size().unwrap());
            }
            // The text field handles character-level undo while focused.
            // Keep one document checkpoint per uninterrupted typing session.
            if !typing || self.design.typing != Some(edited.id) {
                self.record_control(&self.snapshot(), ui.ctx());
                self.design.typing = typing.then_some(edited.id);
            }
            self.thumbnails.remove(&edited.id);
            *self.document.selected_layer_mut().unwrap() = edited;
            self.document_changed();
        }
        ui.separator();
        if self.active_tool == ActiveTool::Text {
            self.type_actions(ui);
        }
        if ui.button("Arrange layer  (V)").clicked() {
            self.choose_tool(ActiveTool::Arrange);
        }
        if self.active_tool == ActiveTool::Text {
            ui.collapsing("Font licenses", |ui| {
                ui.strong("Ubuntu Light");
                ui.label(include_str!("../../../docs/licenses/Ubuntu.txt"));
                ui.strong("Hack Regular");
                ui.label(include_str!("../../../docs/licenses/Hack.txt"));
            });
        }
    }
}

fn title(text: &str) -> String {
    let first = text.trim().lines().next().unwrap_or("Text");
    first.chars().take(36).collect()
}

fn text_controls(
    ui: &mut egui::Ui,
    t: &mut TextData,
    focus: bool,
    tool: &mut type_tool::TypeTool,
    favorites: &mut Vec<String>,
) -> bool {
    let id = ui.make_persistent_id("editor");
    if let Some(range) = tool.pending {
        let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        state.cursor.set_char_range(Some(range));
        state.store(ui.ctx(), id);
    }
    let mut output = egui::TextEdit::multiline(&mut t.text)
        .id(id)
        .char_limit(4096)
        .desired_rows(2)
        .desired_width(f32::INFINITY)
        .hint_text("Type here")
        .show(ui);
    let requested = tool
        .pending
        .take()
        .or_else(|| focus.then(|| egui::text::CCursorRange::select_all_str(&t.text)));
    if let Some(range) = requested {
        output.response.request_focus();
        output.state.cursor.set_char_range(Some(range));
        output.state.store(ui.ctx(), id);
    }
    if output.response.clicked() || output.response.dragged() {
        tool.canvas_focus = false;
    }
    if focus {
        tool.canvas_focus = true;
    }
    tool.range = requested.or(output.cursor_range.filter(|_| output.response.has_focus()));
    tool.browser.show(ui, t, favorites);
    ui.horizontal(|ui| {
        ui.label("Align");
        for (align, name) in [
            (Alignment::Left, "Left"),
            (Alignment::Center, "Center"),
            (Alignment::Right, "Right"),
        ] {
            ui.selectable_value(&mut t.alignment, align, name);
        }
    });
    ui.add(
        egui::Slider::new(&mut t.font_size, 1.0..=2048.)
            .logarithmic(true)
            .suffix(" px")
            .text("Size"),
    );
    ui.add(
        egui::Slider::new(&mut t.letter_spacing, -20.0..=100.)
            .suffix(" px")
            .text("Tracking"),
    );
    ui.add(egui::Slider::new(&mut t.line_height, 0.5..=5.).text("Line height"));
    ui.horizontal(|ui| {
        ui.checkbox(&mut t.kerning, "Kerning");
        ui.label("Baseline");
        ui.add(
            egui::DragValue::new(&mut t.baseline_shift)
                .range(-2048.0..=2048.)
                .suffix(" px"),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Paragraph gap");
        ui.add(
            egui::DragValue::new(&mut t.paragraph_spacing)
                .range(0.0..=2048.)
                .suffix(" px"),
        );
    });
    if t.baseline.is_some() {
        ui.horizontal(|ui| {
            ui.label("Offset");
            ui.add(
                egui::DragValue::new(&mut t.path_offset)
                    .range(-16384.0..=16384.)
                    .suffix(" px"),
            );
            ui.checkbox(&mut t.reverse_path, "Reverse");
            if ui.button("Detach").clicked() {
                t.baseline = None;
                tool.edit_curve = false;
            }
        });
    } else {
        ui.horizontal(|ui| {
            let mut wrap = t.box_width.is_some();
            if ui.checkbox(&mut wrap, "Wrap text").changed() {
                t.box_width = wrap.then(|| t.drawing().size.x.clamp(1., 16384.));
            }
            if let Some(width) = &mut t.box_width {
                ui.label("Width");
                ui.add(
                    egui::DragValue::new(width)
                        .range(1.0..=16384.)
                        .suffix(" px"),
                );
            }
        });
    }
    output.response.has_focus()
}

fn geometry(ui: &mut egui::Ui, s: &mut VectorShape) {
    let dimension = |ui: &mut egui::Ui, label: &str, v: &mut f64| {
        ui.label(label);
        ui.add(egui::DragValue::new(v).range(1.0..=16384.).suffix(" px"));
    };
    match s {
        VectorShape::Path(data) => {
            ui.strong(format!("Bézier path · {} commands", data.commands.len()));
            ui.weak("Drag squares to move anchors and circles to bend curves.");
            ui.checkbox(&mut data.even_odd, "Even-odd fill");
        }
        VectorShape::Rectangle {
            width,
            height,
            corner_radius,
        } => {
            ui.horizontal(|ui| {
                dimension(ui, "W", width);
                dimension(ui, "H", height);
            });
            ui.add(egui::Slider::new(corner_radius, 0.0..=width.min(*height) / 2.).text("Corners"));
        }
        VectorShape::Circle { radius } => {
            ui.horizontal(|ui| dimension(ui, "Radius", radius));
        }
        VectorShape::Ellipse { rx, ry } => {
            let (mut w, mut h) = (*rx * 2., *ry * 2.);
            ui.horizontal(|ui| {
                dimension(ui, "W", &mut w);
                dimension(ui, "H", &mut h);
            });
            *rx = w / 2.;
            *ry = h / 2.;
        }
        VectorShape::Star {
            points,
            inner_radius,
            outer_radius,
        } => {
            let old_radius = *outer_radius;
            let mut ratio = *inner_radius / *outer_radius;
            ui.horizontal(|ui| dimension(ui, "Radius", outer_radius));
            ui.add(egui::Slider::new(points, 3..=32).text("Points"));
            if ui
                .add(egui::Slider::new(&mut ratio, 0.05..=1.).text("Inner ratio"))
                .changed()
                || *outer_radius != old_radius
            {
                *inner_radius = ratio * *outer_radius;
            }
        }
    }
}

fn swatch(ui: &mut egui::Ui, c: &mut Rgba8) {
    let mut bytes = c.to_array();
    if ui
        .color_edit_button_srgba_unmultiplied(&mut bytes)
        .changed()
    {
        *c = Rgba8::from_array(bytes);
    }
}

fn toggle<T>(ui: &mut egui::Ui, label: &str, value: &mut Option<T>, default: T) {
    let mut active = value.is_some();
    if ui.checkbox(&mut active, label).changed() {
        *value = active.then_some(default);
    }
}

// Content edits can change the drawing's local dimensions. With a custom
// pivot, even a symmetric change in padding shifts the transformed center.
fn preserve_center(layer: &mut Layer, previous: Vec2) {
    let size = layer.size().unwrap();
    let t = &mut layer.transform;
    let delta = previous - size;
    t.translation += delta * t.pivot
        + t.to_affine2(size.x, size.y)
            .transform_vector2(delta * (Vec2::splat(0.5) - t.pivot));
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxylayer_core::PixelBuffer;
    use oxylayer_io::Project;

    #[test]
    fn editing_text_keeps_its_transformed_center_with_a_custom_pivot() {
        let mut layer = Layer::new_text("Name", "ALPINE", 20.);
        layer.transform.rotation = 0.56;
        layer.transform.shear = 0.5;
        layer.transform.pivot = Vec2::new(0., 0.25);
        layer.transform.scale = Vec2::new(-1.25, 1.4);
        let previous = layer.size().unwrap();
        let center = arrange::bounds(layer.transform, previous)[1];
        if let LayerKind::Text(text) = &mut layer.kind {
            text.text = "ALPINE LAKE".into();
        }
        preserve_center(&mut layer, previous);
        let revised = arrange::bounds(layer.transform, layer.size().unwrap())[1];
        assert!(revised.abs_diff_eq(center, 0.0001));
    }

    #[test]
    fn insertion_hit_testing_and_history_use_editable_layers() {
        let mut app = OxyLayerApp::new(None);
        app.replace_project(
            Project::from_image("Poster", PixelBuffer::new(120, 120)),
            None,
        );
        let center = Vec2::splat(60.);
        app.insert_design(Primitive::Ellipse.layer(Vec2::splat(64.)), center);
        let shape = app.document.selected_layer_id.unwrap();
        assert_eq!(arrange::hit(&app.document, center), Some(shape));
        assert_eq!(arrange::hit(&app.document, Vec2::splat(29.)), None);
        app.add_text(center);
        let text = app.document.selected_layer_id.unwrap();
        assert_eq!(arrange::hit(&app.document, center), Some(text));
        app.layer_action(text, crate::layer_ui::Action::Lock);
        assert_eq!(arrange::hit(&app.document, center), Some(shape));
        app.travel_history(false);
        app.travel_history(false);
        assert_eq!(app.document.selected_layer_id, Some(shape));
        app.travel_history(false);
        assert!(!app.has_unsaved_changes());
        app.travel_history(true);
        app.travel_history(true);
        assert!(matches!(
            app.document.selected_layer().unwrap().kind,
            LayerKind::Text(_)
        ));
    }

    #[test]
    fn rotated_and_flipped_shapes_keep_their_center_in_previews() {
        let mut project = Project::from_image("Star", PixelBuffer::new(200, 200));
        let mut layer = Primitive::Star.layer(Vec2::splat(40.));
        layer.transform.translation = Vec2::new(60., 100.);
        layer.transform.rotation = 1.25;
        layer.transform.scale = Vec2::new(-2., 2.);
        layer.adjustments.invert = true;
        project.document.add_layer(layer);
        let pixel = Rgba8::new(0, 173, 145, 255);
        assert_eq!(project.document.composite().get_pixel(80, 120), Some(pixel));
        assert_eq!(
            project
                .effects
                .render_preview(&project.document, 50)
                .get_pixel(20, 30),
            Some(pixel)
        );
    }

    #[test]
    fn typing_session_has_one_document_undo_and_restores_center() {
        let mut app = OxyLayerApp::new(None);
        app.replace_project(
            Project::from_image("Text", PixelBuffer::new(120, 120)),
            None,
        );
        app.add_text(Vec2::splat(60.));
        let before = app.snapshot();
        let ctx = egui::Context::default();
        for chunk in ["", "Al", "pine"] {
            let mut input = egui::RawInput::default();
            if !chunk.is_empty() {
                input.events.push(egui::Event::Text(chunk.into()));
            }
            ctx.run_ui(input, |ui| app.design_controls(ui))
                .textures_delta
                .clear();
        }
        let edited = app.snapshot();
        let layer = edited.document.selected_layer().unwrap();
        assert_eq!(layer.name, "Alpine");
        let center = |l: &Layer| l.transform.translation + l.size().unwrap() * 0.5;
        assert_eq!(
            center(layer),
            center(before.document.selected_layer().unwrap())
        );
        app.travel_history(false);
        assert_eq!(app.snapshot(), before);
        app.travel_history(true);
        assert_eq!(app.snapshot(), edited);
    }
}
