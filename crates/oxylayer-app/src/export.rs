use crate::OxyLayerApp;
use eframe::egui;
use oxylayer_core::PixelBuffer;
use oxylayer_io::{ImageCodec, IoError};
use std::path::Path;

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Png,
    Jpeg,
    Webp,
    Svg,
}

pub(super) struct Export {
    format: Format,
    scale: f32,
    quality: u8,
    selection: bool,
    transparent: bool,
    matte: [u8; 3],
}

impl Default for Export {
    fn default() -> Self {
        Self {
            format: Format::Png,
            scale: 100.,
            quality: 90,
            selection: false,
            transparent: true,
            matte: [255; 3],
        }
    }
}

impl Export {
    fn dimensions(&self, w: u32, h: u32) -> (u32, u32) {
        let scaled = |n: u32| ((n as f32 * self.scale / 100.).round() as u32).max(1);
        (scaled(w), scaled(h))
    }

    fn flatten(&self) -> bool {
        self.format == Format::Jpeg || !self.transparent
    }

    fn write(&self, mut image: PixelBuffer, path: &Path, dpi: u16) -> Result<(), IoError> {
        let (w, h) = self.dimensions(image.width(), image.height());
        if (w, h) != (image.width(), image.height()) {
            image = image.resize_bilinear(w, h);
        }
        if self.flatten() {
            for p in image.as_raw_mut().as_chunks_mut::<4>().0 {
                let a = p[3] as u32;
                for (c, bg) in p[..3].iter_mut().zip(self.matte) {
                    *c = ((*c as u32 * a + bg as u32 * (255 - a) + 127) / 255) as u8;
                }
                p[3] = 255;
            }
        }
        match self.format {
            Format::Png => ImageCodec::save_png_with_dpi(&image, path, dpi),
            Format::Jpeg => ImageCodec::save_jpeg_with_dpi(&image, path, self.quality, Some(dpi)),
            Format::Svg => unreachable!("SVG exports the document directly"),
            Format::Webp => ImageCodec::save_webp(&image, path),
        }
    }
}

impl OxyLayerApp {
    pub(super) fn export_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut options) = self.export.take() else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::unique("export image")).show(ctx, |ui| {
            ui.set_width(334.);
            ui.heading("Export image");
            ui.label(format!(
                "{}  ·  {} × {} px",
                self.project_name(),
                self.document.width,
                self.document.height
            ));
            ui.separator();
            ui.horizontal(|ui| {
                for (format, name) in [
                    (Format::Png, "PNG"),
                    (Format::Jpeg, "JPEG"),
                    (Format::Webp, "WebP · lossless"),
                    (Format::Svg, "SVG"),
                ] {
                    ui.selectable_value(&mut options.format, format, name);
                }
            });
            let valid = if options.format == Format::Svg {
                ui.checkbox(&mut options.selection, "Selected layers only");
                ui.weak("Exports visible shapes and text as paths at canvas size. Use PNG for photos, masks, effects or blending.");
                !options.selection || self.document.selected_layer_id.is_some()
            } else {
                ui.add(
                    egui::Slider::new(&mut options.scale, 1.0..=400.)
                        .suffix("%")
                        .text("Scale"),
                );
                let (w, h) = options.dimensions(self.document.width, self.document.height);
                let valid = w.max(h) <= 32768 && w as u64 * h as u64 <= 100_000_000;
                ui.horizontal(|ui| {
                    ui.strong(format!("{w} × {h} px"));
                    if ui.button("Original size").clicked() {
                        options.scale = 100.;
                    }
                });
                if !valid {
                    ui.colored_label(
                        egui::Color32::LIGHT_RED,
                        "Reduce scale to 100 MP or less and 32,768 px per side.",
                    );
                }
                if options.format == Format::Jpeg {
                    ui.add(egui::Slider::new(&mut options.quality, 1..=100).text("Quality"));
                } else {
                    ui.checkbox(&mut options.transparent, "Keep transparency");
                }
                if options.flatten() {
                    ui.horizontal(|ui| {
                        ui.label("Background");
                        ui.color_edit_button_srgb(&mut options.matte);
                    });
                }
                ui.weak("Exports a flattened copy. Save your .oxy project to keep the layers.");
                valid
            };
            ui.separator();
            ui.horizontal(|ui| {
                let export = ui
                    .add_enabled(valid, egui::Button::new("Export…"))
                    .clicked();
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
                export
            })
            .inner
        });
        if modal.inner {
            let (label, ext) = match options.format {
                Format::Png => ("PNG image", "png"),
                Format::Jpeg => ("JPEG image", "jpg"),
                Format::Webp => ("WebP image", "webp"),
                Format::Svg => ("SVG artwork", "svg"),
            };
            if let Some(path) = self.choose_save_path(label, ext) {
                self.export_image(&options, &path);
                return;
            }
        }
        if !modal.should_close() {
            self.export = Some(options);
        }
    }
    pub(super) fn export_image(&mut self, options: &Export, path: &Path) {
        let result = if options.format == Format::Svg {
            ImageCodec::save_svg(&self.snapshot(), options.selection, path)
        } else {
            options.write(
                self.effects.render(&self.document),
                path,
                self.document.dpi.round().clamp(1., 9600.) as u16,
            )
        };
        self.status_message = match result {
            Ok(()) => format!("Exported {}", path.display()),
            Err(e) => format!("Could not export {}. {e}", path.display()),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxylayer_core::Rgba8;
    #[test]
    fn scaled_formats_and_matte_preserve_source() {
        let dir = tempfile::tempdir().unwrap();
        let src = PixelBuffer::filled(32, 16, Rgba8::new(255, 0, 0, 128));
        for (format, ext) in [
            (Format::Png, "png"),
            (Format::Webp, "webp"),
            (Format::Jpeg, "jpg"),
        ] {
            let file = dir.path().join(format!("export.{ext}"));
            let settings = Export {
                format,
                scale: 50.,
                matte: [0, 0, 255],
                ..Default::default()
            };
            settings.write(src.clone(), &file, 300).unwrap();
            let (opened, _) = ImageCodec::open_image(&file).unwrap();
            assert_eq!(
                opened.document.dpi,
                if format == Format::Webp { 72. } else { 300. }
            );
            let decoded = ImageCodec::load_image(file).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (16, 8));
            let p = decoded.get_pixel(0, 0).unwrap();
            if format == Format::Jpeg {
                assert!(p.r.abs_diff(128) < 4 && p.b.abs_diff(127) < 4 && p.a == 255);
            } else {
                assert_eq!(p, src.get_pixel(0, 0).unwrap());
            }
        }
    }
}
