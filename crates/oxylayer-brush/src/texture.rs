//! Image tips, layer-space grain and repeatable per-dab variation.
use super::BrushTip;
use glam::{vec2, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipMask {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl TipMask {
    pub const MAX_SIDE: u32 = 256;

    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Option<Arc<Self>> {
        let mask = Self {
            width,
            height,
            pixels,
        };
        (mask.valid() && mask.has_coverage()).then(|| Arc::new(mask))
    }

    /// Check once on import, outside the per-dab rendering path.
    pub fn has_coverage(&self) -> bool {
        self.pixels.iter().any(|v| *v != 0)
    }

    fn valid(&self) -> bool {
        (1..=Self::MAX_SIDE).contains(&self.width)
            && (1..=Self::MAX_SIDE).contains(&self.height)
            && self.pixels.len() == (self.width * self.height) as usize
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The square [-1, 1] in local coordinates maps to the full image,
    /// including the corners. Interpolate coverage between pixel centers.
    pub(super) fn weight(&self, local: Vec2) -> f32 {
        if local.abs().max_element() > 1. {
            return 0.;
        }
        let size = vec2(self.width as f32, self.height as f32);
        let p = ((local + 1.) * size * 0.5 - 0.5).clamp(Vec2::ZERO, size - 1.);
        let a = p.as_uvec2();
        let b = p.ceil().as_uvec2();
        let t = p.fract();
        let at = |x, y| self.pixels[(y * self.width + x) as usize] as f32;
        let row = |y| at(a.x, y) * (1. - t.x) + at(b.x, y) * t.x;
        (row(a.y) * (1. - t.y) + row(b.y) * t.y) / 255.
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Texture {
    pub mask: Option<Arc<TipMask>>,
    pub grain: u8,
    pub grain_size: u8,
    /// Maximum offset as a percentage of the original dab diameter.
    pub scatter: u16,
    pub size_jitter: u8,
    /// Maximum rotation in either direction, in degrees.
    pub angle_jitter: u8,
}

impl Default for Texture {
    fn default() -> Self {
        Self {
            mask: None,
            grain: 0,
            grain_size: 1,
            scatter: 0,
            size_jitter: 0,
            angle_jitter: 0,
        }
    }
}

impl Texture {
    pub fn valid(&self) -> bool {
        self.mask.as_ref().is_none_or(|m| m.valid())
            && self.grain <= 100
            && (1..=16).contains(&self.grain_size)
            && self.scatter <= 300
            && self.size_jitter <= 100
            && self.angle_jitter <= 180
    }

    pub fn axes(&self, tip: BrushTip, diameter: f32) -> (Vec2, Vec2) {
        let (mut x, mut y) = tip.axes(diameter);
        if let Some(m) = &self.mask {
            let longest = m.width.max(m.height).max(1) as f32;
            x *= m.width as f32 / longest;
            y *= m.height as f32 / longest;
        }
        (x, y)
    }

    // The grain stays fixed under the stroke. A second pass builds on the
    // same grain instead of filling the gaps with a new noise pattern.
    pub(super) fn paper(&self, x: u32, y: u32) -> f32 {
        if self.grain == 0 {
            return 1.;
        }
        let step = self.grain_size.max(1) as u32;
        let noise = |i: u32, j: u32| {
            unit(mix(i.wrapping_mul(0x9e3779b9)
                ^ j.wrapping_mul(0x85ebca6b)
                ^ 0x357f12))
        };
        let fine = noise(x, y);
        let coarse = noise(x / step, y / step);
        let value = (1.5 * (0.8 * coarse + 0.2 * fine) - 0.25).clamp(0., 1.);
        1. - self.grain as f32 * 0.01 * (1. - value)
    }

    /// Randomness advances per brush mark, independent of frame timing.
    pub(super) fn vary(
        &self,
        seed: &mut u32,
        center: &mut Vec2,
        diameter: &mut f32,
        tip: &mut BrushTip,
    ) {
        let mut random = || {
            *seed = seed.wrapping_add(0x9e3779b9);
            unit(mix(*seed))
        };
        if self.scatter > 0 {
            let radius = *diameter * self.scatter as f32 * 0.01 * random().sqrt();
            *center += Vec2::from_angle(random() * std::f32::consts::TAU) * radius;
        }
        if self.size_jitter > 0 {
            *diameter = (*diameter * (1. - random() * self.size_jitter as f32 * 0.01)).max(1.);
        }
        if self.angle_jitter > 0 {
            let angle = ((2. * random() - 1.) * self.angle_jitter as f32).round() as i16;
            tip.angle = tip.angle.saturating_add(angle);
        }
    }
}

fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}

fn unit(bits: u32) -> f32 {
    (bits >> 8) as f32 / 16_777_216.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BrushSettings, BrushStroke, StrokeInk, StrokeOptions};
    use oxylayer_core::{PixelBuffer, Rgba8};

    #[test]
    fn mask_keeps_corners_rotates_and_uses_alpha_with_selection() {
        let texture = Texture {
            mask: TipMask::new(4, 2, vec![255, 0, 0, 128, 0, 0, 0, 0]),
            ..Default::default()
        };
        let b = BrushSettings {
            texture,
            size: 4.,
            color: Rgba8::RED,
            ..Default::default()
        };
        let mut layer = PixelBuffer::new(10, 10);
        let mut ink = StrokeInk::new(
            &layer,
            BrushTip {
                roundness: 100,
                angle: 90,
            },
        );
        ink.stamp(&mut layer, Vec2::splat(5.), &b, |_| 0.5);
        assert_eq!(layer.get_pixel(5, 3).unwrap().a, 128);
        assert_eq!(layer.get_pixel(5, 6).unwrap().a, 64);
        assert_eq!(layer.get_pixel(4, 3).unwrap().a, 0);
        assert_eq!(layer.get_pixel(6, 4).unwrap().a, 0);
        let mut eraser = b;
        eraser.is_eraser = true;
        let mut ink = StrokeInk::new(
            &layer,
            BrushTip {
                roundness: 100,
                angle: 90,
            },
        );
        ink.stamp(&mut layer, Vec2::splat(5.), &eraser, |_| 1.);
        assert_eq!(layer.get_pixel(5, 3).unwrap().a, 0);
    }

    #[test]
    fn paper_is_fixed_to_pixels_across_dabs_and_gestures() {
        let mut b = BrushSettings {
            size: 24.,
            hardness: 1.,
            ..Default::default()
        };
        b.texture.grain = 100;
        b.texture.grain_size = 3;
        let render = |origin, seed| {
            let mut layer = PixelBuffer::new(32, 32);
            let mut ink = StrokeInk::with_seed(&layer, BrushTip::default(), seed);
            ink.stamp(&mut layer, origin, &b, |_| 1.);
            layer
        };
        let a = render(Vec2::splat(14.), 1);
        let b = render(Vec2::splat(18.), 2);
        let mut levels = std::collections::HashSet::new();
        for x in 12..20 {
            for y in 12..20 {
                assert_eq!(a.get_pixel(x, y), b.get_pixel(x, y));
                levels.insert(a.get_pixel(x, y).unwrap().a);
            }
        }
        assert!(levels.len() > 10);
    }

    #[test]
    fn scatter_and_jitter_are_seeded_bounded_and_do_not_move_the_path() {
        let texture = Texture {
            scatter: 120,
            size_jitter: 50,
            angle_jitter: 45,
            ..Default::default()
        };
        let run = |mut seed| {
            (0..100)
                .map(|_| {
                    let mut center = Vec2::ZERO;
                    let mut size = 10.;
                    let mut tip = BrushTip::default();
                    texture.vary(&mut seed, &mut center, &mut size, &mut tip);
                    assert!(center.length() <= 12.);
                    assert!((5. ..=10.).contains(&size));
                    assert!(tip.angle.abs() <= 45);
                    (center, size, tip)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(run(13), run(13));
        assert_ne!(run(13), run(14));
        let mut path = BrushStroke::new(
            BrushSettings {
                size: 10.,
                spacing: 1.,
                texture,
                ..Default::default()
            },
            Default::default(),
        );
        let mut positions = vec![];
        let mut stamp = |p, _: &BrushSettings| positions.push(p);
        path.sample(Vec2::ZERO, None, &mut stamp);
        path.sample(vec2(30., 0.), None, &mut stamp);
        path.finish(&mut stamp);
        assert_eq!(
            positions,
            vec![Vec2::ZERO, vec2(10., 0.), vec2(20., 0.), vec2(30., 0.)]
        );
    }

    #[test]
    fn pressure_modulates_texture_and_respects_size_floor() {
        let b = BrushSettings {
            size: 40.,
            texture: Texture {
                grain: 80,
                scatter: 120,
                ..Default::default()
            },
            ..Default::default()
        };
        let opts = StrokeOptions {
            pressure_size: true,
            min_size: 25,
            pressure_grain: true,
            pressure_scatter: true,
            ..Default::default()
        };
        for (force, size, grain, scatter) in [
            (Some(0.), 10., 0, 0),
            (Some(0.5), 25., 40, 60),
            (None, 40., 80, 120),
        ] {
            let mut path = BrushStroke::new(b.clone(), opts);
            let mut seen = None;
            path.sample(Vec2::ZERO, force, &mut |_, b| {
                seen = Some((b.size, b.texture.grain, b.texture.scatter))
            });
            assert_eq!(seen, Some((size, grain, scatter)));
        }
    }
}
