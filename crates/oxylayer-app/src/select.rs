//! Transient selection gestures and undoable edits to raster pixels and masks.
mod mask;
mod quick;
mod smart;
use crate::{ActiveTool, OxyLayerApp};
use eframe::egui::{self, Color32, Key, PointerButton, Pos2, Rect, Stroke};
use glam::Vec2;
use oxylayer_core::selection::Combine;
use oxylayer_core::{Layer, LayerId, PixelBuffer, Rgba8, Selection};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    #[default]
    Rectangle,
    Ellipse,
    Lasso,
    Wand,
}

#[derive(Default)]
pub(super) struct SelectState {
    pub shape: Shape,
    pub pixels: Option<Selection>,
    pub editing: Option<LayerId>,
    pub mask_view: Option<LayerId>,
    mask_drag: Option<mask::Drag>,
    outline: Vec<Vec2>,
    drag: Vec<Vec2>,
    feather: u32,
    smooth: u32,
    border: u32,
    brush: quick::Brush,
    quick: Option<quick::Session>,
    base: Option<Selection>,
    smart: smart::Options,
    overlay: Option<egui::TextureHandle>,
}

impl SelectState {
    pub(super) fn can_paint(&self, layer: &Layer) -> bool {
        layer.as_raster().is_some() || (self.editing == Some(layer.id) && layer.mask.is_some())
    }
}

pub(super) fn paint_target(
    layer: &mut Layer,
    editing: Option<LayerId>,
) -> Option<&mut PixelBuffer> {
    if editing == Some(layer.id) && layer.mask.is_some() {
        layer.mask.as_mut()
    } else {
        layer.as_raster_mut()
    }
}

fn outline(shape: Shape, drag: &[Vec2]) -> Vec<Vec2> {
    if drag.len() < 2 || shape == Shape::Lasso {
        return drag.to_vec();
    }
    let a = drag[0];
    let b = drag[drag.len() - 1];
    if shape == Shape::Rectangle {
        return vec![a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y)];
    }
    let center = (a + b) * 0.5;
    let radius = (a - b).abs() * 0.5;
    (0..256)
        .map(|i| center + radius * Vec2::from_angle(i as f32 * std::f32::consts::TAU / 256.))
        .collect()
}

impl SelectState {
    pub(crate) fn painting_selection(&self) -> bool {
        self.quick.is_some()
    }

    fn reset_edges(&mut self) {
        self.smart.shift = 0;
        self.feather = 0;
        self.smooth = 0;
        self.border = 0;
    }

    fn refine_edges(&self, selection: &mut Selection) {
        selection.smooth(self.smooth);
        selection.shift_edge(self.smart.shift);
        selection.border(self.border);
        selection.feather(self.feather);
    }

    pub fn deselect(&mut self) {
        self.pixels = None;
        self.outline.clear();
        self.drag.clear();
        self.overlay = None;
        self.base = None;
        self.smart.forget_pick();
    }

    pub fn cancel_drag(&mut self) -> bool {
        let active = !self.drag.is_empty();
        self.drag.clear();
        active
    }

    fn rebuild(&mut self, w: u32, h: u32) {
        if let Some(next) = Selection::from_outline(w, h, &self.outline) {
            self.apply_selection(next, self.smart.drag_mode);
        } else if self.smart.drag_mode == Combine::Replace {
            self.deselect();
        } else {
            self.outline.clear();
        }
    }

    pub fn invert(&mut self) {
        // Inverting before extracting a border would just select a band
        // on the opposite side. Invert the actual coverage instead.
        if self.border > 0 {
            if let Some(mut pixels) = self.pixels.take() {
                pixels.invert();
                self.deselect();
                self.reset_edges();
                self.apply_selection(pixels, Combine::Replace);
            }
            return;
        }
        if let Some(base) = &mut self.base {
            self.smart.forget_pick();
            self.smart.shift = -self.smart.shift;
            base.invert();
            self.refine();
        }
    }
}

#[derive(Clone, Copy)]
enum MaskAction {
    Create,
    Invert,
    Remove,
}

impl OxyLayerApp {
    pub(super) fn select_all(&mut self) {
        let s = &mut self.select;
        s.deselect();
        s.smart.drag_mode = Combine::Replace;
        s.outline = outline(
            Shape::Rectangle,
            &[
                Vec2::ZERO,
                Vec2::new(self.document.width as f32, self.document.height as f32),
            ],
        );
        s.rebuild(self.document.width, self.document.height);
    }

    pub(super) fn selection_canvas(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
    ) {
        if self.select.painting_selection() {
            self.quick_canvas(response, painter, canvas);
            return;
        }
        if self.active_tool == ActiveTool::Crop {
            return;
        }
        let view = self.projection(canvas);
        let s = &mut self.select;
        let ctx = &response.ctx;
        let w = self.document.width;
        let h = self.document.height;
        let world = |p: Pos2| {
            let d = view.world(p);
            Vec2::new(d.x.clamp(0., w as f32), d.y.clamp(0., h as f32))
        };
        if self.active_tool == ActiveTool::Select && !ctx.input(|i| i.key_down(Key::Space)) {
            if response.hover_pos().is_some_and(|p| view.contains(p)) {
                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if s.shape != Shape::Wand && response.drag_started_by(PointerButton::Primary) {
                if let Some(origin) = ctx
                    .input(|i| i.pointer.press_origin())
                    .filter(|p| view.contains(*p))
                {
                    s.smart.drag_mode = s.smart.operation(ctx.input(|i| i.modifiers));
                    s.drag = vec![world(origin)];
                }
            }
            if !s.drag.is_empty() {
                if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                    let point = world(p);
                    if s.shape != Shape::Lasso {
                        s.drag.truncate(1);
                    }
                    if s.drag.last() != Some(&point) {
                        s.drag.push(point);
                    }
                }
                if !ctx.input(|i| i.pointer.primary_down()) {
                    s.outline = outline(s.shape, &s.drag);
                    s.drag.clear();
                    s.rebuild(w, h);
                    ctx.request_repaint();
                }
            } else if response.clicked_by(PointerButton::Primary) {
                if let Some(p) = response
                    .interact_pointer_pos()
                    .filter(|p| view.contains(*p))
                {
                    let mode = s.smart.operation(ctx.input(|i| i.modifiers));
                    if s.shape == Shape::Wand {
                        if let Some(image) = self
                            .rendered
                            .as_ref()
                            .filter(|b| (b.width(), b.height()) == (w, h))
                        {
                            s.pick(image, world(p), mode);
                        }
                    } else if mode == Combine::Replace {
                        s.deselect();
                    }
                    ctx.request_repaint();
                }
            }
        }
        self.draw_selection(painter, canvas);
    }

    pub(super) fn draw_selection(&mut self, painter: &egui::Painter, canvas: Rect) {
        let view = self.projection(canvas);
        let (w, h) = (self.document.width, self.document.height);
        let s = &mut self.select;
        if let Some(session) = s.quick.as_mut() {
            session.draw(painter, view, w as usize, s.brush.opacity);
            return;
        }
        let ctx = painter.ctx();
        let screen = |p: &Vec2| view.screen(*p);
        let path = if s.drag.is_empty() {
            if let Some(pixels) = &s.pixels {
                let texture = s.overlay.get_or_insert_with(|| {
                    let mut image =
                        egui::ColorImage::filled([w as usize, h as usize], Color32::TRANSPARENT);
                    let width = w as usize;
                    let alpha = pixels.alpha();
                    for (i, (p, &a)) in image.pixels.iter_mut().zip(alpha).enumerate() {
                        let edge = (s.outline.is_empty()
                            || s.smart.shift != 0
                            || s.smooth != 0
                            || s.border != 0)
                            && a >= 128
                            && ((i >= width && alpha[i - width] < 128)
                                || (i + width < alpha.len() && alpha[i + width] < 128)
                                || (i % width > 0 && alpha[i - 1] < 128)
                                || (i % width + 1 < width && alpha[i + 1] < 128));
                        *p = if edge {
                            if (i % width + i / width) % 10 < 5 {
                                Color32::WHITE
                            } else {
                                Color32::BLACK
                            }
                        } else if s.smart.red_overlay {
                            Color32::from_rgba_unmultiplied(255, 32, 68, (255 - a) / 2)
                        } else {
                            Color32::from_black_alpha((255 - a) / 2)
                        };
                    }
                    ctx.load_texture("Selection coverage", image, egui::TextureOptions::LINEAR)
                });
                view.image(painter, texture.id());
            }
            &s.outline
        } else {
            &outline(s.shape, &s.drag)
        };
        if path.len() >= 2
            && ((s.smart.shift == 0 && s.smooth == 0 && s.border == 0) || !s.drag.is_empty())
        {
            let mut pts = path.iter().map(screen).collect::<Vec<_>>();
            pts.push(pts[0]);
            painter.add(egui::Shape::line(
                pts.clone(),
                Stroke::new(2., Color32::BLACK),
            ));
            painter.extend(egui::Shape::dashed_line(
                &pts,
                Stroke::new(1.5, Color32::WHITE),
                5.,
                4.,
            ));
        }
    }

    pub(super) fn clear_selection_pixels(&mut self) {
        let Some(layer) = self.document.selected_layer().filter(|l| {
            self.document
                .state(l.id)
                .is_some_and(|s| s.visible && !s.locked)
                && self.select.can_paint(l)
        }) else {
            return;
        };
        let Some(sel) = self.select.pixels.as_ref() else {
            return;
        };
        if layer.lock_alpha && self.select.editing != Some(layer.id) {
            self.status_message = "Unlock transparency before clearing image pixels.".into();
            return;
        }
        let size = layer.transform_size().unwrap();
        let matrix = if self.select.editing == Some(layer.id) {
            layer.mask_matrix()
        } else {
            None
        }
        .unwrap_or_else(|| layer.transform.to_affine2(size.x, size.y));
        let before = self.snapshot();
        let layer = self.document.selected_layer_mut().unwrap();
        self.thumbnails.remove(&layer.id);
        self.mask_previews.remove(&layer.id);
        sel.clear(paint_target(layer, self.select.editing).unwrap(), matrix);
        if before.document.selected_layer() != self.document.selected_layer() {
            self.history.push_named(&before, "Clear selection");
            self.document_changed();
        }
    }

    fn change_mask(&mut self, action: MaskAction) {
        let Some(layer) = self.document.selected_layer().filter(|l| {
            self.document.unlocked(l.id)
                && (l.pixel_dimensions().is_some() || l.is_group() || l.is_adjustment())
        }) else {
            return;
        };
        let before = self.snapshot();
        let new_mask = match action {
            MaskAction::Create => {
                if let Some(sel) = &self.select.pixels {
                    sel.layer_mask(layer)
                } else if layer.mask.is_none() {
                    let (w, h) = layer
                        .pixel_dimensions()
                        .unwrap_or((self.document.width, self.document.height));
                    Some(PixelBuffer::filled(w, h, Rgba8::WHITE))
                } else {
                    return;
                }
            }
            MaskAction::Invert => {
                let Some(mut mask) = layer.mask.clone() else {
                    return;
                };
                for a in mask.as_raw_mut().iter_mut().skip(3).step_by(4) {
                    *a = 255 - *a;
                }
                Some(mask)
            }
            MaskAction::Remove => None,
        };
        self.history.push_named(&before, "Layer mask");
        self.mask_previews.remove(&layer.id);
        let layer = self.document.selected_layer_mut().unwrap();
        if (layer.is_group() || layer.is_adjustment())
            && matches!(action, MaskAction::Create | MaskAction::Remove)
        {
            layer.transform = Default::default();
        }
        layer.mask = new_mask;
        if !matches!(action, MaskAction::Invert) {
            layer.mask_settings = Default::default();
            self.select.mask_view = None;
            self.select.editing = None;
        }
        if matches!(action, MaskAction::Create) {
            self.select.deselect();
        }
        self.document_changed();
    }

    pub(super) fn mask_controls(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self
            .document
            .selected_layer()
            .filter(|l| l.pixel_dimensions().is_some() || l.is_group() || l.is_adjustment())
        else {
            return;
        };
        let (locked, has_mask, id) = (
            !self.document.unlocked(layer.id),
            layer.mask.is_some(),
            layer.id,
        );
        ui.separator();
        ui.strong(if layer.is_adjustment() {
            "Adjustment mask"
        } else if layer.is_group() {
            "Group mask"
        } else {
            "Layer mask"
        });
        ui.add_enabled_ui(!locked, |ui| {
            let selected = self.select.pixels.is_some();
            let label = match (selected, has_mask) {
                (true, true) => "Replace mask from selection",
                (true, false) => "Mask from selection",
                _ => "Add white mask",
            };
            if (!has_mask || selected) && ui.button(label).clicked() {
                self.change_mask(MaskAction::Create);
            }
            if has_mask {
                if self.active_tool != ActiveTool::Mask && ui.button("Mask settings…").clicked() {
                    self.open_mask(id);
                }
                ui.horizontal(|ui| {
                    if ui.button("Paint mask").clicked() {
                        self.select.editing = Some(id);
                        self.choose_tool(ActiveTool::Brush);
                    }
                    if ui.button("Invert").clicked() {
                        self.change_mask(MaskAction::Invert);
                    }
                    if ui.button("Remove").clicked() {
                        self.change_mask(MaskAction::Remove);
                    }
                });
                ui.weak("Brush reveals pixels. Eraser hides them.");
            }
        });
    }

    pub(crate) fn load_transparency(&mut self, id: LayerId) {
        if let Some(alpha) = Selection::layer_transparency(&self.document, id) {
            self.choose_tool(ActiveTool::Select);
            self.select.outline.clear();
            self.select.apply_selection(alpha, self.select.smart.mode);
            self.status_message = "Loaded layer transparency".into();
        } else {
            self.status_message = "No layer coverage on the canvas.".into();
        }
    }

    pub(super) fn selection_controls(&mut self, ui: &mut egui::Ui) {
        if self.select.painting_selection() {
            self.quick_controls(ui);
            return;
        }
        ui.spacing_mut().item_spacing.y = 6.;
        ui.horizontal(|ui| {
            if ui.button("Selection Brush").clicked() {
                self.start_quick(false);
            }
            if ui.button("Quick Mask  ·  Q").clicked() {
                self.start_quick(true);
            }
        });
        ui.horizontal(|ui| {
            for (shape, label) in [
                (Shape::Rectangle, "Rectangle"),
                (Shape::Ellipse, "Ellipse"),
                (Shape::Lasso, "Lasso"),
                (Shape::Wand, "Wand"),
            ] {
                ui.selectable_value(&mut self.select.shape, shape, label);
            }
        });
        self.smart_controls(ui);
        ui.horizontal(|ui| {
            if ui.button("Select all").clicked() {
                self.select_all();
            }
            ui.add_enabled_ui(self.select.pixels.is_some(), |ui| {
                if ui.button("Invert").clicked() {
                    self.select.invert();
                }
                if ui.button("Deselect").clicked() {
                    self.select.deselect();
                }
            });
        });
        if self.select.pixels.is_some() {
            ui.horizontal(|ui| {
                if ui.button("Layer via Copy").clicked() {
                    self.run_edit(crate::edit::Command::Duplicate);
                }
                if ui.button("Move pixels").clicked() {
                    self.choose_tool(ActiveTool::Arrange);
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Crop to selection").clicked() {
                    self.crop_to_selection();
                }
                if ui
                    .add_enabled(
                        self.document.selected_layer().is_some_and(|l| {
                            self.select.can_paint(l)
                                && self
                                    .document
                                    .state(l.id)
                                    .is_some_and(|s| s.visible && !s.locked)
                        }),
                        egui::Button::new("Clear pixels"),
                    )
                    .clicked()
                {
                    self.clear_selection_pixels();
                }
            });
        }
        self.mask_controls(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    use oxylayer_io::Project;

    fn editor() -> OxyLayerApp {
        let mut app = OxyLayerApp::new(None);
        app.replace_project(
            Project::from_image("Test", PixelBuffer::filled(16, 16, Rgba8::RED)),
            None,
        );
        app.select.outline = outline(Shape::Rectangle, &[vec2(4., 4.), vec2(12., 12.)]);
        app.select.rebuild(16, 16);
        app
    }

    #[test]
    fn reverse_ellipse_and_closed_lasso() {
        let mut s = SelectState {
            outline: outline(Shape::Ellipse, &[vec2(10., 10.), vec2(2., 2.)]),
            ..Default::default()
        };
        s.rebuild(12, 12);
        let p = s.pixels.as_ref().unwrap();
        assert_eq!(p.sample(vec2(6., 6.)), 255);
        assert_eq!(p.sample(vec2(2., 2.)), 0);
        s.outline = outline(Shape::Lasso, &[vec2(1., 1.), vec2(9., 1.), vec2(1., 9.)]);
        s.rebuild(12, 12);
        let p = s.pixels.as_ref().unwrap();
        assert_eq!(p.sample(vec2(2., 2.)), 255);
        assert_eq!(p.sample(vec2(7., 7.)), 0);
    }

    #[test]
    fn protected_start_preserves_redo_and_segment_clips_to_selection() {
        let mut app = editor();
        app.clear_selection_pixels();
        assert_eq!(app.document.composite().get_pixel(4, 4).unwrap().a, 0);
        app.travel_history(false);
        app.brush_settings.size = 2.;
        app.brush_settings.color = Rgba8::BLUE;
        app.paint_at(vec2(1.5, 7.5));
        assert!(!app.has_unsaved_changes());
        assert!(app.history.can_redo());
        app.paint_at(vec2(14.5, 7.5));
        assert!(!app.history.can_redo());
        let image = app.document.composite();
        assert_eq!(image.get_pixel(3, 7), Some(Rgba8::RED));
        assert_eq!(image.get_pixel(4, 7), Some(Rgba8::BLUE));
        assert_eq!(image.get_pixel(11, 7), Some(Rgba8::BLUE));
        assert_eq!(image.get_pixel(12, 7), Some(Rgba8::RED));
        app.travel_history(false);
        assert!(!app.has_unsaved_changes());
        assert!(!app.history.can_undo());
    }

    #[test]
    fn transformed_mask_moves_with_layer_and_paint_leaves_image_intact() {
        let mut app = editor();
        let original = app.document.layers[0].kind.clone();
        app.document.layers[0].transform.translation = vec2(3., 0.);
        app.change_mask(MaskAction::Create);
        assert!(app.select.pixels.is_none());
        assert_eq!(app.document.composite().get_pixel(3, 5).unwrap().a, 0);
        assert_eq!(app.document.composite().get_pixel(4, 5).unwrap().a, 255);
        app.nudge(vec2(1., 0.));
        assert_eq!(app.document.composite().get_pixel(4, 5).unwrap().a, 0);
        app.select.editing = app.document.selected_layer_id;
        app.choose_tool(ActiveTool::Eraser);
        app.brush_settings.size = 2.;
        app.paint_at(vec2(6.5, 5.5));
        assert_eq!(app.document.composite().get_pixel(6, 5).unwrap().a, 0);
        assert_eq!(app.document.layers[0].kind, original);
        app.travel_history(false);
        assert_eq!(app.document.composite().get_pixel(6, 5).unwrap().a, 255);
        app.change_mask(MaskAction::Invert);
        assert_eq!(app.document.composite().get_pixel(6, 5).unwrap().a, 0);
        app.change_mask(MaskAction::Remove);
        assert!(app.document.layers[0].mask.is_none());
        assert_eq!(app.document.layers[0].kind, original);
    }

    #[test]
    fn crop_selection_round_trip_and_reset() {
        let mut app = editor();
        let before = app.snapshot();
        app.crop_to_selection();
        assert!(!app.has_unsaved_changes());
        app.apply_crop();
        assert_eq!((app.document.width, app.document.height), (8, 8));
        assert_eq!(app.document.layers[0].transform.translation, vec2(-4., -4.));
        assert!(app.select.pixels.is_none());
        app.travel_history(false);
        assert_eq!(app.snapshot(), before);
        assert!(!app.has_unsaved_changes());
        app.travel_history(true);
        assert_eq!(app.document.width, 8);
        app.select_all();
        app.replace_project(before, None);
        assert!(app.select.pixels.is_none());
    }

    #[test]
    fn paint_and_move_a_group_mask_without_editing_children() {
        let mut app = editor();
        let a = app.document.layers[0].id;
        let b = app.document.add_layer(Layer::new_raster(
            "blue",
            PixelBuffer::filled(16, 16, Rgba8::BLUE),
        ));
        app.document
            .edit_layers(&[a, b], oxylayer_core::StackEdit::Group)
            .unwrap();
        app.change_mask(MaskAction::Create);
        app.nudge(vec2(2., 0.));
        let pixel = |app: &OxyLayerApp, x| app.document.composite().get_pixel(x, 6).unwrap();
        assert_eq!(pixel(&app, 5), Rgba8::TRANSPARENT);
        assert_eq!(pixel(&app, 6), Rgba8::BLUE);
        let children = app.document.layers[..2].to_vec();
        app.select.editing = app.document.selected_layer_id;
        app.choose_tool(ActiveTool::Eraser);
        app.brush_settings.size = 2.;
        app.paint_at(vec2(6.5, 6.5));
        assert_eq!(pixel(&app, 6), Rgba8::TRANSPARENT);
        assert_eq!(app.document.layers[..2], children);
        app.travel_history(false);
        assert_eq!(pixel(&app, 6), Rgba8::BLUE);
        app.change_mask(MaskAction::Invert);
        assert_eq!(pixel(&app, 5), Rgba8::BLUE);
        app.change_mask(MaskAction::Remove);
        assert_eq!(pixel(&app, 6), Rgba8::BLUE);
        assert_eq!(app.document.layers[..2], children);
    }
}
