mod texture;
pub use texture::{Texture, TipMask};
mod ink;
pub use ink::{BrushTip, StrokeInk, Symmetry};
mod stroke;
pub use stroke::{BrushStroke, StrokeOptions};
mod retouch;
pub use retouch::{RetouchMode, RetouchStroke};

use glam::Vec2;
use oxylayer_core::{PixelBuffer, Rgba8};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrushSettings {
    #[serde(default)]
    pub texture: Texture,
    pub size: f32,     // Diameter in pixels
    pub hardness: f32, // 0.0 (fuzzy airbrush) to 1.0 (crisp edge)
    pub opacity: f32,  // 0.0 to 1.0
    pub flow: f32,     // 0.0 to 1.0
    pub spacing: f32,  // Fraction of brush diameter (default ~0.15)
    pub color: Rgba8,
    pub is_eraser: bool,
}

impl Default for BrushSettings {
    fn default() -> Self {
        Self {
            texture: Texture::default(),
            size: 30.0,
            hardness: 0.8,
            opacity: 1.0,
            flow: 1.0,
            spacing: 0.15,
            color: Rgba8::BLACK,
            is_eraser: false,
        }
    }
}

pub struct BrushEngine;

impl BrushEngine {
    /// Renders a single radial brush stamp dab onto the target pixel buffer
    pub fn stamp(target: &mut PixelBuffer, center: Vec2, settings: &BrushSettings) {
        Self::stamp_with_coverage(target, center, settings, |_| 1.0);
    }

    pub fn stamp_with_coverage(
        target: &mut PixelBuffer,
        center: Vec2,
        settings: &BrushSettings,
        coverage: impl Fn(Vec2) -> f32,
    ) -> bool {
        BrushTip::default().apply(
            target,
            center,
            settings,
            &ink::PaintStyle::default(),
            |x, y, weight, pixel| {
                let pos = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                (
                    pixel,
                    weight * settings.opacity * settings.flow * coverage(pos),
                )
            },
        )
    }

    /// Interpolates continuous stamps along a line segment from `start` to `end`
    pub fn stroke_segment(
        target: &mut PixelBuffer,
        start: Vec2,
        end: Vec2,
        settings: &BrushSettings,
        residual_dist: &mut f32,
    ) {
        Self::segment_with_coverage(target, start, end, settings, residual_dist, |_| 1.0);
    }

    pub fn segment_with_coverage(
        target: &mut PixelBuffer,
        start: Vec2,
        end: Vec2,
        settings: &BrushSettings,
        residual_dist: &mut f32,
        coverage: impl Fn(Vec2) -> f32,
    ) -> bool {
        visit_segment(start, end, settings, residual_dist, |pos| {
            Self::stamp_with_coverage(target, pos, settings, &coverage)
        })
    }
}

fn radial_falloff(radius: f32, hardness: f32) -> impl Fn(f32) -> f32 {
    let inner = radius * hardness.clamp(0.0, 0.999);
    move |distance| {
        let t = ((distance - inner) / (radius - inner)).clamp(0., 1.);
        1. - t * t * (3. - 2. * t)
    }
}

fn visit_segment(
    start: Vec2,
    end: Vec2,
    settings: &BrushSettings,
    residual_dist: &mut f32,
    mut stamp: impl FnMut(Vec2) -> bool,
) -> bool {
    let mut changed = false;
    let delta = end - start;
    let dist = delta.length();
    let step = (settings.size * settings.spacing).max(1.0);

    if dist < 1e-4 {
        return stamp(start);
    }

    let dir = delta / dist;
    let mut travelled = step - *residual_dist;

    while travelled <= dist {
        let pos = start + dir * travelled;
        changed |= stamp(pos);
        travelled += step;
    }

    *residual_dist = dist - (travelled - step);
    changed
}
