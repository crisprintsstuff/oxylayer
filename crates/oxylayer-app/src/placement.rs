use crate::{ActiveTool, OxyLayerApp};
use eframe::egui;
use glam::Vec2;
use oxylayer_core::{Layer, LayerKind, PixelBuffer, Rgba8, Transform2D};
use oxylayer_io::{ImageCodec, Project};
use std::path::Path;

pub(super) struct CanvasSettings {
    width: u32,
    height: u32,
    transparent: bool,
    color: [u8; 3],
}

impl Default for CanvasSettings {
    fn default() -> Self {
        Self {
            width: 900,
            height: 900,
            transparent: true,
            color: [255; 3],
        }
    }
}

impl OxyLayerApp {
    pub(super) fn canvas_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut settings) = self.new_canvas.take() else {
            return;
        };
        let limit = ctx.input(|i| i.max_texture_side) as u32;
        let response = egui::Modal::new(egui::Id::unique("new_canvas")).show(ctx, |ui| {
            ui.heading("New canvas");
            ui.horizontal(|ui| {
                for (name, w, h) in [
                    ("Square", 1080, 1080),
                    ("Portrait", 1080, 1350),
                    ("HD", 1920, 1080),
                    ("4K", 3840, 2160),
                ] {
                    if ui
                        .add_enabled(
                            w.max(h) <= limit,
                            egui::Button::selectable(
                                (settings.width, settings.height) == (w, h),
                                name,
                            ),
                        )
                        .on_hover_text(format!("{w} × {h} px"))
                        .clicked()
                    {
                        settings.width = w;
                        settings.height = h;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Width");
                ui.add(
                    egui::DragValue::new(&mut settings.width)
                        .range(1..=limit)
                        .suffix(" px"),
                );
                ui.label("Height");
                ui.add(
                    egui::DragValue::new(&mut settings.height)
                        .range(1..=limit)
                        .suffix(" px"),
                );
            });
            if ui.button("Swap width and height").clicked() {
                std::mem::swap(&mut settings.width, &mut settings.height);
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut settings.transparent, "Transparent background");
                if !settings.transparent {
                    ui.color_edit_button_srgb(&mut settings.color);
                }
            });
            ui.horizontal(|ui| {
                let create = ui.button("Create").clicked();
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
                create
            })
            .inner
        });
        if response.inner {
            let [r, g, b] = settings.color;
            let color = if settings.transparent {
                Rgba8::TRANSPARENT
            } else {
                Rgba8::new(r, g, b, 255)
            };
            self.open_tab(
                Project::from_image(
                    "Untitled",
                    PixelBuffer::filled(settings.width, settings.height, color),
                ),
                None,
            );
            self.status_message = "New canvas".into();
        } else if !response.should_close() {
            self.new_canvas = Some(settings);
        }
    }

    pub(super) fn choose_image(&mut self, replace: bool) {
        if let Some(path) = self
            .file_dialog()
            .add_filter(
                "Images",
                &[
                    "png", "jpg", "jpeg", "tiff", "tif", "bmp", "eps", "epsi", "svg", "webp",
                ],
            )
            .pick_file()
        {
            self.place_path(&path, replace);
        }
    }

    fn place_path(&mut self, path: &Path, replace: bool) {
        match ImageCodec::import_image(path) {
            Ok((buffer, source)) => {
                self.place_image(
                    path.file_stem().and_then(|s| s.to_str()).unwrap_or("Image"),
                    buffer,
                    replace,
                );
                if let Some(kind) = source.filter(|_| self.status_message.starts_with("Placed ")) {
                    self.status_message = format!("Placed {kind} as a raster layer");
                }
            }
            Err(err) => self.status_message = format!("Could not place {}. {err}", path.display()),
        }
    }

    pub(super) fn import_events(&mut self, ctx: &egui::Context) {
        for path in ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_owned())
                .collect::<Vec<_>>()
        }) {
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("oxy"))
            {
                self.open_document(&path, ctx);
            } else {
                self.place_path(&path, false);
            }
        }
    }

    pub(super) fn place_image(&mut self, name: &str, buffer: PixelBuffer, replace: bool) {
        let size = Vec2::new(buffer.width() as f32, buffer.height() as f32);
        if size.min_element() <= 0. {
            return;
        }
        let canvas = Vec2::new(self.document.width as f32, self.document.height as f32);
        let mut t = Transform2D::default();
        let mut center = canvas * 0.5;
        let mut scale = (canvas / size).min_element().min(1.);
        if replace {
            let Some(l) = self
                .document
                .selected_layer()
                .filter(|l| self.document.unlocked(l.id) && l.as_raster().is_some())
            else {
                self.status_message = "Select an unlocked raster layer to replace".into();
                return;
            };
            let old = l.size().unwrap();
            center = l
                .transform
                .to_affine2(old.x, old.y)
                .transform_point2(old * 0.5);
            scale = (old * l.transform.scale.abs() / size).min_element();
            t.rotation = l.transform.rotation;
            t.shear = l.transform.shear;
            t.scale = l.transform.scale.signum();
        }
        t.scale *= scale;
        t.translation = center - size * 0.5;
        if let Some(layer) = self.document.selected_layer().filter(|_| replace) {
            t.set_pivot(size, layer.transform.pivot);
        }
        self.checkpoint(if replace {
            "Replace image"
        } else {
            "Place image"
        });
        if replace {
            let l = self.document.selected_layer_mut().unwrap();
            l.resize_mask(buffer.width(), buffer.height());
            l.kind = LayerKind::Raster(buffer);
            self.thumbnails.remove(&l.id);
            self.mask_previews.remove(&l.id);
            l.name = name.into();
            l.transform = t;
        } else {
            let mut layer = Layer::new_raster(name, buffer);
            layer.transform = t;
            self.document.insert_above_selection(layer);
        }
        self.choose_tool(ActiveTool::Arrange);
        self.document_changed();
        self.status_message = format!("Placed {name}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layer_ui::Action;
    use oxylayer_io::{Effects, ProjectFile};

    #[test]
    fn replacing_preserves_the_custom_pivot_orientation_and_world_center() {
        let mut app = OxyLayerApp::new(None);
        let old = app.document.selected_layer_mut().unwrap();
        old.transform.rotation = 0.46;
        old.transform.shear = -0.3;
        old.transform.pivot = Vec2::new(0.25, 0.75);
        let t = old.transform;
        let center = crate::arrange::bounds(t, old.size().unwrap())[1];
        app.place_image("Peak", PixelBuffer::new(220, 120), true);
        let layer = app.document.selected_layer().unwrap();
        let after = crate::arrange::bounds(layer.transform, layer.size().unwrap())[1];
        assert!(center.abs_diff_eq(after, 0.001));
        assert_eq!(layer.transform.pivot, t.pivot);
        assert_eq!(layer.transform.rotation, t.rotation);
        assert_eq!(layer.transform.shear, t.shear);
    }

    #[test]
    fn replace_viewfinder_and_round_trip_transformed_artwork() {
        let mut app = OxyLayerApp::new(None);
        let old = app.snapshot();
        let source = PixelBuffer::filled(1200, 600, Rgba8::new(77, 132, 180, 255));
        app.place_image("Lake", source.clone(), true);
        assert_eq!(app.document.layers.len(), 4);
        assert_eq!(app.document.layers[2..], old.document.layers[2..]);
        let photo = &app.document.layers[1];
        assert_eq!(photo.id, old.document.layers[1].id);
        assert_eq!(photo.opacity, 0.95);
        assert_eq!(photo.transform.scale, Vec2::splat(0.75));
        assert_eq!(photo.as_raster(), Some(&source));
        app.travel_history(false);
        assert_eq!(app.snapshot(), old);
        assert!(!app.has_unsaved_changes());
        app.travel_history(true);
        app.nudge(Vec2::new(20., 10.));
        app.document.layers[1].transform.rotation = 0.15;
        app.add_layer();
        app.brush_settings.color = Rgba8::BLUE;
        app.paint_at(Vec2::splat(450.));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("viewfinder.oxy");
        ProjectFile::save_project(&app.snapshot(), &path).unwrap();
        let expected = app.snapshot();
        app.open_path(&path, 4096);
        assert_eq!(app.snapshot(), expected);
        let png = dir.path().join("viewfinder.png");
        app.export_image(&Default::default(), &png);
        assert_eq!(
            ImageCodec::load_image(&png).unwrap(),
            expected.effects.render(&expected.document)
        );
    }

    #[test]
    fn transformed_strokes_and_effects_share_history() {
        let mut app = OxyLayerApp::new(None);
        app.replace_project(Project::from_image("Test", PixelBuffer::new(30, 30)), None);
        app.place_image("Small", PixelBuffer::new(10, 10), false);
        assert_eq!(app.document.layer_count(), 2);
        let layer = app.document.selected_layer_mut().unwrap();
        layer.transform.rotation = 0.4;
        layer.transform.scale = Vec2::splat(2.);
        let p = layer
            .transform
            .to_affine2(10., 10.)
            .transform_point2(Vec2::new(2.5, 3.5));
        app.brush_settings.color = Rgba8::RED;
        app.brush_settings.size = 1.;
        app.paint_at(p);
        let painted = app.snapshot();
        assert_eq!(
            painted.document.layers[1]
                .as_raster()
                .unwrap()
                .get_pixel(2, 3),
            Some(Rgba8::RED)
        );
        app.checkpoint("Edit");
        app.effects.focus_enabled = true;
        app.travel_history(false);
        assert_eq!(app.snapshot(), painted);
        assert_eq!(app.effects, Effects::default());
        app.travel_history(false);
        assert_eq!(
            app.document.layers[1].as_raster().unwrap().get_pixel(2, 3),
            Some(Rgba8::TRANSPARENT)
        );
        app.travel_history(false);
        assert!(!app.has_unsaved_changes());
    }

    #[test]
    fn reorder_duplicate_delete_and_lock() {
        let mut app = OxyLayerApp::new(None);
        let id = app.document.layers[1].id;
        let target = app.document.layers[3].id;
        app.layer_action(id, Action::Reorder(target));
        assert_eq!(app.document.layers[3].id, id);
        app.layer_action(id, Action::Duplicate);
        let copy = app.document.selected_layer_id.unwrap();
        assert_ne!(copy, id);
        app.layer_action(copy, Action::Lock);
        let locked = app.snapshot();
        app.layer_action(copy, Action::Delete);
        app.place_image("Blocked", PixelBuffer::new(1, 1), true);
        app.nudge(Vec2::ONE);
        assert_eq!(app.snapshot(), locked);
        app.layer_action(copy, Action::Lock);
        app.layer_action(copy, Action::Delete);
        assert!(app.document.find_layer(copy).is_none());
        app.travel_history(false);
        assert!(app.document.find_layer(copy).is_some());
    }
}
