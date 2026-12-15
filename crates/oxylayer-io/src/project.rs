use oxylayer_core::{BlendMode, Document, Layer, PixelBuffer};
use oxylayer_filter::{apply_stack, gaussian_blur, ColorAdjustments, Effect, Filter};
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
        let mut document = Document::empty(title, buffer.width(), buffer.height());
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vignette_mix: Option<f32>,
    pub vignette_falloff: f32,
    pub focus_enabled: bool,
    pub focus_blur: f32,
    pub focus_transition: f32,
    pub color_adjustments: ColorAdjustments,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stack: Vec<Effect>,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            vignette_enabled: false,
            vignette_radius: 0.70,
            vignette_intensity: 0.50,
            vignette_mix: None,
            vignette_falloff: 0.30,
            focus_enabled: false,
            focus_blur: 4.1,
            focus_transition: 0.80,
            color_adjustments: ColorAdjustments::default(),
            stack: Vec::new(),
        }
    }
}

impl Effects {
    /// Earlier projects used intensity as a threshold. Preserve their output
    /// until the user explicitly edits the strength.
    pub fn vignette_strength(&self) -> f32 {
        self.vignette_mix
            .unwrap_or(if self.vignette_intensity > 0.01 {
                1.
            } else {
                0.
            })
    }

    /// Render the same pixels for the canvas and for image export.
    pub fn render(&self, document: &Document) -> PixelBuffer {
        self.render_scaled(document, 1.0)
    }

    /// A bounded preview for continuous gestures. Share the original pixels
    /// and scale each layer about the canvas origin, including its pivot.
    pub fn render_preview(&self, document: &Document, max_side: u32) -> PixelBuffer {
        let limit = max_side.max(1) as f32;
        let scale = (limit / document.width.max(document.height) as f32).min(1.);

        let mut preview = document.clone();
        Self::scale_preview(&mut preview, limit, scale);
        self.render_scaled(&preview, scale)
    }

    fn scale_preview(preview: &mut Document, limit: f32, scale: f32) {
        preview.width = ((preview.width as f32 * scale).round() as u32).max(1);
        preview.height = ((preview.height as f32 * scale).round() as u32).max(1);
        for layer in &mut preview.layers {
            let Some(size) = layer.transform_size() else {
                continue;
            };
            let (w, h) = (size.x, size.y);
            let mut pivot = layer.transform.pivot;
            pivot.x *= w;
            pivot.y *= h;
            let center = (layer.transform.translation + pivot) * scale;
            // Bound the cost of editing a large placed photo even on a small canvas.
            // Only the preview clone is downsampled. Keep the same world-space pivot.
            let ratio = limit / w.max(h);
            if let Some(buffer) = layer
                .as_raster()
                .filter(|_| ratio < 1.0 && layer.visible && layer.has_active_effects())
            {
                let nw = ((w * ratio).round() as u32).max(1);
                let nh = ((h * ratio).round() as u32).max(1);
                let mut small = buffer.resize_bilinear(nw, nh);
                layer.apply_effects(&mut small, ratio);
                layer.kind = oxylayer_core::LayerKind::Raster(small);
                layer.effects.clear();
                layer.adjustments = Default::default();
                layer.resize_mask(nw, nh);
                layer.transform.scale.x *= w / nw as f32;
                layer.transform.scale.y *= h / nh as f32;
                pivot.x = layer.transform.pivot.x * nw as f32;
                pivot.y = layer.transform.pivot.y * nh as f32;
            }
            if layer.mask_settings.unlinked {
                layer.mask_settings.placement = glam::Affine2::from_scale(glam::Vec2::splat(scale))
                    * layer.mask_settings.placement;
            }
            layer.transform.scale *= scale;
            layer.transform.translation = center - pivot;
        }
    }

    fn render_scaled(&self, document: &Document, scale: f32) -> PixelBuffer {
        self.finish(document.composite_scaled(scale), scale)
    }

    fn finish(&self, mut composite: PixelBuffer, scale: f32) -> PixelBuffer {
        if self.vignette_enabled {
            let vignette = Effect {
                enabled: true,
                mix: self.vignette_strength(),
                filter: Filter::Vignette {
                    radius: self.vignette_radius,
                    softness: self.vignette_falloff,
                },
            };
            apply_stack(&mut composite, &[vignette], scale);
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
        apply_stack(&mut composite, &self.stack, scale);
        composite
    }
}

/// One reduced-resolution backdrop, scoped to an interactive edit. Full
/// renders and exports never use this cache or its lower-resolution pixels.
#[derive(Default)]
pub struct PreviewCache {
    backdrop: Option<(Document, u32, PixelBuffer)>,
}

impl PreviewCache {
    pub fn render(&mut self, project: &Project, max_side: u32) -> PixelBuffer {
        let doc = &project.document;
        let Some(tree) = doc.layer_tree() else {
            return project.effects.render_preview(doc, max_side);
        };
        // A selected child can affect a whole group. Walk to its outermost
        // parent and include the clipping base if the root is itself clipped.
        let mut split = tree.iter().position(|s| s.included).unwrap_or(tree.len());
        if split < tree.len() {
            while let Some(parent) = tree[split].parent {
                split = parent;
            }
            if doc.layers[split].is_clipping_mask {
                split = tree[split].clip_base.unwrap_or(split);
            }
            split = tree[split].first;
        }
        if split == 0 {
            self.backdrop = None;
            return project.effects.render_preview(doc, max_side);
        }
        let limit = max_side.max(1) as f32;
        let scale = (limit / doc.width.max(doc.height) as f32).min(1.);
        let mut top = doc.clone();
        let layers = top.layers.split_off(split);
        // The key includes the canvas, complete lower layers, masks and
        // effects. Unchanged pixel buffers share storage across snapshots.
        if !self
            .backdrop
            .as_ref()
            .is_some_and(|(lower, size, _)| *size == max_side && lower == &top)
        {
            let mut reduced = top.clone();
            Effects::scale_preview(&mut reduced, limit, scale);
            self.backdrop = Some((top.clone(), max_side, reduced.composite_scaled(scale)));
        }
        let mut output = self.backdrop.as_ref().unwrap().2.clone();
        top.layers = layers;
        Effects::scale_preview(&mut top, limit, scale);
        top.composite_over(&mut output, scale);
        project.effects.finish(output, scale)
    }
}
