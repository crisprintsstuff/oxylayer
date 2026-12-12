use oxylayer_core::{BlendMode, Document, Layer, PixelBuffer};
use oxylayer_filter::{gaussian_blur, vignette, ColorAdjustments};
use serde::{Deserialize, Serialize};

/// The layered document and the settings needed to reproduce its canvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    #[serde(flatten)]
    pub document: Document,
    #[serde(default)]
    pub effects: Effects,
}

impl Project {
    pub fn from_image(title: impl Into<String>, buffer: PixelBuffer) -> Self {
        let mut document = Document::new(title, buffer.width(), buffer.height());
        document.background_color = None;
        document.layers.clear();
        document.add_layer(Layer::new_raster(&document.title, buffer));
        Self {
            document,
            effects: Effects::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub vignette_enabled: bool,
    pub vignette_radius: f32,
    pub vignette_intensity: f32,
    pub vignette_falloff: f32,
    pub focus_enabled: bool,
    pub focus_blur: f32,
    pub focus_transition: f32,
    pub color_adjustments: ColorAdjustments,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            vignette_enabled: false,
            vignette_radius: 0.70,
            vignette_intensity: 0.50,
            vignette_falloff: 0.30,
            focus_enabled: false,
            focus_blur: 4.1,
            focus_transition: 0.80,
            color_adjustments: ColorAdjustments::default(),
        }
    }
}

impl Effects {
    /// Render the same pixels for the canvas and for image export.
    pub fn render(&self, document: &Document) -> PixelBuffer {
        self.render_scaled(document, 1.0)
    }

    /// A bounded preview for continuous gestures. Share the original pixels
    /// and scale each layer about the canvas origin, including its pivot.
    pub fn render_preview(&self, document: &Document, max_side: u32) -> PixelBuffer {
        let scale = max_side.max(1) as f32 / document.width.max(document.height) as f32;
        if scale >= 1.0 {
            return self.render(document);
        }
        let mut preview = document.clone();
        preview.width = ((document.width as f32 * scale).round() as u32).max(1);
        preview.height = ((document.height as f32 * scale).round() as u32).max(1);
        for layer in &mut preview.layers {
            if let Some(buffer) = layer.as_raster() {
                let mut pivot = layer.transform.pivot;
                pivot.x *= buffer.width() as f32;
                pivot.y *= buffer.height() as f32;
                layer.transform.translation = (layer.transform.translation + pivot) * scale - pivot;
                layer.transform.scale *= scale;
            }
        }
        self.render_scaled(&preview, scale)
    }

    fn render_scaled(&self, document: &Document, scale: f32) -> PixelBuffer {
        let mut composite = document.composite();
        if self.vignette_enabled && self.vignette_intensity > 0.01 {
            vignette(&mut composite, self.vignette_radius, self.vignette_falloff);
        }

        let blur = self.focus_blur.clamp(0.0, 20.0) * scale;
        if self.focus_enabled && blur > 0.1 {
            let blurred = gaussian_blur(&composite, blur);
            let (w, h) = (composite.width(), composite.height());
            let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
            let clear_radius = 160.0 * self.focus_transition * scale;
            for y in 0..h {
                let dy = y as f32 - cy;
                for x in 0..w {
                    let dx = x as f32 - cx;
                    let distance = (dx * dx + dy * dy).sqrt();
                    let weight = ((distance - clear_radius) / (80.0 * scale)).clamp(0.0, 1.0);
                    if weight > 0.0 {
                        let original = composite.get_pixel(x, y).unwrap().to_f32();
                        let filtered = blurred.get_pixel(x, y).unwrap().to_f32();
                        let blended = BlendMode::Normal.blend(original, filtered, weight);
                        composite.set_pixel(x, y, blended.to_rgba8());
                    }
                }
            }
        }

        if !self.color_adjustments.is_identity() {
            self.color_adjustments.apply_to_buffer(&mut composite);
        }
        composite
    }
}
