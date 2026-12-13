//! Import only coverage into the brush library. No source paths or RGB data
//! are needed when reopening a preset.
use crate::OxyLayerApp;
use eframe::egui;
use image::{GrayImage, ImageFormat, ImageReader};
use oxylayer_brush::TipMask;
use std::{path::Path, sync::Arc};

const MAX_SOURCE: u32 = 4096;
type Imported = Result<Arc<TipMask>, String>;

fn file_tip(path: &Path) -> Imported {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
        return Err("Use a file of 32 MiB or smaller.".into());
    }
    let mut reader = ImageReader::new(std::io::BufReader::new(file))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if !matches!(
        reader.format(),
        Some(
            ImageFormat::Png
                | ImageFormat::Jpeg
                | ImageFormat::WebP
                | ImageFormat::Bmp
                | ImageFormat::Tiff
        )
    ) {
        return Err("Choose a PNG, JPEG, WebP, BMP or TIFF image.".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SOURCE);
    limits.max_image_height = Some(MAX_SOURCE);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let pixels = reader.decode().map_err(|e| e.to_string())?.into_rgba8();
    make_tip(pixels.width(), pixels.height(), pixels.as_raw())
}

fn make_tip(w: u32, h: u32, rgba: &[u8]) -> Imported {
    if !(1..=MAX_SOURCE).contains(&w)
        || !(1..=MAX_SOURCE).contains(&h)
        || rgba.len() != (w * h * 4) as usize
    {
        return Err("Use an image up to 4096 px per side.".into());
    }
    let (rgba, _) = rgba.as_chunks::<4>();
    let alpha = rgba.iter().any(|p| p[3] != 255);
    let pixels = rgba
        .iter()
        .map(|p| {
            if alpha {
                p[3]
            } else {
                // Approximate sRGB luminance with black as a fully inked mark.
                255 - ((54 * p[0] as u32 + 183 * p[1] as u32 + 19 * p[2] as u32 + 128) >> 8) as u8
            }
        })
        .collect();
    let image = GrayImage::from_raw(w, h, pixels).unwrap();
    let image = if w.max(h) > TipMask::MAX_SIDE {
        let fit = |n: u32| ((n * TipMask::MAX_SIDE + w.max(h) / 2) / w.max(h)).max(1);
        image::imageops::thumbnail(&image, fit(w), fit(h))
    } else {
        image
    };
    TipMask::new(image.width(), image.height(), image.into_raw()).ok_or_else(|| {
        "The tip is empty. Try a dark mark on white or a visible shape on transparency.".into()
    })
}

impl OxyLayerApp {
    fn apply_tip(&mut self, result: Imported) {
        match result {
            Ok(mask) => {
                self.brush_settings.texture.mask = Some(mask);
                self.stroke_options.tip = Default::default();
                self.status_message = "Image tip ready. Use Save… to keep a named brush.".into();
            }
            Err(e) => self.status_message = format!("Could not create brush tip. {e}"),
        }
    }

    pub(super) fn brush_texture_controls(&mut self, ui: &mut egui::Ui) {
        ui.strong("Image tip");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Import…").clicked() {
                if let Some(path) = self
                    .file_dialog()
                    .add_filter(
                        "Brush tip",
                        &["png", "jpg", "jpeg", "webp", "tif", "tiff", "bmp"],
                    )
                    .pick_file()
                {
                    self.apply_tip(file_tip(&path));
                }
            }
            let source = self.document.selected_layer().and_then(|l| l.as_raster());
            if ui
                .add_enabled(source.is_some(), egui::Button::new("From layer"))
                .on_hover_text("Use the selected image layer before transforms, masks and effects")
                .clicked()
            {
                if let Some(p) = source {
                    self.apply_tip(make_tip(p.width(), p.height(), p.as_raw()));
                }
            }
            if ui
                .add_enabled(
                    self.brush_settings.texture.mask.is_some(),
                    egui::Button::new("Clear"),
                )
                .clicked()
            {
                self.brush_settings.texture.mask = None;
            }
        });
        let t = &mut self.brush_settings.texture;
        if let Some(mask) = &t.mask {
            let (w, h) = mask.dimensions();
            ui.weak(format!("{w} × {h} px tip · Adjust shape in Tip"));
        } else {
            ui.weak("Use transparency or a dark mark on white.");
        }
        ui.separator();
        ui.add(
            egui::Slider::new(&mut t.grain, 0..=100)
                .suffix("%")
                .text("Grain"),
        )
        .on_hover_text("Break up the ink with a texture fixed to the layer");
        ui.add_enabled(
            t.grain > 0,
            egui::Slider::new(&mut t.grain_size, 1..=16)
                .suffix(" px")
                .text("Grain size"),
        );
        ui.add(
            egui::Slider::new(&mut t.scatter, 0..=300)
                .suffix("%")
                .text("Scatter"),
        )
        .on_hover_text("Maximum distance from the stroke as a percentage of brush size");
        ui.add(
            egui::Slider::new(&mut t.size_jitter, 0..=100)
                .suffix("%")
                .text("Size jitter"),
        );
        ui.add_enabled(
            t.mask.is_some() || self.stroke_options.tip.roundness < 100,
            egui::Slider::new(&mut t.angle_jitter, 0..=180)
                .suffix("°")
                .text("Angle jitter"),
        );
        ui.weak("Set pen pressure in Stroke.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ActiveTool;
    use oxylayer_core::{PixelBuffer, Rgba8};
    use oxylayer_io::{ImageCodec, Project, ProjectFile};

    #[test]
    fn file_tip_uses_alpha_and_round_trips_painted_pixels_without_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tip.png");
        let mut image = PixelBuffer::new(4, 2);
        image.set_pixel(0, 0, Rgba8::WHITE);
        image.set_pixel(1, 0, Rgba8::new(0, 0, 0, 128));
        ImageCodec::save_png(&image, &path).unwrap();
        let mut app = OxyLayerApp::new(None);
        app.replace_project(Project::from_image("Paper", PixelBuffer::new(24, 24)), None);
        app.choose_tool(ActiveTool::Brush);
        app.brush_settings.size = 4.;
        app.brush_settings.color = Rgba8::BLUE;
        let before = app.snapshot();
        app.apply_tip(file_tip(&path));
        std::fs::remove_file(path).unwrap();
        assert_eq!(app.snapshot(), before);
        assert!(!app.history.can_undo());
        app.paint_at(glam::Vec2::splat(12.));
        let pixels = app.document.composite();
        assert_eq!(pixels.get_pixel(10, 11), Some(Rgba8::BLUE));
        assert_eq!(pixels.get_pixel(11, 11).unwrap().a, 128);
        assert_eq!(pixels.get_pixel(10, 12).unwrap().a, 0);
        let file = dir.path().join("Ink.oxy");
        ProjectFile::save_project(&app.snapshot(), &file).unwrap();
        let opened = ProjectFile::load_project(&file).unwrap();
        let png = dir.path().join("Ink.png");
        ImageCodec::save_png(&opened.effects.render(&opened.document), &png).unwrap();
        assert_eq!(ImageCodec::load_image(png).unwrap(), pixels);
        app.travel_history(false);
        assert_eq!(app.snapshot(), before);
    }

    #[test]
    fn opaque_tips_use_dark_marks_preserve_aspect_and_limit_resolution() {
        let tip = make_tip(2, 1, &[0, 0, 0, 255, 255, 255, 255, 255]).unwrap();
        assert_eq!(tip, TipMask::new(2, 1, vec![255, 0]).unwrap());
        let large = PixelBuffer::filled(1024, 512, Rgba8::BLACK);
        assert_eq!(
            make_tip(1024, 512, large.as_raw()).unwrap().dimensions(),
            (256, 128)
        );
        assert!(make_tip(1, 1, &[255; 4]).is_err());
        assert!(make_tip(1, 1, &[0; 4]).is_err());
        assert!(make_tip(1, 4097, &[]).is_err());
    }

    #[test]
    fn unreadable_or_oversized_tips_leave_the_previous_brush_intact() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.png");
        let mut app = OxyLayerApp::new(None);
        app.apply_tip(make_tip(1, 1, &[0, 0, 0, 255]));
        let before = app.brush_settings.clone();
        std::fs::write(&path, b"Not an image").unwrap();
        app.apply_tip(file_tip(&path));
        assert_eq!(app.brush_settings, before);
        assert!(app.status_message.starts_with("Could not create brush tip"));
        ImageCodec::save_png(&PixelBuffer::filled(4097, 1, Rgba8::BLUE), &path).unwrap();
        assert!(file_tip(&path).is_err());
    }
}
