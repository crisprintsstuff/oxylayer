//! Brush tip geometry and paint accumulated during a single pointer gesture.
use super::{radial_falloff, BrushSettings};
use glam::{vec2, Affine2, Vec2};
use oxylayer_core::{BlendMode, PixelBuffer, Rgba8};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrushTip {
    /// Minor axis as a percentage of the diameter.
    pub roundness: u8,
    /// Clockwise degrees in layer coordinates.
    pub angle: i16,
}

impl Default for BrushTip {
    fn default() -> Self {
        Self {
            roundness: 100,
            angle: 0,
        }
    }
}

impl BrushTip {
    /// Shared by the cursor and rasterizer, before the layer transform.
    pub fn axes(self, diameter: f32) -> (Vec2, Vec2) {
        let radius = diameter * 0.5;
        let minor = (radius * self.roundness.clamp(5, 100) as f32 / 100.)
            .max(0.5)
            .min(radius);
        // Exact quarter turns keep pixel centers aligned for image stamps.
        let axis = match self.angle.rem_euclid(360) {
            0 => Vec2::X,
            90 => Vec2::Y,
            180 => -Vec2::X,
            270 => -Vec2::Y,
            _ => Vec2::from_angle((self.angle as f32).to_radians()),
        };
        (axis * radius, axis.perp() * minor)
    }

    pub(super) fn apply(
        self,
        target: &mut PixelBuffer,
        center: Vec2,
        b: &BrushSettings,
        style: &PaintStyle,
        mut accumulate: impl FnMut(u32, u32, f32, Rgba8) -> (Rgba8, f32),
    ) -> bool {
        if !center.is_finite()
            || !b.size.is_finite()
            || b.size <= 0.
            || b.opacity <= 0.
            || b.flow <= 0.
            || !b.texture.valid()
            || (style.lock_alpha && b.is_eraser)
        {
            return false;
        }
        let (major, minor) = b.texture.axes(self, b.size);
        let antialias = b.hardness >= 0.99 || minor.length_squared() <= 0.25;
        let falloff = radial_falloff(1., b.hardness);
        let color = Rgba8 { a: 255, ..b.color };
        // Reflect the whole dab including tip angle and scatter. Evaluate the
        // strongest coverage once where copies overlap, even with low flow.
        let mut marks = [Bounds::default(); 4];
        let copies = &style.copies[..style.count];
        for (mark, transform) in marks.iter_mut().zip(copies) {
            let a = transform.transform_vector2(major);
            let b_axis = transform.transform_vector2(minor);
            let extent = if b.texture.mask.is_some() {
                a.abs() + b_axis.abs()
            } else {
                vec2(a.x.hypot(b_axis.x), a.y.hypot(b_axis.y))
            } + 0.5;
            let p = transform.transform_point2(center);
            mark.lo = (p - extent).floor().as_uvec2();
            mark.hi = (p + extent)
                .ceil()
                .as_uvec2()
                .min(glam::uvec2(target.width(), target.height()));
        }
        let marks = &marks[..copies.len()];
        let u = major / major.length_squared();
        let v = minor / minor.length_squared();
        let weight_at = |point: Vec2| {
            let delta = point - center;
            let local = vec2(delta.dot(u), delta.dot(v));
            let distance = local.length();
            let weight = if let Some(mask) = &b.texture.mask {
                mask.weight(local)
            } else if antialias && distance > 0. {
                let gradient = (u * local.x + v * local.y).length() / distance;
                (0.5 + (1. - distance) / gradient).clamp(0., 1.)
            } else {
                falloff(distance)
            };
            weight * b.texture.paper(point.x as u32, point.y as u32)
        };
        let mut changed = false;
        for (i, mark) in marks.iter().enumerate() {
            for y in mark.lo.y..mark.hi.y {
                for x in mark.lo.x..mark.hi.x {
                    if marks[..i].iter().any(|bounds| bounds.contains(x, y)) {
                        continue;
                    }
                    let p = vec2(x as f32 + 0.5, y as f32 + 0.5);
                    // Reflections are their own inverse, including in layer space.
                    let mut weight = weight_at(if i == 0 {
                        p
                    } else {
                        copies[i].transform_point2(p)
                    });
                    for (bounds, transform) in marks[i + 1..].iter().zip(&copies[i + 1..]) {
                        if bounds.contains(x, y) {
                            weight = weight.max(weight_at(transform.transform_point2(p)));
                        }
                    }
                    if weight <= 0. {
                        continue;
                    }
                    let current = target.get_pixel(x, y).unwrap();
                    if style.lock_alpha && current.a == 0 {
                        continue;
                    }
                    let (base, alpha) = accumulate(x, y, weight, current);
                    if alpha <= 0. {
                        continue;
                    }
                    let next = if b.is_eraser {
                        Rgba8 {
                            a: (base.a as f32 * (1. - alpha)).round() as u8,
                            ..base
                        }
                    } else {
                        style.blend.paint(base, color, alpha, style.lock_alpha)
                    };
                    if next != current {
                        target.set_pixel(x, y, next);
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

#[derive(Clone, Copy, Default)]
struct Bounds {
    lo: glam::UVec2,
    hi: glam::UVec2,
}

impl Bounds {
    fn contains(self, x: u32, y: u32) -> bool {
        x >= self.lo.x && x < self.hi.x && y >= self.lo.y && y < self.hi.y
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Symmetry {
    pub vertical: bool,
    pub horizontal: bool,
}

impl Symmetry {
    pub fn reflections(self) -> impl Iterator<Item = Vec2> {
        [
            self.vertical.then_some(vec2(-1., 1.)),
            self.horizontal.then_some(vec2(1., -1.)),
            (self.vertical && self.horizontal).then_some(-Vec2::ONE),
        ]
        .into_iter()
        .flatten()
    }
}

pub(super) struct PaintStyle {
    blend: BlendMode,
    lock_alpha: bool,
    copies: [Affine2; 4],
    count: usize,
}

impl Default for PaintStyle {
    fn default() -> Self {
        Self {
            blend: BlendMode::Normal,
            lock_alpha: false,
            copies: [Affine2::IDENTITY; 4],
            count: 1,
        }
    }
}

const SIDE: usize = 64;
type Tile = [u16; SIDE * SIDE];

/// One coverage map per gesture, including interrupted spans. Only touched
/// tiles allocate pixels. The source shares the pre-stroke undo snapshot.
pub struct StrokeInk {
    original: PixelBuffer,
    style: PaintStyle,
    seed: u32,
    tip: BrushTip,
    columns: usize,
    tiles: Vec<Option<Box<Tile>>>,
}

impl StrokeInk {
    pub fn new(target: &PixelBuffer, tip: BrushTip) -> Self {
        Self::with_seed(target, tip, 42)
    }

    pub fn with_seed(target: &PixelBuffer, tip: BrushTip, seed: u32) -> Self {
        let columns = (target.width() as usize).div_ceil(SIDE);
        let rows = (target.height() as usize).div_ceil(SIDE);
        Self {
            original: target.clone(),
            style: PaintStyle::default(),
            seed,
            tip,
            columns,
            tiles: vec![None; rows * columns],
        }
    }

    pub fn with_paint(mut self, blend: BlendMode, lock_alpha: bool) -> Self {
        self.style.blend = blend;
        self.style.lock_alpha = lock_alpha;
        self
    }

    /// Conjugate the canvas reflections into the target's local pixel grid.
    pub fn with_symmetry(mut self, symmetry: Symmetry, canvas: Vec2, forward: Affine2) -> Self {
        self.style.count = 1;
        if forward.matrix2.determinant().abs() >= 1e-12 && forward.is_finite() {
            let inverse = forward.inverse();
            for scale in symmetry.reflections() {
                let offset = (Vec2::ONE - scale) * canvas * 0.5;
                let reflect = Affine2::from_translation(offset) * Affine2::from_scale(scale);
                let matrix = inverse * reflect * forward;
                if matrix.is_finite() {
                    self.style.copies[self.style.count] = matrix;
                    self.style.count += 1;
                }
            }
        }
        self
    }

    pub fn stamp(
        &mut self,
        target: &mut PixelBuffer,
        center: Vec2,
        b: &BrushSettings,
        coverage: impl Fn(Vec2) -> f32,
    ) -> bool {
        if target.width() != self.original.width() || target.height() != self.original.height() {
            return false;
        }
        let mut tip = self.tip;
        let mut center = center;
        let mut dab = b.clone();
        b.texture
            .vary(&mut self.seed, &mut center, &mut dab.size, &mut tip);
        tip.apply(
            target,
            center,
            &dab,
            &self.style,
            |x, y, weight, current| {
                let mask = coverage(vec2(x as f32 + 0.5, y as f32 + 0.5));
                let limit = (mask * b.opacity * weight).clamp(0., 1.);
                if limit <= 0. {
                    return (current, 0.);
                }
                let (i, j) = (x as usize, y as usize);
                let tile = self.tiles[j / SIDE * self.columns + i / SIDE]
                    .get_or_insert_with(|| Box::new([0; SIDE * SIDE]));
                let strength = &mut tile[j % SIDE * SIDE + i % SIDE];
                let old = *strength as f32 / u16::MAX as f32;
                // Lower pressure or a softer overlapping edge must never lift ink.
                let next = old + (limit - old).max(0.) * b.flow.clamp(0., 1.);
                let quantized = (next * u16::MAX as f32).round() as u16;
                if quantized <= *strength {
                    return (current, 0.);
                }
                *strength = quantized;
                (self.original.get_pixel(x, y).unwrap(), next)
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint() -> BrushSettings {
        BrushSettings {
            size: 16.,
            hardness: 1.,
            color: Rgba8::BLUE,
            ..Default::default()
        }
    }

    #[test]
    fn stroke_opacity_caps_overlap_and_resets_on_lift() {
        let mut target = PixelBuffer::new(20, 20);
        let p = Vec2::splat(10.5);
        let b = BrushSettings {
            opacity: 0.4,
            ..paint()
        };
        let mut ink = StrokeInk::new(&target, BrushTip::default());
        assert!(ink.stamp(&mut target, p, &b, |_| 1.));
        assert!(!ink.stamp(&mut target, p, &b, |_| 1.));
        assert_eq!(target.get_pixel(10, 10).unwrap().a, 102);
        let mut second = StrokeInk::new(&target, BrushTip::default());
        second.stamp(&mut target, p, &b, |_| 1.);
        assert_eq!(target.get_pixel(10, 10).unwrap().a, 163);
    }

    #[test]
    fn flow_builds_towards_selected_limit_and_lower_pressure_never_removes_ink() {
        let mut target = PixelBuffer::new(20, 20);
        let mut ink = StrokeInk::new(&target, BrushTip::default());
        let mut b = BrushSettings {
            flow: 0.5,
            opacity: 0.8,
            ..paint()
        };
        let p = Vec2::splat(10.5);
        for expected in [51, 77, 89] {
            ink.stamp(&mut target, p, &b, |_| 0.5);
            assert_eq!(target.get_pixel(10, 10).unwrap().a, expected);
        }
        b.opacity = 0.1;
        assert!(!ink.stamp(&mut target, p, &b, |_| 0.5));
        assert_eq!(target.get_pixel(10, 10).unwrap().a, 89);
    }

    #[test]
    fn erased_alpha_respects_selection_across_tile_boundaries() {
        let mut target = PixelBuffer::filled(400, 400, Rgba8::RED);
        let mut ink = StrokeInk::new(&target, BrushTip::default());
        let b = BrushSettings {
            opacity: 0.6,
            is_eraser: true,
            ..paint()
        };
        let p = Vec2::splat(64.);
        assert!(!ink.stamp(&mut target, p, &b, |_| 0.));
        assert!(ink.tiles.iter().all(Option::is_none));
        for _ in 0..4 {
            ink.stamp(&mut target, p, &b, |_| 0.5);
        }
        assert_eq!(ink.tiles.iter().flatten().count(), 4);
        for (x, y) in [(63, 63), (63, 64), (64, 63), (64, 64)] {
            let pixel = target.get_pixel(x, y).unwrap();
            assert_eq!(pixel.r, 255);
            assert!((178..=179).contains(&pixel.a));
        }
    }

    #[test]
    fn chisel_follows_the_cursor_axes_and_round_tip_matches_one_stamp() {
        let b = paint();
        let p = Vec2::splat(12.5);
        for angle in [-45, 0, 45, 90] {
            let tip = BrushTip {
                angle,
                roundness: 25,
            };
            let (major, minor) = tip.axes(b.size);
            let mut image = PixelBuffer::new(24, 24);
            let mut ink = StrokeInk::new(&image, tip);
            ink.stamp(&mut image, p, &b, |_| 1.);
            let alpha = |q: Vec2| image.get_pixel(q.x as u32, q.y as u32).unwrap().a;
            assert_eq!(alpha(p + major * 0.7), 255);
            assert_eq!(alpha(p + minor * 2.), 0);
        }
        let mut raw = PixelBuffer::new(24, 24);
        let mut painted = raw.clone();
        crate::BrushEngine::stamp(&mut raw, p, &b);
        let mut ink = StrokeInk::new(&painted, BrushTip::default());
        ink.stamp(&mut painted, p, &b, |_| 1.);
        assert_eq!(raw, painted);
    }
}
