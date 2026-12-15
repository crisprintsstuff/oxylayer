//! Editable paint layers live in the document independently of the pixel
//! Fill and Gradient tools.
use super::*;
use oxylayer_core::PixelBuffer;
use oxylayer_vector::{FillLayer, ImageTile, Pattern, PatternKind};

enum Source {
    Solid,
    Gradient,
    Pattern,
    Image(ImageTile),
    Selection,
}

fn default_name(fill: &FillLayer) -> &'static str {
    if fill.tile.is_some() {
        "Image Pattern"
    } else if fill.style.gradient.is_some() {
        "Gradient"
    } else if fill.style.pattern.is_some() {
        "Pattern"
    } else {
        "Solid Color"
    }
}

impl OxyLayerApp {
    fn pick_tile(&mut self) -> Option<ImageTile> {
        let path = self
            .file_dialog()
            .add_filter(
                "Pattern image",
                &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp"],
            )
            .pick_file()?;
        match crate::project_ui::read_bounded_image(&path, ImageTile::MAX_SIDE) {
            Ok(pixels) => {
                let (w, h) = pixels.dimensions();
                Some(ImageTile::new(PixelBuffer::from_raw(
                    w,
                    h,
                    pixels.into_raw(),
                )?))
            }
            Err(e) => {
                self.status_message = format!("Could not load pattern. {e}");
                None
            }
        }
    }

    fn selection_tile(&self) -> Result<ImageTile, &'static str> {
        let empty = "Select visible artwork to make a pattern.";
        let selection = self.select.pixels.as_ref().ok_or(empty)?;
        let [_, _, w, h] = selection.bounds().ok_or(empty)?;
        if w.max(h) > ImageTile::MAX_SIDE {
            return Err("Select a tile up to 4096 px per side.");
        }
        let image = self.effects.render(&self.document);
        let (pixels, offset) = selection.copy_canvas(&image).ok_or(empty)?;
        let mut tile = ImageTile::new(pixels);
        tile.offset = offset;
        Ok(tile)
    }

    pub(crate) fn fill_layer_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("+ Fill", |ui| {
            for (label, source) in [
                ("Solid color", Source::Solid),
                ("Gradient", Source::Gradient),
                ("Pattern", Source::Pattern),
            ] {
                if ui.button(label).clicked() {
                    ui.close();
                    self.add_fill_layer(source);
                }
            }
            if ui.button("Pattern from image…").clicked() {
                ui.close();
                if let Some(tile) = self.pick_tile() {
                    self.add_fill_layer(Source::Image(tile));
                }
            }
            ui.separator();
            if ui
                .add_enabled(
                    self.select.pixels.is_some(),
                    egui::Button::new("Pattern from selection"),
                )
                .on_hover_text("Repeat the selected visible artwork across the canvas")
                .clicked()
            {
                ui.close();
                self.add_fill_layer(Source::Selection);
            }
        })
        .response
        .on_hover_text("Add an editable fill. A selection becomes its mask.");
    }

    fn add_fill_layer(&mut self, source: Source) {
        let mut fill = FillLayer::solid(
            self.document.width,
            self.document.height,
            self.brush_settings.color,
        );
        if !fill.valid() {
            self.status_message =
                "Use a canvas up to 100 megapixels and 32,768 px per side.".into();
            return;
        }
        let use_mask = !matches!(source, Source::Selection);
        match source {
            Source::Solid => {}
            Source::Gradient => {
                fill.style.gradient = Some(Gradient {
                    end: self.colors.background(),
                    angle: 0.,
                    ..Default::default()
                });
            }
            Source::Pattern => {
                fill.style.pattern = Some(Pattern {
                    kind: PatternKind::Stripes,
                    alternate: self.colors.background(),
                    spacing: 24.,
                    angle: 45.,
                });
            }
            Source::Image(tile) => {
                fill.tile = Some(tile);
            }
            Source::Selection => match self.selection_tile() {
                Ok(tile) => fill.tile = Some(tile),
                Err(message) => {
                    self.status_message = message.into();
                    return;
                }
            },
        };
        if !fill.valid() {
            self.status_message = "Use a valid pattern up to 4096 px per side.".into();
            return;
        }
        let name = default_name(&fill);
        let mut layer = Layer::new_fill(name, fill);
        let id = layer.id;
        if use_mask {
            if let Some(selection) = &self.select.pixels {
                layer.mask = selection.layer_mask(&layer);
            }
        }
        self.checkpoint("New fill layer");
        self.document.insert_above_selection(layer);
        self.select.deselect();
        self.browser.query.clear();
        self.edit_design(id);
        self.status_message = format!("{name} added. Click the fill thumbnail to edit it.");
        self.document_changed();
    }

    pub(crate) fn fill_layer_controls(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.document.selected_layer().filter(|l| l.is_fill()) else {
            ui.weak("Choose a fill layer or add one in Layers.");
            self.fill_layer_menu(ui);
            return;
        };
        let id = layer.id;
        if !self.document.unlocked(id) {
            ui.weak("Unlock this layer to edit it.");
            return;
        }
        if !self.document.state(id).is_some_and(|s| s.visible) {
            ui.weak("This layer is hidden.");
        }
        let LayerKind::Fill(mut fill) = layer.kind.clone() else {
            return;
        };
        let original = fill.clone();
        ui.push_id(id, |ui| {
            if let Some(tile) = &mut fill.tile {
                ui.strong(format!(
                    "Image pattern  ·  {} × {} px",
                    tile.image.width(),
                    tile.image.height()
                ));
                let mut percent = tile.scale * 100.;
                if ui
                    .add(
                        egui::Slider::new(&mut percent, 1.0..=1000.)
                            .logarithmic(true)
                            .suffix("%")
                            .text("Scale"),
                    )
                    .changed()
                {
                    tile.scale = percent / 100.;
                }
                ui.add(
                    egui::Slider::new(&mut tile.angle, -180.0..=180.)
                        .suffix("°")
                        .text("Angle"),
                );
                ui.horizontal(|ui| {
                    for (name, offset) in [("X", &mut tile.offset.x), ("Y", &mut tile.offset.y)] {
                        ui.label(name);
                        ui.add(
                            egui::DragValue::new(offset)
                                .range(-32768.0..=32768.)
                                .suffix(" px"),
                        );
                    }
                });
                if ui.button("Reset placement").clicked() {
                    tile.angle = 0.;
                    tile.scale = 1.;
                    tile.offset = Vec2::ZERO;
                }
                ui.separator();
                if ui.button("Switch to solid color").clicked() {
                    fill.tile = None;
                }
            } else {
                self.design.appearance.fill_controls(
                    ui,
                    id,
                    &mut fill.color,
                    &mut fill.style,
                    &mut self.colors,
                );
            }
            let label = if fill.tile.is_some() {
                "Replace image…"
            } else {
                "Use image pattern…"
            };
            if ui.button(label).clicked() {
                if let Some(tile) = self.pick_tile() {
                    fill.style = Style::default();
                    fill.tile = Some(tile);
                    self.design.appearance.reset();
                }
            }
        });
        if fill != original {
            self.record_control(&self.snapshot(), ui.ctx());
            self.thumbnails.remove(&id);
            let layer = self.document.selected_layer_mut().unwrap();
            if layer.name == default_name(&original) {
                layer.name = default_name(&fill).into();
            }
            layer.kind = LayerKind::Fill(fill);
            self.document_changed();
        }
        self.mask_controls(ui);
        ui.separator();
        if ui.button("Arrange layer  (V)").clicked() {
            self.choose_tool(ActiveTool::Arrange);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    use oxylayer_core::Selection;
    use oxylayer_io::Project;

    fn editor() -> OxyLayerApp {
        let mut app = OxyLayerApp::new(None);
        app.replace_project(
            Project::from_image("Paper", PixelBuffer::filled(24, 16, Rgba8::BLUE)),
            None,
        );
        app.brush_settings.color = Rgba8::RED;
        app.select.pixels = Selection::from_outline(
            24,
            16,
            &[vec2(4., 4.), vec2(12., 4.), vec2(12., 12.), vec2(4., 12.)],
        );
        app
    }

    #[test]
    fn fills_take_selection_as_mask_and_undo_without_changing_artwork() {
        for source in [
            Source::Solid,
            Source::Gradient,
            Source::Pattern,
            Source::Image(ImageTile::new(PixelBuffer::filled(3, 3, Rgba8::RED))),
        ] {
            let mut app = editor();
            let sel = app.select.pixels.as_mut().unwrap();
            sel.feather(2);
            let alpha = sel.alpha().to_vec();
            let before = app.snapshot();
            app.add_fill_layer(source);
            let added = app.snapshot();
            assert_eq!(app.active_tool, ActiveTool::FillLayer);
            assert!(app.select.pixels.is_none());
            assert_eq!(app.history.position(), 1);
            assert_eq!(app.document.layers[0], before.document.layers[0]);
            let layer = app.document.selected_layer().unwrap();
            assert!(layer.is_fill() && layer.as_raster().is_none());
            let mask = layer.mask.as_ref().unwrap();
            assert!(mask.as_raw().iter().skip(3).step_by(4).copied().eq(alpha));
            assert_eq!(app.document.composite().get_pixel(0, 0), Some(Rgba8::BLUE));
            app.travel_history(false);
            assert_eq!(app.snapshot(), before);
            app.travel_history(true);
            assert_eq!(app.snapshot(), added);
        }
    }

    #[test]
    fn selection_pattern_repeats_the_visible_composite_in_place_without_a_second_mask() {
        let mut app = editor();
        let mut ink = PixelBuffer::new(24, 16);
        ink.set_pixel(4, 4, Rgba8::RED);
        app.document.add_layer(Layer::new_raster("Ink", ink));
        app.add_fill_layer(Source::Selection);
        let layer = app.document.selected_layer().unwrap();
        assert!(layer.mask.is_none());
        let LayerKind::Fill(fill) = &layer.kind else {
            panic!()
        };
        let tile = fill.tile.as_ref().unwrap();
        assert_eq!(tile.offset, vec2(4., 4.));
        assert_eq!((tile.image.width(), tile.image.height()), (8, 8));
        app.document.layers[0].visible = false;
        app.document.layers[1].visible = false;
        let rendered = app.document.composite();
        assert_eq!(rendered.get_pixel(4, 4), Some(Rgba8::RED));
        assert_eq!(rendered.get_pixel(12, 12), Some(Rgba8::RED));
        assert_eq!(rendered.get_pixel(3, 3), Some(Rgba8::BLUE));
    }

    #[test]
    fn transparent_selection_does_not_create_a_layer_or_consume_the_selection() {
        let mut app = editor();
        app.document.layers[0].visible = false;
        let before = app.snapshot();
        app.add_fill_layer(Source::Selection);
        assert_eq!(app.snapshot(), before);
        assert!(app.select.pixels.is_some());
        assert!(!app.history.can_undo());
    }

    #[test]
    fn painting_the_fill_mask_keeps_the_original_parameters() {
        let mut app = editor();
        app.add_fill_layer(Source::Solid);
        let layer = app.document.selected_layer().unwrap().clone();
        app.layer_action(layer.id, crate::layer_ui::Action::EditMask);
        app.choose_tool(ActiveTool::Eraser);
        app.brush_settings.size = 6.;
        app.paint_at(vec2(8., 8.));
        let edited = app.document.selected_layer().unwrap();
        assert_eq!(edited.kind, layer.kind);
        assert_ne!(edited.mask, layer.mask);
        app.travel_history(false);
        assert_eq!(app.document.selected_layer(), Some(&layer));
    }
}
