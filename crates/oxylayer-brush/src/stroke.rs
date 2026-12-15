//! Streaming freehand paths in layer pixels. Retouch tools use direct segments.
use super::{BrushSettings, BrushTip};
use glam::Vec2;
use oxylayer_core::BlendMode;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StrokeOptions {
    pub tip: BrushTip,
    pub blend_mode: BlendMode,
    /// Output percentage at half pen pressure. 50 gives a linear response.
    pub pressure_midpoint: u8,
    pub smoothing: bool,
    pub stabilization: u8,
    pub catch_up: bool,
    pub finish_at_cursor: bool,
    pub pressure_size: bool,
    pub min_size: u8,
    pub pressure_scatter: bool,
    pub pressure_grain: bool,
    pub pressure_opacity: bool,
    pub pressure_flow: bool,
}

impl Default for StrokeOptions {
    fn default() -> Self {
        Self {
            tip: BrushTip::default(),
            blend_mode: BlendMode::Normal,
            pressure_midpoint: 50,
            smoothing: true,
            stabilization: 0,
            catch_up: true,
            finish_at_cursor: true,
            pressure_size: false,
            min_size: 0,
            pressure_scatter: false,
            pressure_grain: false,
            pressure_opacity: false,
            pressure_flow: false,
        }
    }
}

impl StrokeOptions {
    pub fn pressure(&self, force: Option<f32>) -> f32 {
        let Some(p) = force.filter(|p| p.is_finite()) else {
            return 1.;
        };
        let p = p.clamp(0., 1.);
        if self.pressure_midpoint == 50 {
            return p;
        }
        let mid = self.pressure_midpoint.clamp(10, 90) as f32 / 100.;
        p.powf(-mid.log2())
    }
}

#[derive(Clone, Copy)]
struct Sample {
    pos: Vec2,
    pressure: f32,
}

impl Sample {
    fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            pos: self.pos.lerp(other.pos, t),
            pressure: self.pressure + (other.pressure - self.pressure) * t,
        }
    }
}

type Stamp<'a> = dyn FnMut(Vec2, &BrushSettings) + 'a;

/// Keep just enough history to estimate tangents on both ends of one span.
/// The distance to the next dab survives segment and frame boundaries.
pub struct BrushStroke {
    brush: BrushSettings,
    options: StrokeOptions,
    target: Option<Sample>,
    previous: Option<Vec2>,
    start: Option<Sample>,
    pending: Option<Sample>,
    remaining: f32,
}

impl BrushStroke {
    pub fn new(brush: BrushSettings, options: StrokeOptions) -> Self {
        Self {
            brush,
            options,
            target: None,
            previous: None,
            start: None,
            pending: None,
            remaining: 0.,
        }
    }

    /// Feed one distinct device position. Missing force means full strength.
    pub fn sample(&mut self, pos: Vec2, force: Option<f32>, stamp: &mut Stamp<'_>) -> bool {
        if !pos.is_finite() || self.target.is_some_and(|p| p.pos == pos) {
            return false;
        }
        let point = Sample {
            pos,
            pressure: self.options.pressure(force),
        };
        self.target = Some(point);
        if let Some(current) = self.pending.or(self.start) {
            self.advance(current, point, stamp);
        } else {
            self.start = Some(point);
            self.dab(point, stamp);
        }
        true
    }

    fn advance(&mut self, from: Sample, to: Sample, stamp: &mut Stamp<'_>) {
        if !self.options.smoothing {
            self.line(from, to, stamp);
            self.start = Some(to);
            return;
        }
        // Filter once per sample, even when many arrive in one UI frame.
        let amount = self.options.stabilization.min(100) as f32 / 100.;
        let next = if amount == 0. || from.pos.distance(to.pos) < 0.25 {
            to
        } else {
            from.lerp(to, 1. / (1. + amount * 12.))
        };
        self.flush(Some(next.pos), stamp);
        self.pending = Some(next);
    }

    /// One stationary tick. Return true while another tick would move the tip.
    pub fn idle(&mut self, stamp: &mut Stamp<'_>) -> bool {
        if let (Some(from), Some(to)) = (self.pending.or(self.start), self.target) {
            if self.options.catch_up && from.pos != to.pos {
                self.advance(from, to, stamp);
                if self.pending.is_some_and(|p| p.pos != to.pos) {
                    return true;
                }
            }
        }
        self.flush(None, stamp);
        false
    }

    /// Where the stroke ends after flushing, including deliberate pen lag.
    pub fn end_position(&self) -> Option<Vec2> {
        if self.options.finish_at_cursor {
            self.target
        } else {
            self.pending.or(self.start)
        }
        .map(|s| s.pos)
    }

    /// Always drain the last span, including two-point strokes.
    pub fn finish(mut self, stamp: &mut Stamp<'_>) {
        if self.options.finish_at_cursor {
            if let (Some(from), Some(to)) = (self.pending.or(self.start), self.target) {
                if from.pos != to.pos {
                    self.flush(Some(to.pos), stamp);
                    self.pending = Some(to);
                }
            }
        }
        self.flush(None, stamp);
    }

    fn dab(&mut self, sample: Sample, stamp: &mut Stamp<'_>) {
        let mut b = self.brush.clone();
        if self.options.pressure_size {
            let floor = self.options.min_size.min(100) as f32 / 100.;
            b.size = (b.size * (floor + (1. - floor) * sample.pressure)).max(1.);
        }
        if self.options.pressure_scatter {
            b.texture.scatter = (b.texture.scatter as f32 * sample.pressure).round() as u16;
        }
        if self.options.pressure_grain {
            b.texture.grain = (b.texture.grain as f32 * sample.pressure).round() as u8;
        }
        if self.options.pressure_opacity {
            b.opacity *= sample.pressure;
        }
        if self.options.pressure_flow {
            b.flow *= sample.pressure;
        }
        stamp(sample.pos, &b);
        self.remaining = (b.size * b.spacing).max(1.);
    }

    fn line(&mut self, a: Sample, b: Sample, stamp: &mut Stamp<'_>) {
        let length = a.pos.distance(b.pos);
        if length <= 0. || !length.is_finite() {
            return;
        }
        let mut distance = self.remaining;
        while distance <= length {
            self.dab(a.lerp(b, distance / length), stamp);
            distance += self.remaining;
        }
        self.remaining = distance - length;
    }

    fn flush(&mut self, after: Option<Vec2>, stamp: &mut Stamp<'_>) {
        let (Some(a), Some(b)) = (self.start, self.pending.take()) else {
            return;
        };
        let before = self.previous.replace(a.pos);
        self.start = Some(b);
        let chord = b.pos - a.pos;
        let length = chord.length();
        if length < 0.25 {
            self.line(a, b, stamp);
            return;
        }
        let axis = chord / length;
        // Unit bisectors keep a long neighbouring span from pulling a short
        // one off course. Break the tangent at right angles and reversals.
        let tangent = |v: Vec2| {
            let v = v.normalize_or_zero();
            if axis.dot(v) <= 0.05 {
                axis
            } else {
                (axis + v).normalize()
            }
        };
        let mut left = before.map_or(axis, |p| tangent(a.pos - p));
        let mut right = after.map_or(axis, |p| tangent(p - b.pos));
        // Reflect the known tangent across the chord at an open endpoint.
        let reflect = |t: Vec2| 2. * axis.dot(t) * axis - t;
        if before.is_none() {
            left = reflect(right);
        }
        if after.is_none() {
            right = reflect(left);
        }
        // Cubic Hermite span. Bound tessellation by bend in layer pixels,
        // independent of zoom, and let dab spacing run across all pieces.
        let bend = length * (left - axis).length().max((right - axis).length());
        let pieces = (bend * 4.).sqrt().ceil().clamp(1., 128.) as usize;
        let mut prev = a;
        for i in 1..=pieces {
            let t = i as f32 / pieces as f32;
            let u = 1. - t;
            let mut point = a.lerp(b, t);
            point.pos += length * t * u * (u * (left - axis) - t * (right - axis));
            self.line(prev, point, stamp);
            prev = point;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;

    fn replay(points: &[Vec2], options: StrokeOptions, ticks: usize) -> Vec<Vec2> {
        let mut path = BrushStroke::new(
            BrushSettings {
                size: 6.,
                ..Default::default()
            },
            options,
        );
        let mut dabs = vec![];
        let mut stamp = |p, _: &BrushSettings| dabs.push(p);
        for &point in points {
            path.sample(point, None, &mut stamp);
        }
        for _ in 0..ticks {
            if !path.idle(&mut stamp) {
                break;
            }
        }
        path.finish(&mut stamp);
        dabs
    }

    #[test]
    fn zero_stabilization_rounds_sparse_circles_at_multiple_sampling_rates() {
        for n in [12, 24, 120] {
            let points = (0..=n)
                .map(|i| Vec2::from_angle(std::f32::consts::TAU * i as f32 / n as f32) * 150.)
                .collect::<Vec<_>>();
            let error = |smoothing| {
                replay(
                    &points,
                    StrokeOptions {
                        smoothing,
                        ..Default::default()
                    },
                    0,
                )
                .iter()
                .map(|p| (p.length() - 150.).abs())
                .fold(0., f32::max)
            };
            if n == 12 {
                assert!(error(false) > 5.);
            }
            assert!(error(true) < 0.2);
        }
    }

    #[test]
    fn sharp_zigzags_and_reversals_do_not_bow() {
        let points = [
            Vec2::ZERO,
            vec2(30., 30.),
            vec2(60., 0.),
            vec2(90., 30.),
            vec2(60., 0.),
        ];
        let raw = StrokeOptions {
            smoothing: false,
            stabilization: 100,
            ..Default::default()
        };
        assert_eq!(
            replay(&points, raw, 0),
            replay(&points, StrokeOptions::default(), 0)
        );
    }

    #[test]
    fn variable_speed_waves_and_spirals_keep_spacing_and_endpoints() {
        for spiral in [true, false] {
            let points = (0..=48)
                .map(|i| {
                    let t = (i as f32 / 48.).powi(2) * 10.;
                    if spiral {
                        Vec2::from_angle(t) * (20. + t * 8.)
                    } else {
                        vec2(30. * t, 38. * t.sin())
                    }
                })
                .collect::<Vec<_>>();
            let dabs = replay(&points, StrokeOptions::default(), 0);
            assert_eq!(dabs.first(), points.first());
            assert!(dabs.last().unwrap().distance(*points.last().unwrap()) <= 1.01);
            for pair in dabs.windows(2) {
                assert!((0.95..=1.01).contains(&pair[0].distance(pair[1])));
            }
        }
    }

    #[test]
    fn stabilization_damps_wobble_and_pause_and_release_are_independent() {
        let opts = StrokeOptions {
            stabilization: 50,
            finish_at_cursor: false,
            catch_up: false,
            ..Default::default()
        };
        let samples = (0..40)
            .map(|i| vec2(i as f32 * 5., if i % 2 == 0 { 4. } else { -4. }))
            .collect::<Vec<_>>();
        let dabs = replay(&samples, opts, 0);
        assert!(dabs.iter().filter(|p| p.x > 100.).all(|p| p.y.abs() < 1.));
        let points = [Vec2::ZERO, vec2(140., 0.)];
        let end = |o, t| replay(&points, o, t).last().unwrap().x;
        assert!(end(opts, 0) < 30.);
        assert_eq!(end(opts, 0), end(opts, 120));
        let follow = StrokeOptions {
            catch_up: true,
            ..opts
        };
        assert!(end(follow, 4) > end(opts, 0));
        assert!(end(follow, 120) >= 139.);
        assert!(
            end(
                StrokeOptions {
                    finish_at_cursor: true,
                    ..opts
                },
                0
            ) >= 139.
        );
    }

    #[test]
    fn pressure_is_interpolated_per_dab_and_missing_force_keeps_full_strength() {
        let brush = BrushSettings {
            size: 10.,
            spacing: 0.1,
            opacity: 0.8,
            flow: 0.4,
            ..Default::default()
        };
        let opts = StrokeOptions {
            pressure_size: true,
            pressure_opacity: true,
            pressure_flow: true,
            ..Default::default()
        };
        let mut stroke = BrushStroke::new(brush.clone(), opts);
        let mut dabs = vec![];
        let mut stamp = |_, b: &BrushSettings| dabs.push(b.clone());
        stroke.sample(Vec2::ZERO, Some(0.2), &mut stamp);
        stroke.sample(Vec2::ZERO, Some(0.2), &mut stamp);
        stroke.sample(vec2(10., 0.), None, &mut stamp);
        stroke.finish(&mut stamp);
        assert_eq!(dabs.len(), 11);
        assert_eq!(dabs[0].size, 2.);
        assert!((dabs[5].size - 6.).abs() < 0.001);
        assert!((dabs[5].opacity - 0.48).abs() < 0.001);
        assert!((dabs[5].flow - 0.24).abs() < 0.001);
        assert_eq!(dabs.last(), Some(&brush));
    }
}
