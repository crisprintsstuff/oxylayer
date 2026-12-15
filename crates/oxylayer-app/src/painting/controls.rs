use super::*;
use egui::{pos2, vec2, Color32, Painter, Stroke, Ui};
use oxylayer_brush::{StrokeOptions, Symmetry};

impl OxyLayerApp {
    pub(crate) fn paint_modes(&mut self, ui: &mut Ui) {
        let image = self.select.editing.is_none();
        let locked = image && self.document.selected_layer().is_some_and(|l| l.lock_alpha);
        ui.horizontal(|ui| {
            if image && self.active_tool == ActiveTool::Brush {
                let mode = &mut self.stroke_options.blend_mode;
                egui::ComboBox::from_id_salt("brush blend")
                    .width(109.)
                    .selected_text(mode.display_name())
                    .show_ui(ui, |ui| {
                        for m in BlendMode::ALL
                            .into_iter()
                            .filter(|m| *m != BlendMode::Dissolve)
                        {
                            ui.selectable_value(mode, m, m.display_name());
                        }
                    })
                    .response
                    .on_hover_text("Brush blend mode on image pixels");
            }
            ui.label("Symmetry");
            let choices = [
                ("Off", Symmetry::default()),
                (
                    "Vertical",
                    Symmetry {
                        vertical: true,
                        horizontal: false,
                    },
                ),
                (
                    "Horizontal",
                    Symmetry {
                        vertical: false,
                        horizontal: true,
                    },
                ),
                (
                    "Both",
                    Symmetry {
                        vertical: true,
                        horizontal: true,
                    },
                ),
            ];
            let index = self.symmetry.vertical as usize + 2 * self.symmetry.horizontal as usize;
            egui::ComboBox::from_id_salt("symmetry")
                .width(87.)
                .selected_text(choices[index].0)
                .show_ui(ui, |ui| {
                    for (name, symmetry) in choices {
                        ui.selectable_value(&mut self.symmetry, symmetry, name);
                    }
                })
                .response
                .on_hover_text("Mirror brush and eraser marks across the canvas center");
        });
        if locked {
            ui.weak(if self.active_tool == ActiveTool::Eraser {
                "Unlock transparency in Layers to erase."
            } else {
                "Transparency locked in Layers"
            });
        }
    }

    pub(crate) fn symmetry_guides(&self, painter: &Painter, canvas: Rect) {
        if !matches!(self.active_tool, ActiveTool::Brush | ActiveTool::Eraser) {
            return;
        }
        let view = self.projection(canvas);
        let guide = |points: [Pos2; 2]| {
            let segment = points.map(|p| view.turn(p));
            painter.line_segment(segment, Stroke::new(2., Color32::from_black_alpha(90)));
            painter.line_segment(segment, Stroke::new(1., Color32::from_rgb(117, 206, 234)));
        };
        if self.symmetry.vertical {
            guide([canvas.center_top(), canvas.center_bottom()]);
        }
        if self.symmetry.horizontal {
            guide([canvas.left_center(), canvas.right_center()]);
        }
    }

    pub(crate) fn tip_outlines(
        &self,
        response: &egui::Response,
        painter: &Painter,
        canvas: Rect,
        pos: Pos2,
        points: Vec<Pos2>,
    ) {
        let view = self.projection(canvas);
        let pos = view.flat(pos);
        let brush = self.active_tool != ActiveTool::Retouch;
        let start = if brush && self.painting.is_none() && response.ctx.input(|i| i.modifiers.shift)
        {
            self.line_origin()
                .map(|p| canvas.min + vec2(p.x, p.y) * self.zoom)
        } else {
            None
        };
        let draw = |scale: Vec2| {
            let project = |p: Pos2| {
                view.turn(canvas.center() + (p - canvas.center()) * vec2(scale.x, scale.y))
            };
            if let Some(a) = start {
                let path = [project(a), project(pos)];
                painter.line_segment(path, Stroke::new(2., Color32::from_black_alpha(160)));
                painter.line_segment(path, Stroke::new(1., Color32::WHITE));
            }
            let outline: Vec<_> = points.iter().copied().map(project).collect();
            painter.add(egui::Shape::line(
                outline.clone(),
                Stroke::new(3., Color32::BLACK),
            ));
            painter.add(egui::Shape::line(outline, Stroke::new(1., Color32::WHITE)));
        };
        draw(Vec2::ONE);
        if brush {
            for scale in self.symmetry.reflections() {
                draw(scale);
            }
        }
    }
}

pub(crate) fn pressure_curve(ui: &mut Ui, opts: &mut StrokeOptions) {
    ui.horizontal(|ui| {
        ui.label("Response");
        for (name, mid) in [("Soft", 75), ("Linear", 50), ("Firm", 25)] {
            ui.selectable_value(&mut opts.pressure_midpoint, mid, name);
        }
    });
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 74.),
        egui::Sense::click_and_drag(),
    );
    let area = rect.shrink(6.);
    if let Some(pos) = response.interact_pointer_pos() {
        let mid = ((area.bottom() - pos.y) / area.height() * 100.).round() as u8;
        opts.pressure_midpoint = mid.clamp(10, 90);
    }
    let plot = |x: f32, y: f32| {
        pos2(
            area.left() + area.width() * x,
            area.bottom() - area.height() * y,
        )
    };
    let p = ui.painter();
    p.rect_filled(rect, 5., Color32::from_gray(20));
    for t in [0.25, 0.5, 0.75] {
        for line in [[plot(0., t), plot(1., t)], [plot(t, 0.), plot(t, 1.)]] {
            p.line_segment(line, Stroke::new(1., Color32::from_gray(46)));
        }
    }
    p.line_segment(
        [area.left_bottom(), area.right_top()],
        Stroke::new(1., Color32::from_gray(90)),
    );
    let curve = (0..=100)
        .map(|i| {
            let x = i as f32 / 100.;
            plot(x, opts.pressure(Some(x)))
        })
        .collect();
    let accent = Color32::from_rgb(255, 104, 137);
    p.add(egui::Shape::line(curve, Stroke::new(2., accent)));
    p.circle_filled(plot(0.5, opts.pressure(Some(0.5))), 4., Color32::WHITE);
    response
        .on_hover_cursor(egui::CursorIcon::ResizeVertical)
        .on_hover_text("Drag up for a lighter touch or down for a firmer touch");
    ui.add(
        egui::Slider::new(&mut opts.pressure_midpoint, 10..=90)
            .suffix("%")
            .text("At half pressure"),
    );
}
