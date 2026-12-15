use super::*;

pub(super) struct Options {
    pub mode: Combine,
    pub drag_mode: Combine,
    pub shift: i32,
    pub red_overlay: bool,
    tolerance: u8,
    contiguous: bool,
    enclosed: bool,
    last: Option<Pick>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            mode: Combine::Replace,
            drag_mode: Combine::Replace,
            tolerance: 12,
            contiguous: true,
            enclosed: false,
            shift: 0,
            red_overlay: false,
            last: None,
        }
    }
}

#[derive(Clone)]
struct Pick {
    x: u32,
    y: u32,
    mode: Combine,
    before: Option<Selection>,
}

impl Options {
    pub fn operation(&self, mods: egui::Modifiers) -> Combine {
        match (mods.shift, mods.alt) {
            (true, true) => Combine::Intersect,
            (true, false) => Combine::Add,
            (false, true) => Combine::Subtract,
            _ => self.mode,
        }
    }

    pub fn forget_pick(&mut self) {
        self.last = None;
    }
}

impl SelectState {
    pub(super) fn apply_selection(&mut self, next: Selection, mode: Combine) {
        self.smart.forget_pick();
        if mode == Combine::Replace || self.base.is_none() {
            self.base = Some(next);
        } else if let Some(base) = &mut self.base {
            base.combine(&next, mode);
            self.outline.clear();
        }
        self.refine();
    }

    pub(super) fn refine(&mut self) {
        self.overlay = None;
        self.pixels = self.base.clone().map(|mut selection| {
            self.refine_edges(&mut selection);
            selection
        });
    }

    pub(super) fn pick(&mut self, source: &PixelBuffer, point: Vec2, mode: Combine) {
        let pick = Pick {
            x: point.x as u32,
            y: point.y as u32,
            mode,
            before: if mode == Combine::Replace {
                None
            } else {
                self.base.clone()
            },
        };
        self.reselect(source, pick);
    }

    fn reselect(&mut self, source: &PixelBuffer, pick: Pick) {
        if let Some(next) = Selection::wand(
            source,
            pick.x,
            pick.y,
            self.smart.tolerance,
            self.smart.contiguous,
        ) {
            self.outline.clear();
            self.base = pick.before.clone();
            self.apply_selection(next, pick.mode);
            self.smart.last = Some(pick);
        }
    }
}

impl OxyLayerApp {
    fn subject(&mut self, remove: bool) -> Result<(), &'static str> {
        let layer = self
            .document
            .selected_layer()
            .filter(|layer| {
                self.document
                    .state(layer.id)
                    .is_some_and(|state| state.visible && (!remove || !state.locked))
            })
            .ok_or("Select a visible, unlocked image layer")?;
        let image = layer.as_raster().ok_or("Select an image layer")?;
        let mut subject = Selection::subject(
            image,
            self.select.smart.tolerance,
            self.select.smart.enclosed,
        )
        .ok_or("No distinct subject found. Adjust tolerance or use the wand.")?;
        if !remove {
            let inverse = layer
                .transform
                .to_inverse_affine2(image.width() as f32, image.height() as f32)
                .ok_or("Cannot select a collapsed layer")?;
            let canvas = subject
                .to_canvas(self.document.width, self.document.height, inverse)
                .ok_or("The subject is outside the canvas")?;
            self.select.outline.clear();
            self.select.apply_selection(canvas, self.select.smart.mode);
            self.status_message = "Subject selected. Refine the edges or create a mask.".into();
            return Ok(());
        }
        subject.smooth(self.select.smooth);
        subject.shift_edge(self.select.smart.shift);
        subject.feather(self.select.feather);
        let mask = subject
            .cutout_mask(image, layer.local_mask().as_ref())
            .ok_or("No usable cutout. Adjust the edges or select the subject manually.")?;
        let id = layer.id;
        self.checkpoint("Remove background");
        let layer = self.document.selected_layer_mut().unwrap();
        layer.mask = Some(mask);
        layer.mask_settings = Default::default();
        self.mask_previews.remove(&id);
        self.thumbnails.remove(&id);
        self.select.deselect();
        self.select.editing = None;
        self.document_changed();
        self.status_message = "Background hidden with an editable layer mask".into();
        Ok(())
    }

    pub(super) fn smart_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (mode, label) in [
                (Combine::Replace, "Replace"),
                (Combine::Add, "Add"),
                (Combine::Subtract, "Subtract"),
                (Combine::Intersect, "Intersect"),
            ] {
                ui.selectable_value(&mut self.select.smart.mode, mode, label);
            }
        });
        let wand = self.select.shape == Shape::Wand;
        let smart = &mut self.select.smart;
        let mut changed = false;
        if wand {
            ui.weak("Click the canvas to select similar colors.");
            changed = ui
                .checkbox(&mut smart.contiguous, "Contiguous pixels only")
                .changed();
        } else {
            ui.weak("Drag to select. Shift adds and Alt subtracts.");
        }
        let tolerance = ui
            .add(
                egui::Slider::new(&mut smart.tolerance, 0..=100)
                    .suffix("%")
                    .text("Tolerance"),
            )
            .on_hover_text("Color difference allowed for the wand and automatic subject detection");
        if wand
            && (changed
                || tolerance.drag_stopped()
                || (tolerance.changed() && !tolerance.dragged()))
        {
            if let (Some(pick), Some(image)) = (self.select.smart.last.clone(), &self.rendered) {
                if (image.width(), image.height()) == (self.document.width, self.document.height) {
                    self.select.reselect(image, pick);
                }
            }
        }
        let layer = self
            .document
            .selected_layer()
            .filter(|l| l.as_raster().is_some())
            .and_then(|l| self.document.state(l.id))
            .filter(|s| s.visible);
        let enabled = layer.is_some();
        let unlocked = layer.is_some_and(|s| !s.locked);
        ui.add_enabled_ui(enabled, |ui| {
            ui.checkbox(&mut self.select.smart.enclosed,"Include enclosed background")
                .on_hover_text("Also remove matching areas surrounded by the subject, like the gap inside a handle.");
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(enabled, egui::Button::new("Select subject")).clicked() {
                if let Err(reason) = self.subject(false) {
                    self.status_message = reason.into();
                }
            }
            let remove=ui.add_enabled(unlocked, egui::Button::new("Remove background"));
            if remove.on_hover_text("Detect the subject on the full image and add to its mask. Use Mask from selection for manual edits.").clicked() {
                if let Err(reason) = self.subject(true) {
                    self.status_message = reason.into();
                }
            }
        });
        if let Some(id) = self.document.selected_layer_id {
            let enabled = self
                .document
                .selected_layer()
                .is_some_and(|l| !l.is_adjustment());
            let load = ui.add_enabled(enabled, egui::Button::new("Load layer transparency"));
            if load
                .on_hover_text("Select this layer or group, including its mask and opacity")
                .clicked()
            {
                self.load_transparency(id);
            }
        }
        ui.separator();
        ui.strong("Refine edges");
        let smooth = ui
            .add(
                egui::Slider::new(&mut self.select.smooth, 0..=32)
                    .suffix(" px")
                    .text("Smooth"),
            )
            .on_hover_text("Round corners and remove small islands and holes");
        let shift = ui
            .add(
                egui::Slider::new(&mut self.select.smart.shift, -32..=32)
                    .suffix(" px")
                    .text("Expand"),
            )
            .on_hover_text("Negative values contract the selection");
        let border = ui
            .add(
                egui::Slider::new(&mut self.select.border, 0..=64)
                    .suffix(" px")
                    .text("Border"),
            )
            .on_hover_text(
                "Keep this many pixels inside the perimeter. Zero keeps the entire selection.",
            );
        let feather = ui.add(
            egui::Slider::new(&mut self.select.feather, 0..=100)
                .suffix(" px")
                .text("Feather"),
        );
        if [shift, feather, smooth, border]
            .iter()
            .any(|r| r.drag_stopped() || (r.changed() && !r.dragged()))
        {
            self.select.refine();
        }
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut self.select.smart.red_overlay, "Red overlay")
                .changed()
            {
                self.select.overlay = None;
            }
            if ui.button("Reset edges").clicked() {
                self.select.reset_edges();
                self.select.refine();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    use oxylayer_io::Project;

    fn editor() -> OxyLayerApp {
        let mut b = PixelBuffer::filled(20, 20, Rgba8::WHITE);
        for y in 6..14 {
            for x in 6..14 {
                b.set_pixel(x, y, Rgba8::RED);
            }
        }
        let mut app = OxyLayerApp::new(None);
        app.replace_project(Project::from_image("Cutout", b), None);
        app
    }

    #[test]
    fn preview_and_mask_use_the_right_coordinates_and_undo_once() {
        let mut app = editor();
        let layer = &mut app.document.layers[0];
        layer.transform.translation = vec2(9., 0.);
        layer.transform.scale.x = -1.;
        let mut mask = PixelBuffer::filled(20, 20, Rgba8::WHITE);
        mask.set_pixel(10, 10, Rgba8::new(255, 255, 255, 120));
        layer.mask = Some(mask);
        let before = app.snapshot();
        app.subject(false).unwrap();
        assert_eq!(app.snapshot(), before);
        assert!(!app.history.can_undo());
        let pixels = app.select.pixels.as_ref().unwrap();
        assert_eq!(pixels.sample(vec2(10., 10.)), 0);
        assert_eq!(pixels.sample(vec2(18., 10.)), 255);
        app.subject(true).unwrap();
        let after = app.snapshot();
        let cut = &after.document.layers[0];
        assert_eq!(cut.kind, before.document.layers[0].kind);
        assert_eq!(cut.transform, before.document.layers[0].transform);
        let mask = cut.mask.as_ref().unwrap();
        assert_eq!(mask.get_pixel(0, 0).unwrap().a, 0);
        assert_eq!(mask.get_pixel(10, 10).unwrap().a, 120);
        assert_eq!(mask.get_pixel(6, 6).unwrap().a, 255);
        assert!(app.select.pixels.is_none());
        assert!(app.subject(true).is_err());
        app.travel_history(false);
        assert!(!app.history.can_undo());
        assert_eq!(app.snapshot(), before);
        app.travel_history(true);
        assert_eq!(app.snapshot(), after);
    }

    #[test]
    fn protect_locked_hidden_and_empty_results() {
        let mut app = editor();
        app.document.layers[0].locked = true;
        assert!(app.subject(true).is_err());
        app.document.layers[0].locked = false;
        app.document.layers[0].visible = false;
        assert!(app.subject(true).is_err());
        app.document.layers[0].visible = true;
        app.select.smart.shift = -20;
        assert!(app.subject(true).is_err());
        assert!(app.document.layers[0].mask.is_none());
        assert!(!app.history.can_undo());
    }

    #[test]
    fn retuning_a_wand_pick_replays_only_the_latest_combination() {
        let mut b = PixelBuffer::filled(8, 1, Rgba8::WHITE);
        b.set_pixel(0, 0, Rgba8::BLUE);
        b.set_pixel(4, 0, Rgba8::RED);
        b.set_pixel(5, 0, Rgba8::new(252, 0, 0, 255));
        let mut s = SelectState::default();
        s.pick(&b, Vec2::ZERO, Combine::Replace);
        s.pick(&b, vec2(4., 0.), Combine::Add);
        assert_eq!(
            s.pixels.as_ref().unwrap().alpha(),
            &[255, 0, 0, 0, 255, 255, 0, 0]
        );
        s.smart.tolerance = 0;
        s.reselect(&b, s.smart.last.clone().unwrap());
        let expected = [255, 0, 0, 0, 255, 0, 0, 0];
        assert_eq!(s.pixels.as_ref().unwrap().alpha(), &expected);
        s.feather = 2;
        s.smart.shift = 1;
        s.refine();
        assert_ne!(s.pixels.as_ref().unwrap().alpha(), &expected);
        s.feather = 0;
        s.smart.shift = 0;
        s.refine();
        assert_eq!(s.pixels.as_ref().unwrap().alpha(), &expected);
        s.invert();
        assert!(s.smart.last.is_none());
        assert_eq!(
            s.pixels.as_ref().unwrap().alpha(),
            &[0, 255, 255, 255, 0, 255, 255, 255]
        );
    }
}
