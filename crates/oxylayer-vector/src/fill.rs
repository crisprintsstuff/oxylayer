//! Fill geometry is relative to the unpadded outline. It travels with a layer
//! and stays editable when text reflows or a shape is resized.
use crate::{design::color, Rgba8};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use tiny_skia::{
    GradientStop, LinearGradient, Point, RadialGradient, Rect, Shader, SpreadMode, Transform,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum GradientKind {
    #[default]
    Linear,
    Radial,
    Angular,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Spread {
    #[default]
    Pad,
    Repeat,
    Reflect,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColorStop {
    pub position: f32,
    pub color: Rgba8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gradient {
    // The first color still belongs to the layer. Old OXY1 gradients contain
    // only the end color and the angle of an automatically fitted linear ramp.
    pub end: Rgba8,
    pub angle: f32,
    pub kind: GradientKind,
    pub spread: Spread,
    pub stops: Vec<ColorStop>,
    pub handles: Option<[Vec2; 2]>,
    pub aspect: f32,
}

impl Default for Gradient {
    fn default() -> Self {
        Self {
            end: Rgba8::new(255, 184, 78, 255),
            angle: 45.,
            kind: GradientKind::Linear,
            spread: Spread::Pad,
            stops: Vec::new(),
            handles: None,
            aspect: 1.,
        }
    }
}

impl Gradient {
    pub const MAX_INTERIOR: usize = 14;

    pub fn valid(&self) -> bool {
        (-180.0..=180.).contains(&self.angle)
            && (0.001..=1000.).contains(&self.aspect)
            && self.stops.len() <= Self::MAX_INTERIOR
            && self.stops.iter().all(|s| (0.0..=1.).contains(&s.position))
            && self
                .stops
                .windows(2)
                .all(|s| s[0].position <= s[1].position)
            && self.handles.is_none_or(|[a, b]| {
                a != b
                    && [a, b]
                        .iter()
                        .all(|p| p.is_finite() && p.abs().max_element() <= 16384.)
            })
    }

    pub fn colors(&self, start: Rgba8) -> impl Iterator<Item = ColorStop> + '_ {
        std::iter::once(ColorStop {
            position: 0.,
            color: start,
        })
        .chain(self.stops.iter().copied())
        .chain(std::iter::once(ColorStop {
            position: 1.,
            color: self.end,
        }))
    }

    pub fn sample(&self, start: Rgba8, position: f32) -> Rgba8 {
        let mut left = ColorStop {
            position: 0.,
            color: start,
        };
        for right in self.colors(start).skip(1) {
            if position < right.position {
                let fraction =
                    ((position - left.position) / (right.position - left.position)).clamp(0., 1.);
                let a = left.color.to_array();
                let b = right.color.to_array();
                return Rgba8::from_array(std::array::from_fn(|i| {
                    (a[i] as f32 + fraction * (b[i] as f32 - a[i] as f32)).round() as u8
                }));
            }
            left = right;
        }
        self.end
    }

    pub fn reverse(&mut self, start: &mut Rgba8) {
        std::mem::swap(start, &mut self.end);
        self.stops.reverse();
        for stop in &mut self.stops {
            stop.position = 1. - stop.position;
        }
    }

    pub fn endpoints(&self, b: Rect) -> [Vec2; 2] {
        let origin = Vec2::new(b.x(), b.y());
        let size = Vec2::new(b.width(), b.height());
        if let Some(points) = self.handles {
            return points.map(|p| origin + p * size);
        }
        let center = origin + size * 0.5;
        let axis = Vec2::from_angle(self.angle.to_radians());
        if self.kind == GradientKind::Linear {
            let delta = axis * axis.abs().dot(size) * 0.5;
            [center - delta, center + delta]
        } else {
            [center, center + axis * size.max_element() * 0.5]
        }
    }

    pub fn place(&mut self, b: Rect, points: [Vec2; 2]) -> bool {
        let origin = Vec2::new(b.x(), b.y());
        let size = Vec2::new(b.width(), b.height());
        let handles = points.map(|p| (p - origin) / size);
        if handles[0] == handles[1]
            || handles
                .iter()
                .any(|p| !p.is_finite() || p.abs().max_element() > 16384.)
        {
            return false;
        }
        self.handles = Some(handles);
        self.angle = (points[1] - points[0])
            .to_angle()
            .to_degrees()
            .clamp(-180., 180.);
        true
    }

    /// Map a unit circle onto the ellipse shared by SVG export and the canvas.
    pub fn radial_matrix(&self, b: Rect) -> [f32; 6] {
        let [a, b] = self.endpoints(b);
        let u = b - a;
        let v = u.perp() * self.aspect;
        [u.x, u.y, v.x, v.y, a.x, a.y]
    }

    pub(crate) fn shader(&self, start: Rgba8, b: Rect) -> Option<Shader<'static>> {
        let stops = self
            .colors(start)
            .map(|s| GradientStop::new(s.position, color(s.color)))
            .collect();
        let spread = match self.spread {
            Spread::Pad => SpreadMode::Pad,
            Spread::Repeat => SpreadMode::Repeat,
            Spread::Reflect => SpreadMode::Reflect,
        };
        match self.kind {
            GradientKind::Linear => {
                let [from, to] = self.endpoints(b).map(|p| Point::from_xy(p.x, p.y));
                LinearGradient::new(from, to, stops, spread, Transform::identity())
            }
            GradientKind::Radial => {
                let [a, b, c, d, x, y] = self.radial_matrix(b);
                let origin = Point::from_xy(0., 0.);
                RadialGradient::new(
                    origin,
                    origin,
                    1.,
                    stops,
                    spread,
                    Transform::from_row(a, b, c, d, x, y),
                )
            }
            GradientKind::Angular => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum PatternKind {
    Stripes,
    Dots,
    Checker,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pattern {
    pub kind: PatternKind,
    pub alternate: Rgba8,
    pub spacing: f32,
    pub angle: f32,
}

impl Pattern {
    pub fn valid(&self) -> bool {
        (1.0..=1024.).contains(&self.spacing) && (-180.0..=180.).contains(&self.angle)
    }

    pub(crate) fn foreground(&self, uv: Vec2) -> bool {
        match self.kind {
            PatternKind::Stripes => uv.x.rem_euclid(1.) < 0.5,
            PatternKind::Dots => (uv - uv.floor() - Vec2::splat(0.5)).length_squared() < 0.09,
            PatternKind::Checker => (uv.x.floor() + uv.y.floor()).rem_euclid(2.) < 1.,
        }
    }
}

// Angular and tiled paints use the antialiased coverage of the vector path.
// Sample in local coordinates so zoom and export resolution do not move the fill.
pub(crate) fn paint_pixels(
    map: &mut tiny_skia::Pixmap,
    style: &crate::Style,
    start: Rgba8,
    b: Rect,
    transform: Transform,
) {
    let w = map.width() as usize;
    let Some(inv) = transform.invert() else {
        return;
    };
    let sample = |i: usize| {
        let mut p = Point::from_xy((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
        inv.map_point(&mut p);
        Vec2::new(p.x, p.y)
    };
    let shade = |pixel: &mut tiny_skia::PremultipliedColorU8, c: Rgba8| {
        let alpha = ((pixel.alpha() as u16 * c.a as u16 + 127) / 255) as u8;
        *pixel = tiny_skia::ColorU8::from_rgba(c.r, c.g, c.b, alpha).premultiply();
    };
    if let Some(pattern) = style.pattern {
        let axis = Vec2::from_angle(-pattern.angle.to_radians()) / pattern.spacing;
        let origin = Vec2::new(b.x(), b.y());
        let offsets = [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)]
            .map(|(x, y)| axis.rotate(Vec2::new(inv.sx * x, inv.sy * y)));
        for (i, pixel) in map.pixels_mut().iter_mut().enumerate() {
            if pixel.alpha() == 0 {
                continue;
            }
            let uv = axis.rotate(sample(i) - origin);
            let count = offsets
                .iter()
                .filter(|&&o| pattern.foreground(uv + o))
                .count() as u32;
            let a = count * start.a as u32;
            let other = pattern.alternate;
            let b = (4 - count) * other.a as u32;
            let mix = |x: u8, y: u8| ((a * x as u32 + b * y as u32) / (a + b).max(1)) as u8;
            shade(
                pixel,
                Rgba8::new(
                    mix(start.r, other.r),
                    mix(start.g, other.g),
                    mix(start.b, other.b),
                    ((a + b + 2) / 4) as u8,
                ),
            );
        }
    } else if let Some(g) = &style.gradient {
        let [origin, to] = g.endpoints(b);
        let angle = (to - origin).to_angle();
        for (i, pixel) in map.pixels_mut().iter_mut().enumerate() {
            if pixel.alpha() == 0 {
                continue;
            }
            let turn = ((sample(i) - origin).to_angle() - angle) / std::f32::consts::TAU;
            shade(pixel, g.sample(start, turn.rem_euclid(1.)));
        }
    }
}
