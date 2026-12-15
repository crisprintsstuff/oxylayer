//! Editor chrome shared by all documents. Layout preferences never enter a project.
use crate::{ActiveTool, OxyLayerApp};
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Sense, Stroke};

pub const DEFAULT_WIDTHS: [f32; 2] = [300., 320.];

pub(super) fn widths(requested: [f32; 2], width: f32) -> [f32; 2] {
    // Leave at least 150 points between the panels on a 900pt window.
    let extra = ((width - 900.) * 0.35).clamp(0., 160.);
    std::array::from_fn(|i| requested[i].clamp(DEFAULT_WIDTHS[i], DEFAULT_WIDTHS[i] + extra))
}

pub(super) fn resize(
    ui: &mut egui::Ui,
    rect: Rect,
    side: usize,
    widths: &mut [f32; 2],
    window: f32,
) {
    let x = if side == 0 { rect.right() } else { rect.left() };
    let center = pos2(x, rect.center().y);
    let response = ui
        .interact(
            Rect::from_center_size(center, vec2(12., rect.height() - 26.)),
            ui.scope_id().with(("panel width", side)),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .on_hover_text("Drag to resize · Double-click to reset");
    if response.double_clicked() {
        widths[side] = DEFAULT_WIDTHS[side];
    } else if response.dragged() {
        let delta = response.drag_delta().x * if side == 0 { 1. } else { -1. };
        let mut next = self::widths(*widths, window);
        next[side] += delta;
        widths[side] = self::widths(next, window)[side];
    }
    let color = if response.hovered() || response.dragged() {
        Color32::from_rgb(255, 107, 142)
    } else {
        Color32::from_gray(82)
    };
    ui.painter()
        .rect_filled(Rect::from_center_size(center, vec2(3., 32.)), 2., color);
}

const TOOLS: [(ActiveTool, &str); 14] = [
    (ActiveTool::Arrange, "Arrange  ·  V"),
    (
        ActiveTool::Select,
        "Select  ·  M   Lasso  ·  L   Wand  ·  W   Quick Mask  ·  Q",
    ),
    (ActiveTool::Crop, "Crop  ·  C"),
    (ActiveTool::Text, "Text  ·  T"),
    (ActiveTool::Shape, "Shape  ·  U"),
    (ActiveTool::Pen, "Pen  ·  P"),
    (ActiveTool::Brush, "Brush  ·  B"),
    (ActiveTool::Eraser, "Eraser  ·  E"),
    (
        ActiveTool::Retouch,
        "Repair  ·  J   Heal  ·  H   Clone  ·  S",
    ),
    (ActiveTool::Fill, "Fill  ·  F"),
    (ActiveTool::Gradient, "Gradient  ·  G"),
    (ActiveTool::Eyedropper, "Eyedropper  ·  I"),
    (ActiveTool::Effects, "Effects"),
    (ActiveTool::ColorGrading, "Color Adjustments"),
];

// A common 20-point grid keeps the tools independent of system emoji fonts.
fn icon(p: &egui::Painter, tool: ActiveTool, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.65, color);
    let at = |x: f32, y: f32| center + vec2(x, y);
    let line = |points: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    match tool {
        ActiveTool::Arrange | ActiveTool::Mask => {
            line(&[
                (-7., -8.),
                (8., -1.),
                (2., 1.),
                (6., 7.),
                (3., 9.),
                (-1., 3.),
                (-5., 7.),
                (-7., -8.),
            ]);
        }
        ActiveTool::Select => {
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    line(&[(4. * x, 7. * y), (8. * x, 7. * y), (8. * x, 3. * y)]);
                }
                line(&[(-2., 7. * x), (2., 7. * x)]);
                line(&[(8. * x, -1.), (8. * x, 1.)]);
            }
        }
        ActiveTool::Crop => {
            line(&[(-5., -9.), (-5., 5.), (9., 5.)]);
            line(&[(-9., -5.), (5., -5.), (5., 9.)]);
        }
        ActiveTool::Text => {
            line(&[(-7., -4.), (-7., -7.), (7., -7.), (7., -4.)]);
            line(&[(0., -7.), (0., 7.)]);
            line(&[(-4., 7.), (4., 7.)]);
        }
        ActiveTool::Shape => {
            p.rect_stroke(
                Rect::from_min_max(at(-8., -8.), at(3., 3.)),
                2.,
                stroke,
                egui::StrokeKind::Inside,
            );
            p.circle_stroke(at(3., 3.), 5.5, stroke);
        }
        ActiveTool::Pen => {
            line(&[
                (-8., 8.),
                (-5., -2.),
                (2., -5.),
                (5., -2.),
                (2., 5.),
                (-8., 8.),
                (-2., 2.),
            ]);
            p.circle_stroke(at(-1., 1.), 1.65, stroke);
            line(&[(2., -8.), (8., -2.)]);
        }
        ActiveTool::Brush => {
            line(&[(-5., 1.), (6., -8.), (8., -6.), (-1., 5.), (-5., 1.)]);
            line(&[(-5., 1.), (-8., 3.), (-8., 8.), (-3., 8.), (-1., 5.)]);
        }
        ActiveTool::Eraser => {
            line(&[
                (-8., 2.),
                (2., -8.),
                (8., -2.),
                (-2., 8.),
                (-3., 8.),
                (-8., 2.),
            ]);
            line(&[(-4., -2.), (2., 4.)]);
            line(&[(-3., 8.), (8., 8.)]);
        }
        ActiveTool::Retouch => {
            line(&[
                (-8., 2.),
                (2., -8.),
                (5., -8.),
                (8., -5.),
                (8., -2.),
                (-2., 8.),
                (-5., 8.),
                (-8., 5.),
                (-8., 2.),
            ]);
            line(&[(-5., -1.), (1., 5.)]);
            line(&[(-1., -5.), (5., 1.)]);
            for d in [-4.5, 4.5] {
                p.circle_filled(at(d, -d), 1., color);
            }
        }
        ActiveTool::Fill | ActiveTool::FillLayer => {
            line(&[(-8., 1.), (-1., -6.), (6., 1.), (-1., 8.), (-8., 1.)]);
            line(&[(-5., -9.), (0., -4.)]);
            line(&[(-7., 1.), (5., 1.)]);
            p.circle_filled(at(7., 6.), 2., color);
        }
        ActiveTool::Gradient => {
            for i in 0..8 {
                p.rect_filled(
                    Rect::from_min_size(at(-8. + i as f32 * 2., -6.), vec2(2., 12.)),
                    0.,
                    color.gamma_multiply((i + 1) as f32 / 8.),
                );
            }
            p.rect_stroke(
                Rect::from_min_max(at(-8., -6.), at(8., 6.)),
                1.,
                stroke,
                egui::StrokeKind::Outside,
            );
        }
        ActiveTool::Eyedropper => {
            line(&[
                (-7., 4.),
                (1., -4.),
                (4., -1.),
                (-4., 7.),
                (-8., 8.),
                (-7., 4.),
            ]);
            line(&[(-1., -6.), (6., 1.)]);
            line(&[(2., -4.), (6., -8.), (8., -6.), (4., -2.)]);
        }
        ActiveTool::Effects => {
            line(&[
                (-2., -6.),
                (0., 0.),
                (6., 2.),
                (0., 4.),
                (-2., 9.),
                (-4., 4.),
                (-9., 2.),
                (-4., 0.),
                (-2., -6.),
            ]);
            line(&[(6., -9.), (6., -3.)]);
            line(&[(3., -6.), (9., -6.)]);
        }
        ActiveTool::ColorGrading => {
            for (y, x) in [(-6., -3.), (0., 4.), (6., -1.)] {
                line(&[(-8., y), (x - 2., y)]);
                line(&[(x + 2., y), (8., y)]);
                p.circle_stroke(at(x, y), 2., stroke);
            }
        }
    }
}

impl OxyLayerApp {
    pub(super) fn tool_strip(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 3.;
        let height = ((ui.available_height() - 3. * 8.) / TOOLS.len() as f32 - 3.).clamp(24., 33.);
        for (i, (tool, name)) in TOOLS.into_iter().enumerate() {
            if matches!(i, 3 | 6 | 12) {
                ui.add_space(2.);
                let (rect, _) = ui.allocate_exact_size(vec2(34., 1.), Sense::hover());
                ui.painter().hline(
                    rect.x_range().shrink(4.),
                    rect.center().y,
                    Stroke::new(1., Color32::from_gray(66)),
                );
                ui.add_space(2.);
            }
            let (r, response) = ui.allocate_exact_size(vec2(36., height), Sense::click());
            let active = self.active_tool == tool;
            if active || response.hovered() {
                let fill = if active {
                    ui.visuals().selection.bg_fill
                } else {
                    Color32::from_gray(62)
                };
                ui.painter().rect_filled(r, 9., fill);
            }
            icon(
                ui.painter(),
                tool,
                r.center(),
                if active {
                    Color32::WHITE
                } else {
                    Color32::from_gray(208)
                },
            );
            response
                .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, name));
            if response
                .on_hover_text(name)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.choose_tool(tool);
                ui.ctx().request_repaint();
            }
        }
    }

    pub(super) fn shortcuts_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_shortcuts {
            return;
        }
        let modal = egui::Modal::new(egui::Id::unique("shortcuts")).show(ctx, |ui| {
            ui.set_width(430.);
            ui.visuals_mut().override_text_color = Some(Color32::from_gray(222));
            ui.horizontal(|ui| {
                ui.heading("Keyboard shortcuts");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Done").clicked() {
                        ui.close();
                    }
                });
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(410.)
                .show(ui, |ui| {
                    let modifier = if cfg!(target_os = "macos") {
                        "Command"
                    } else {
                        "Ctrl"
                    };
                    egui::Grid::new("key reference")
                        .num_columns(2)
                        .spacing([24., 8.])
                        .show(ui, |ui| {
                            for (action, keys) in [
                                ("Arrange / Select / Crop", "V / M / C"),
                                ("Lasso / Wand", "L / W"),
                                ("Enable / disable mask", "Shift-click mask"),
                                ("View mask only", "Alt/Option-click mask"),
                                ("Open / apply Quick Mask", "Q"),
                                ("Add / subtract in Quick Mask", "B / E"),
                                ("Reverse brush for one stroke", "Alt/Option + drag"),
                                ("Text / Shape / Pen", "T / U / P"),
                                ("Brush / Eraser / Eyedropper", "B / E / I"),
                                ("Fill / Gradient", "F / G"),
                                ("Swap / Reset colors", "X / D"),
                                ("Sample while brushing", "Alt/Option-click"),
                                ("Repair / Heal / Clone", "J / H / S"),
                                ("Set retouch source", "Alt or Option + click"),
                                ("Straight brush or eraser line", "Shift-click"),
                                ("Brush size", "[   ]"),
                                ("Image size / Canvas size", "Mod + Alt + I / C"),
                                ("Rulers / Grid / Guides", "Mod + R / ' / ;"),
                                ("Pan / Zoom at pointer", "Space + drag / Scroll"),
                                ("Rotate view", "R + drag"),
                                ("Snap rotation to 15°", "R + Shift + drag"),
                                ("Zoom in / out", "Mod + plus / minus"),
                                ("Fit / 100% zoom", "Mod + 0 / 1"),
                                ("Nudge 1 / 10 px", "Arrows / Shift + arrows"),
                                ("Finish / Cancel", "Enter / Esc"),
                                ("Undo / Redo", "Mod + Z / Mod + Shift + Z"),
                                ("Copy / Cut / Paste", "Mod + C / X / V"),
                                ("Copy Merged", "Mod + Shift + C"),
                                ("Paste in Place", "Mod + Shift + V"),
                                ("Layer via Copy / Duplicate", "Mod + J"),
                                ("Move selected pixels", "V, drag inside selection"),
                                ("Find layer", "Mod + F"),
                                ("Group / Ungroup", "Mod + G / Mod + Shift + G"),
                                ("Select all / Deselect", "Mod + A / Mod + D"),
                                ("Rename layer", "F2"),
                            ] {
                                ui.label(action);
                                ui.strong(keys.replace("Mod", modifier));
                                ui.end_row();
                            }
                            for command in crate::project_ui::COMMANDS {
                                ui.label(command.label());
                                ui.strong(ctx.format_shortcut(&command.shortcut()));
                                ui.end_row();
                            }
                        });
                });
        });
        if modal.should_close() {
            self.show_shortcuts = false;
        }
    }
}

impl ActiveTool {
    pub(super) fn hint(self) -> &'static str {
        match self {
            Self::Mask => "Drag the mask to reposition it  ·  Esc cancels",
            Self::Arrange => "Drag to move  ·  Alt/Option to bypass snapping",
            Self::Crop => "Drag the crop edges  ·  Enter to apply",
            Self::Select => "Drag an outline or use W for the Wand",
            Self::Text => "Click to type  ·  Drag across text to select",
            Self::Shape => "Drag to draw  ·  Shift for equal sides",
            Self::Pen => "Drag for curves  ·  Enter to finish",
            Self::Brush | Self::Eraser => "Shift-click for a straight line  ·  [ and ] resize",
            Self::Retouch => "Repair J  ·  Heal H  ·  Clone S",
            Self::FillLayer => "Edit the fill or press V to arrange the layer",
            Self::Fill => "Click a color to fill matching pixels",
            Self::Gradient => "Drag to apply · Shift to snap · Esc to cancel",
            Self::Eyedropper => "Click to sample · Shift for background",
            Self::Effects | Self::ColorGrading => "Hold to compare in the inspector",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_ui::ViewCommand;

    #[test]
    fn fit_respects_panel_widths_across_window_sizes_and_reset() {
        let mut app = OxyLayerApp::new(None);
        app.panel_widths = [452., 467.];
        for w in [1440., 900., 1050.] {
            let workspace = Rect::from_min_size(Pos2::ZERO, vec2(w, 600.));
            app.apply_canvas_view(workspace, 1.);
            let area = Rect::from_center_size(
                workspace.center() + app.pan,
                egui::Vec2::splat(900. * app.zoom),
            );
            assert!(area.left() > 16. + widths(app.panel_widths, w)[0]);
            assert!(area.right() < app.inspector_rect(workspace).left());
            assert!(area.width() >= 150.);
        }
        app.show_inspector = false;
        app.run_view_command(ViewCommand::ResetLayout);
        assert!(app.show_inspector && app.show_layers_panel);
        assert_eq!(app.panel_widths, DEFAULT_WIDTHS);
        assert!(!app.has_unsaved_changes());
    }

    #[test]
    fn shortcut_reference_does_not_edit_a_document() {
        let mut app = OxyLayerApp::new(None);
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::F1,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        });
        ctx.run_ui(input, |ui| app.editor_shortcuts(ui.ctx()))
            .textures_delta
            .clear();
        assert!(app.show_shortcuts);
        assert!(!app.has_unsaved_changes());
        assert!(!app.history.can_undo());
    }
}
