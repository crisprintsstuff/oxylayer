mod stroke;
pub use stroke::{BrushStroke, StrokeOptions};
mod retouch;
pub use retouch::{RetouchMode, RetouchStroke};

use glam::Vec2;
use oxylayer_core::{BlendMode, PixelBuffer, Rgba32F, Rgba8};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrushSettings {
    pub size: f32,     // Diameter in pixels
    pub hardness: f32, // 0.0 (fuzzy airbrush) to 1.0 (crisp edge)
    pub opacity: f32,  // 0.0 to 1.0
    pub flow: f32,     // 0.0 to 1.0
    pub spacing: f32,  // Fraction of brush radius (default ~0.15)
    pub color: Rgba8,
    pub is_eraser: bool,
}

impl Default for BrushSettings {
    fn default() -> Self {
        Self {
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
        let mut changed = false;
        let radius = settings.size * 0.5;
        if radius <= 0.0 {
            return false;
        }

        let min_x = (center.x - radius).floor().max(0.0) as u32;
        let max_x = (center.x + radius).ceil().min(target.width() as f32 - 1.0) as u32;
        let min_y = (center.y - radius).floor().max(0.0) as u32;
        let max_y = (center.y + radius).ceil().min(target.height() as f32 - 1.0) as u32;

        let falloff = radial_falloff(radius, settings.hardness);
        let brush_rgb = settings.color.to_f32();
        let dab_alpha = settings.opacity * settings.flow;

        for y in min_y..=max_y {
            let dy = y as f32 + 0.5 - center.y;
            for x in min_x..=max_x {
                let dx = x as f32 + 0.5 - center.x;
                let dist = (dx * dx + dy * dy).sqrt();

                if dist <= radius {
                    let effective_alpha = dab_alpha
                        * falloff(dist)
                        * coverage(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                    if effective_alpha > 0.0 {
                        let existing = target.get_pixel(x, y).unwrap();

                        let next = if settings.is_eraser {
                            Rgba8 {
                                a: (existing.a as f32 * (1. - effective_alpha)).round() as u8,
                                ..existing
                            }
                        } else {
                            BlendMode::Normal
                                .blend(
                                    existing.to_f32(),
                                    Rgba32F::new(brush_rgb.r, brush_rgb.g, brush_rgb.b, 1.),
                                    effective_alpha,
                                )
                                .to_rgba8()
                        };
                        if next != existing {
                            target.set_pixel(x, y, next);
                            changed = true;
                        }
                    }
                }
            }
        }
        changed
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
