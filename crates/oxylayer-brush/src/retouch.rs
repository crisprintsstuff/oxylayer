//! Sample an immutable image for the duration of a retouch stroke.
use super::{radial_falloff, visit_segment, BrushSettings};
use glam::{Affine2, Vec2, Vec3};
use oxylayer_core::{BlendMode, PixelBuffer, Rgba8};

/// Offsets point from the destination to the source, in layer pixels.
#[derive(Clone, Copy, Debug)]
pub enum RetouchMode {
    Clone(Vec2),
    Heal(Vec2),
    Repair,
}

struct Samples {
    pixels: PixelBuffer,
    from_layer: Affine2,
}

fn rgb(c: Rgba8) -> Vec3 {
    Vec3::new(c.r as f32, c.g as f32, c.b as f32)
}

impl Samples {
    fn at(&self, point: Vec2) -> Option<Rgba8> {
        let p = self.from_layer.transform_point2(point);
        if p.min_element() < 0. || !p.is_finite() {
            return None;
        }
        self.pixels
            .get_pixel(p.x as u32, p.y as u32)
            .filter(|p| p.a != 0)
    }

    // Estimate the color shift from pairs around the perimeter. Excluding
    // the interior prevents the defect itself from tinting the repair.
    fn patch(&self, center: Vec2, radius: f32, mode: RetouchMode) -> Option<(Vec2, Vec3)> {
        if let RetouchMode::Clone(offset) = mode {
            return Some((offset, Vec3::ZERO));
        }
        let directions = std::array::from_fn::<_, 16, _>(|i| {
            Vec2::from_angle(i as f32 * std::f32::consts::TAU / 16.)
        });
        let rim = directions.map(|v| {
            let p = center + v * (radius + 0.5);
            (p, self.at(p))
        });
        let differences = |offset: Vec2| {
            rim.iter().filter_map(move |(point, dest)| {
                Some(rgb((*dest)?) - rgb(self.at(*point + offset)?))
            })
        };
        let offset = if let RetouchMode::Heal(offset) = mode {
            offset
        } else {
            // Score a bounded set of non-overlapping patches. Penalize
            // candidates with missing samples at an edge or transparency.
            let mut best = None;
            let mut score = f32::INFINITY;
            for distance in [2.25, 3.5] {
                for v in directions {
                    let offset = (v * (radius * distance + 1.)).round();
                    if self.at(center + offset).is_none() {
                        continue;
                    }
                    let mut count = 0;
                    let mut error = 0.;
                    for diff in differences(offset) {
                        count += 1;
                        error += diff.length_squared();
                    }
                    if count >= 4 {
                        let cost = error / count as f32 + (16 - count) as f32 * 1024.;
                        if cost < score {
                            best = Some(offset);
                            score = cost;
                        }
                    }
                }
            }
            best?
        };

        // A strong edge crossing a few samples must not tint the entire
        // patch. Use the per-channel median of the paired differences.
        let mut values = [Vec3::ZERO; 16];
        let mut count = 0;
        for diff in differences(offset) {
            values[count] = diff;
            count += 1;
        }
        let mut shift = Vec3::ZERO;
        if count > 0 {
            for channel in 0..3 {
                values[..count].sort_unstable_by(|a, b| a[channel].total_cmp(&b[channel]));
                shift[channel] =
                    (values[count / 2][channel] + values[(count - 1) / 2][channel]) * 0.5;
            }
        }
        Some((offset, shift))
    }
}

pub struct RetouchStroke {
    original: PixelBuffer,
    samples: Samples,
    mode: RetouchMode,
    settings: BrushSettings,
    previous: Option<Vec2>,
    residual: f32,
    strength: Vec<u8>,
    lock_alpha: bool,
}

impl RetouchStroke {
    /// Pass a visible composite and layer-to-canvas transform to paint onto
    /// a separate layer. By default the stroke samples the target itself.
    pub fn new(
        target: &PixelBuffer,
        visible: Option<(PixelBuffer, Affine2)>,
        mode: RetouchMode,
        settings: &BrushSettings,
    ) -> Self {
        let (pixels, from_layer) = visible.unwrap_or_else(|| (target.clone(), Affine2::IDENTITY));
        Self {
            original: target.clone(),
            samples: Samples { pixels, from_layer },
            mode,
            settings: settings.clone(),
            previous: None,
            residual: 0.,
            strength: vec![0; target.pixel_count()],
            lock_alpha: false,
        }
    }

    pub fn with_alpha_lock(mut self, locked: bool) -> Self {
        self.lock_alpha = locked;
        self
    }

    /// Suspend interpolation when the pointer leaves the layer.
    pub fn pause(&mut self) {
        self.previous = None;
        self.residual = 0.;
    }

    pub fn paint(
        &mut self,
        target: &mut PixelBuffer,
        position: Vec2,
        coverage: impl Fn(Vec2) -> f32,
    ) -> bool {
        if (target.width(), target.height()) != (self.original.width(), self.original.height())
            || !position.is_finite()
            || position.min_element() < 0.
            || position.x >= target.width() as f32
            || position.y >= target.height() as f32
        {
            self.pause();
            return false;
        }
        let Some(previous) = self.previous.replace(position) else {
            return self.stamp(target, position, &coverage);
        };
        if previous == position {
            return false;
        }
        let mut residual = self.residual;
        let changed = visit_segment(
            previous,
            position,
            &self.settings.clone(),
            &mut residual,
            |p| self.stamp(target, p, &coverage),
        );
        self.residual = residual;
        changed
    }

    fn stamp(
        &mut self,
        target: &mut PixelBuffer,
        position: Vec2,
        coverage: &impl Fn(Vec2) -> f32,
    ) -> bool {
        let center = position.floor() + 0.5;
        let radius = self.settings.size * 0.5;
        let Some((offset, shift)) = self.samples.patch(center, radius, self.mode) else {
            return false;
        };
        let falloff = radial_falloff(radius, self.settings.hardness);
        let mut changed = false;
        let min = (center - radius).floor().max(Vec2::ZERO).as_uvec2();
        let max = (center + radius).ceil().as_uvec2();
        for y in min.y..max.y.min(target.height()) {
            for x in min.x..max.x.min(target.width()) {
                let p = Vec2::new(x as f32, y as f32) + 0.5;
                let weight = falloff(p.distance(center));
                if weight <= 0. {
                    continue;
                }
                // Blend once against the original even where dabs overlap.
                let index = y as usize * target.width() as usize + x as usize;
                let alpha = (255. * weight * self.settings.opacity * coverage(p)).round() as u8;
                if alpha <= self.strength[index] {
                    continue;
                }
                let Some(src) = self.samples.at(p + offset) else {
                    continue;
                };
                self.strength[index] = alpha;
                let color = (rgb(src) + shift).round();
                let sample = Rgba8::new(color.x as u8, color.y as u8, color.z as u8, src.a);
                let dst = self.original.get_pixel(x, y).unwrap();
                let next =
                    BlendMode::Normal.paint(dst, sample, alpha as f32 / 255., self.lock_alpha);
                if target.get_pixel(x, y) != Some(next) {
                    target.set_pixel(x, y, next);
                    changed = true;
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;

    fn settings(size: f32) -> BrushSettings {
        BrushSettings {
            size,
            hardness: 1.,
            ..Default::default()
        }
    }

    #[test]
    fn clone_does_not_feed_back_or_build_up_opacity() {
        let mut image = PixelBuffer::filled(16, 4, Rgba8::BLACK);
        image.set_pixel(1, 1, Rgba8::WHITE);
        let mut brush = settings(3.);
        brush.opacity = 0.5;
        let mut stroke =
            RetouchStroke::new(&image, None, RetouchMode::Clone(vec2(-2., 0.)), &brush);
        assert!(stroke.paint(&mut image, vec2(3., 1.), |_| 1.));
        stroke.paint(&mut image, vec2(12., 1.), |_| 1.);
        stroke.paint(&mut image, vec2(3., 1.), |_| 1.);
        assert_eq!(image.get_pixel(3, 1), Some(Rgba8::rgb(128, 128, 128)));
        assert_eq!(image.get_pixel(5, 1), Some(Rgba8::BLACK));
    }

    #[test]
    fn clone_skips_missing_and_transparent_samples_and_scales_alpha() {
        let mut image = PixelBuffer::new(12, 4);
        image.set_pixel(1, 1, Rgba8::new(255, 0, 0, 128));
        image.set_pixel(5, 1, Rgba8::BLUE);
        let mut stroke = RetouchStroke::new(
            &image,
            None,
            RetouchMode::Clone(vec2(-3., 0.)),
            &settings(5.),
        );
        assert!(stroke.paint(&mut image, vec2(4., 1.), |_| 0.5));
        assert_eq!(image.get_pixel(2, 1), Some(Rgba8::TRANSPARENT));
        assert_eq!(image.get_pixel(4, 1), Some(Rgba8::new(255, 0, 0, 64)));
        assert_eq!(image.get_pixel(5, 1), Some(Rgba8::BLUE));
    }

    #[test]
    fn healing_preserves_detail_and_matches_destination_rim() {
        let mut image = PixelBuffer::filled(40, 20, Rgba8::rgb(80, 70, 120));
        for y in 0..20 {
            for x in 20..40 {
                image.set_pixel(x, y, Rgba8::rgb(180, 130, 100));
            }
        }
        // A bright stripe crossing the sample rim must not cause a dark halo.
        for y in 0..20 {
            image.set_pixel(11, y, Rgba8::WHITE);
        }
        image.set_pixel(10, 10, Rgba8::rgb(90, 60, 140));
        image.set_pixel(30, 10, Rgba8::BLACK);
        let mut stroke = RetouchStroke::new(
            &image,
            None,
            RetouchMode::Heal(vec2(-20., 0.)),
            &settings(8.),
        );
        assert!(stroke.paint(&mut image, vec2(30., 10.), |_| 1.));
        assert_eq!(image.get_pixel(30, 10), Some(Rgba8::rgb(190, 120, 120)));
        assert_eq!(image.get_pixel(29, 10), Some(Rgba8::rgb(180, 130, 100)));
    }

    #[test]
    fn repair_keeps_a_straight_edge_running_through_a_spot() {
        let mut image = PixelBuffer::filled(64, 64, Rgba8::WHITE);
        for y in 0..64 {
            for x in 0..32 {
                image.set_pixel(x, y, Rgba8::BLACK);
            }
        }
        let clean = image.clone();
        image.set_pixel(31, 32, Rgba8::RED);
        image.set_pixel(32, 32, Rgba8::RED);
        let mut stroke = RetouchStroke::new(&image, None, RetouchMode::Repair, &settings(8.));
        assert!(stroke.paint(&mut image, vec2(32., 32.), |_| 1.));
        assert_eq!(image, clean);
    }

    #[test]
    fn repair_needs_a_usable_patch() {
        let mut image = PixelBuffer::filled(4, 4, Rgba8::RED);
        image.set_pixel(2, 2, Rgba8::BLACK);
        let mut stroke = RetouchStroke::new(&image, None, RetouchMode::Repair, &settings(20.));
        assert!(!stroke.paint(&mut image, vec2(2., 2.), |_| 1.));
    }
}
