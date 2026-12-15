//! Raster and mask fills. Geometry and selections use canvas coordinates,
//! while color matching uses original, unfiltered layer pixels.
use crate::{BlendMode, PixelBuffer, Rgba8, Selection};
use glam::{Affine2, Vec2};
use oxylayer_vector::{GradientKind, Spread};
use rayon::prelude::*;

#[derive(Clone, Copy)]
pub enum Fill {
    Solid,
    Bucket {
        seed: Vec2,
        tolerance: u8,
        contiguous: bool,
    },
    Gradient {
        points: [Vec2; 2],
        kind: GradientKind,
        spread: Spread,
        reverse: bool,
    },
}

#[derive(Clone, Copy)]
pub struct Paint {
    pub fill: Fill,
    pub start: Rgba8,
    pub end: Rgba8,
    pub opacity: f32,
    /// On masks interpolate coverage toward the source alpha. On images
    /// composite the source over the existing color.
    pub mask: bool,
    pub lock_alpha: bool,
}

impl Paint {
    pub fn apply(
        &self,
        pixels: &mut PixelBuffer,
        transform: Affine2,
        selection: Option<&Selection>,
    ) -> bool {
        let width = pixels.width() as usize;
        if width == 0
            || !self.opacity.is_finite()
            || self.opacity <= 0.
            || !transform.is_finite()
            || transform.matrix2.determinant().abs() < 1e-12
        {
            return false;
        }
        let world =
            |x: u32, y: u32| transform.transform_point2(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
        let coverage = |x, y| selection.map_or(255, |s| s.sample(world(x, y)));
        let mut region = None;
        let mut axis = Vec2::ZERO;
        if let Fill::Bucket {
            seed,
            tolerance,
            contiguous,
        } = self.fill
        {
            let p = transform.inverse().transform_point2(seed);
            if !p.is_finite()
                || p.min_element() < 0.
                || selection.is_some_and(|s| s.sample(seed) == 0)
            {
                return false;
            }
            region = Selection::matching(
                pixels,
                [p.x as u32, p.y as u32],
                tolerance,
                contiguous,
                self.mask,
                coverage,
            );
            if region.is_none() {
                return false;
            }
        } else if let Fill::Gradient { points: [a, b], .. } = self.fill {
            let delta = b - a;
            let length = delta.length_squared();
            if !length.is_finite() || length < 1e-8 {
                return false;
            }
            axis = delta / length;
        }
        pixels
            .as_raw_mut()
            .par_chunks_exact_mut(width * 4)
            .enumerate()
            .map(|(y, row)| {
                let mut changed = false;
                for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let alpha = region.as_ref().map_or_else(
                        || coverage(x as u32, y as u32),
                        |s| s.alpha()[y * width + x],
                    );
                    if alpha == 0 {
                        continue;
                    }
                    let amount = alpha as f32 / 255. * self.opacity.min(1.);
                    let source = if let Fill::Gradient {
                        points,
                        kind,
                        spread,
                        reverse,
                    } = self.fill
                    {
                        let delta = world(x as u32, y as u32) - points[0];
                        let t = gradient_position(delta, axis, kind, spread);
                        let t = if reverse { 1. - t } else { t };
                        let a = self.start.to_array();
                        let b = self.end.to_array();
                        Rgba8::from_array(std::array::from_fn(|i| {
                            (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8
                        }))
                    } else {
                        self.start
                    };
                    let before = Rgba8::from_array(*px);
                    let next = if self.mask {
                        Rgba8 {
                            a: (before.a as f32 + (source.a as f32 - before.a as f32) * amount)
                                .round() as u8,
                            ..before
                        }
                    } else if source.a == 0 {
                        continue;
                    } else if !self.lock_alpha && amount == 1. && source.a == 255 {
                        source
                    } else {
                        BlendMode::Normal.paint(before, source, amount, self.lock_alpha)
                    };
                    if before != next {
                        *px = next.to_array();
                        changed = true;
                    }
                }
                changed
            })
            .reduce(|| false, |a, b| a || b)
    }
}

fn gradient_position(delta: Vec2, axis: Vec2, kind: GradientKind, spread: Spread) -> f32 {
    let t = match kind {
        GradientKind::Linear => delta.dot(axis),
        GradientKind::Radial => (delta.length_squared() * axis.length_squared()).sqrt(),
        GradientKind::Angular => {
            axis.perp_dot(delta)
                .atan2(axis.dot(delta))
                .rem_euclid(std::f32::consts::TAU)
                / std::f32::consts::TAU
        }
    };
    match spread {
        Spread::Pad => t.clamp(0., 1.),
        Spread::Repeat => t.rem_euclid(1.),
        Spread::Reflect => 1. - (t.rem_euclid(2.) - 1.).abs(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;

    fn paint(fill: Fill) -> Paint {
        Paint {
            fill,
            start: Rgba8::BLACK,
            end: Rgba8::WHITE,
            mask: false,
            lock_alpha: false,
            opacity: 1.,
        }
    }

    #[test]
    fn selected_islands_block_flood_even_on_a_mirrored_layer() {
        let mut stencil = PixelBuffer::filled(5, 1, Rgba8::WHITE);
        stencil.set_pixel(2, 0, Rgba8::BLACK);
        let selection = Selection::wand(&stencil, 0, 0, 0, false).unwrap();
        let mirror = Affine2::from_scale_angle_translation(vec2(-1., 1.), 0., vec2(5., 0.));
        for contiguous in [true, false] {
            let bucket = paint(Fill::Bucket {
                seed: Vec2::splat(0.5),
                tolerance: 0,
                contiguous,
            });
            let mut buffer = PixelBuffer::new(5, 1);
            buffer.set_pixel(3, 0, Rgba8::new(11, 42, 133, 0));
            assert!(bucket.apply(&mut buffer, mirror, Some(&selection)));
            for x in 0..5 {
                let filled = x > 2 || (x < 2 && !contiguous);
                assert_eq!(
                    buffer.get_pixel(x, 0).unwrap().a,
                    if filled { 255 } else { 0 }
                );
            }
        }
    }

    #[test]
    fn mask_bucket_compares_only_alpha_and_preserves_color() {
        let mut buffer = PixelBuffer::filled(3, 1, Rgba8::WHITE);
        buffer.set_pixel(1, 0, Rgba8::BLUE);
        buffer.set_pixel(2, 0, Rgba8::TRANSPARENT);
        let mut bucket = paint(Fill::Bucket {
            seed: Vec2::splat(0.5),
            tolerance: 0,
            contiguous: true,
        });
        bucket.mask = true;
        bucket.start = Rgba8::TRANSPARENT;
        bucket.opacity = 0.5;
        assert!(bucket.apply(&mut buffer, Affine2::IDENTITY, None));
        assert_eq!(
            buffer.get_pixel(1, 0),
            Some(Rgba8 {
                a: 128,
                ..Rgba8::BLUE
            })
        );
        assert_eq!(buffer.get_pixel(2, 0), Some(Rgba8::TRANSPARENT));
    }

    #[test]
    fn feather_is_applied_once_and_protected_seeds_are_no_ops() {
        let mut stencil = PixelBuffer::new(7, 1);
        stencil.set_pixel(3, 0, Rgba8::WHITE);
        let mut selection = Selection::wand(&stencil, 3, 0, 0, true).unwrap();
        selection.feather(1);
        let mut buffer = PixelBuffer::new(7, 1);
        let bucket = |x| {
            paint(Fill::Bucket {
                seed: vec2(x, 0.5),
                tolerance: 100,
                contiguous: false,
            })
        };
        assert!(!bucket(0.5).apply(&mut buffer, Affine2::IDENTITY, Some(&selection)));
        assert!(!bucket(7.5).apply(&mut buffer, Affine2::IDENTITY, None));
        assert!(bucket(3.5).apply(&mut buffer, Affine2::IDENTITY, Some(&selection)));
        let alpha = buffer.get_pixel(2, 0).unwrap().a;
        assert!((1..255).contains(&alpha));
        assert_eq!(alpha, selection.sample(vec2(2.5, 0.5)));
    }

    #[test]
    fn linear_endpoints_follow_canvas_space_and_reverse() {
        let mut buffer = PixelBuffer::new(3, 1);
        let gradient = paint(Fill::Gradient {
            points: [vec2(5.5, 1.5), vec2(7.5, 1.5)],
            kind: GradientKind::Linear,
            spread: Spread::Pad,
            reverse: true,
        });
        let offset = Affine2::from_translation(vec2(5., 1.));
        assert!(gradient.apply(&mut buffer, offset, None));
        assert_eq!(buffer.get_pixel(0, 0), Some(Rgba8::WHITE));
        assert_eq!(buffer.get_pixel(1, 0), Some(Rgba8::new(128, 128, 128, 255)));
        assert_eq!(buffer.get_pixel(2, 0), Some(Rgba8::BLACK));
        assert!(!gradient.apply(&mut buffer, offset, None));
        let mut invalid = gradient;
        invalid.fill = Fill::Gradient {
            points: [Vec2::ZERO; 2],
            kind: GradientKind::Linear,
            spread: Spread::Pad,
            reverse: false,
        };
        assert!(!invalid.apply(&mut buffer, offset, None));
    }

    #[test]
    fn gradient_distances_and_spread() {
        use GradientKind::*;
        use Spread::*;
        assert_eq!(
            gradient_position(vec2(0., 3.), Vec2::X * 0.5, Radial, Pad),
            1.
        );
        assert_eq!(
            gradient_position(vec2(0., 3.), Vec2::X * 0.5, Radial, Reflect),
            0.5
        );
        assert_eq!(
            gradient_position(vec2(-0.25, 2.), Vec2::X, Linear, Repeat),
            0.75
        );
        assert_eq!(gradient_position(Vec2::Y, Vec2::X, Angular, Pad), 0.25);
        assert_eq!(gradient_position(Vec2::X, Vec2::Y, Angular, Pad), 0.75);
    }
}
