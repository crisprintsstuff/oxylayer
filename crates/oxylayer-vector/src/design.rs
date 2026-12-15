use crate::{Gradient, GradientKind, Pattern, VectorElement, VectorShape};
use glam::Vec2;
use kurbo::PathEl;
use oxylayer_pixels::{PixelBuffer, Rgba8};
use serde::{Deserialize, Serialize};
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum StrokePosition {
    #[default]
    Center,
    Inside,
    Outside,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Outline {
    pub color: Rgba8,
    pub width: f32,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    pub color: Rgba8,
    pub offset: Vec2,
    pub blur: f32,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub pattern: Option<Pattern>,
    pub stroke_position: StrokePosition,
    pub inner_shadow: Option<Shadow>,
    pub glow: Option<Outline>,
    pub gradient: Option<Gradient>,
    pub stroke: Option<Outline>,
    pub shadow: Option<Shadow>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeData {
    pub shape: VectorShape,
    pub color: Rgba8,
    pub style: Style,
}

fn path(element: &VectorElement) -> Option<Path> {
    from_bezier(&element.to_bez_path())
}

pub(crate) fn from_bezier(path: &kurbo::BezPath) -> Option<Path> {
    let mut builder = PathBuilder::new();
    for cmd in path.elements() {
        match *cmd {
            PathEl::MoveTo(p) => builder.move_to(p.x as f32, p.y as f32),
            PathEl::LineTo(p) => builder.line_to(p.x as f32, p.y as f32),
            PathEl::QuadTo(p, q) => builder.quad_to(p.x as f32, p.y as f32, q.x as f32, q.y as f32),
            PathEl::CurveTo(p, q, r) => builder.cubic_to(
                p.x as f32, p.y as f32, q.x as f32, q.y as f32, r.x as f32, r.y as f32,
            ),
            PathEl::ClosePath => builder.close(),
        }
    }
    builder.finish()
}

impl Style {
    pub fn valid(&self) -> bool {
        self.stroke.is_none_or(|s| (0.1..=64.).contains(&s.width))
            && self.glow.is_none_or(|s| (1.0..=128.).contains(&s.width))
            && self.gradient.as_ref().is_none_or(Gradient::valid)
            && self.pattern.as_ref().is_none_or(Pattern::valid)
            && !(self.gradient.is_some() && self.pattern.is_some())
            && [self.shadow, self.inner_shadow]
                .into_iter()
                .flatten()
                .all(|s| {
                    s.offset.is_finite()
                        && s.offset.abs().max_element() <= 512.
                        && (0.0..=64.).contains(&s.blur)
                })
    }
}

impl ShapeData {
    pub fn valid(&self) -> bool {
        let dimension = |x: f64| (1.0..=16384.).contains(&x);
        self.style.valid()
            && match self.shape {
                VectorShape::Path(ref data) => data.valid(),
                VectorShape::Rectangle {
                    width,
                    height,
                    corner_radius,
                } => {
                    dimension(width)
                        && dimension(height)
                        && (0.0..=width.min(height) * 0.5).contains(&corner_radius)
                }
                VectorShape::Ellipse { rx, ry } => dimension(rx * 2.) && dimension(ry * 2.),
                VectorShape::Circle { radius } => dimension(radius),
                VectorShape::Star {
                    points,
                    inner_radius,
                    outer_radius,
                } => {
                    (3..=32).contains(&points)
                        && (0.5..=16384.).contains(&outer_radius)
                        && (0.0..=outer_radius).contains(&inner_radius)
                }
            }
    }

    pub fn drawing(&self) -> Drawing {
        let (width, height, center) = match self.shape {
            VectorShape::Path(ref data) => (data.size.x as f64, data.size.y as f64, false),
            VectorShape::Rectangle { width, height, .. } => (width, height, false),
            VectorShape::Circle { radius }
            | VectorShape::Star {
                outer_radius: radius,
                ..
            } => (2. * radius, 2. * radius, true),
            VectorShape::Ellipse { rx, ry } => (2. * rx, 2. * ry, true),
        };
        let element = VectorElement {
            shape: self.shape.clone(),
            fill_color: Some(self.color),
            stroke_color: None,
            stroke_width: 0.,
            pos_x: if center { width / 2. } else { 0. },
            pos_y: if center { height / 2. } else { 0. },
        };
        let mut drawing = Drawing::new(
            path(&element),
            width as f32,
            height as f32,
            self.color,
            self.style.clone(),
        );
        drawing.rule = fill_rule(&self.shape);
        drawing
    }
}

pub(crate) fn color(c: Rgba8) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

fn fill_rule(shape: &VectorShape) -> FillRule {
    if matches!(shape, VectorShape::Path(p) if p.even_odd) {
        FillRule::EvenOdd
    } else {
        FillRule::Winding
    }
}

fn draw(
    map: &mut Pixmap,
    path: &Path,
    fill: Option<Rgba8>,
    style: &Style,
    transform: Transform,
    rule: FillRule,
) {
    let mut paint = Paint::default();
    if let Some(fill) = fill {
        let procedural = style.pattern.is_some()
            || style
                .gradient
                .as_ref()
                .is_some_and(|g| g.kind == GradientKind::Angular);
        paint.set_color(if procedural {
            Color::WHITE
        } else {
            color(fill)
        });
        if let Some(shader) = style
            .gradient
            .as_ref()
            .and_then(|g| g.shader(fill, path.bounds()))
        {
            paint.shader = shader;
        }
        map.fill_path(path, &paint, rule, transform, None);
        if procedural {
            crate::fill::paint_pixels(map, style, fill, path.bounds(), transform);
        }
    }
    if let Some(line) = style.stroke.filter(|s| s.width > 0.) {
        let mask = if style.stroke_position == StrokePosition::Center {
            None
        } else {
            let mut mask = tiny_skia::Mask::new(map.width(), map.height()).unwrap();
            mask.fill_path(path, rule, true, transform);
            if style.stroke_position == StrokePosition::Outside {
                mask.invert();
            }
            Some(mask)
        };
        paint.set_color(color(line.color));
        let stroke = Stroke {
            width: line.width * if mask.is_some() { 2. } else { 1. },
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };
        map.stroke_path(path, &paint, &stroke, transform, mask.as_ref());
    }
}

fn copy_to_buffer(map: &Pixmap, output: &mut PixelBuffer) {
    for (dst, src) in output
        .as_raw_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(map.pixels())
    {
        let c = src.demultiply();
        *dst = [c.red(), c.green(), c.blue(), c.alpha()];
    }
}

pub(crate) fn paint_element(element: &VectorElement, target: &mut PixelBuffer) {
    let Some(path) = path(element) else { return };
    let Some(mut map) = Pixmap::new(target.width(), target.height()) else {
        return;
    };
    let stroke = element.stroke_color.map(|color| Outline {
        color,
        width: element.stroke_width as f32,
    });
    draw(
        &mut map,
        &path,
        element.fill_color,
        &Style {
            stroke,
            ..Default::default()
        },
        Transform::identity(),
        fill_rule(&element.shape),
    );
    for (dst, src) in target
        .as_raw_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(map.pixels())
    {
        if src.alpha() == 0 {
            continue;
        }
        let c = src.demultiply();
        let source = Rgba8::new(c.red(), c.green(), c.blue(), c.alpha());
        let base = Rgba8::from_array(*dst);
        let a = source.a as f32 / 255.;
        let b = base.a as f32 / 255. * (1. - a);
        let blend = |s: u8, d: u8| ((s as f32 * a + d as f32 * b) / (a + b)).round() as u8;
        *dst = [
            blend(source.r, base.r),
            blend(source.g, base.g),
            blend(source.b, base.b),
            ((a + b) * 255.).round() as u8,
        ];
    }
}

/// A transient outline and its local coordinate system. Only the editable
/// parameters are serialized. Symmetric padding keeps the pivot stable.
pub struct Drawing {
    pub size: Vec2,
    path: Option<Path>,
    pub(crate) tile: Option<crate::ImageTile>,
    pub offset: Vec2,
    rule: FillRule,
    color: Rgba8,
    style: Style,
}

impl Drawing {
    /// Outline before the symmetric stroke/shadow padding is applied.
    pub fn outline(&self) -> Option<&Path> {
        self.path.as_ref()
    }

    /// Preserve the primitive's local grid and pivot even if a curve's
    /// control polygon extends slightly beyond its visible bounds.
    pub fn editable_path(&self) -> Option<crate::PathData> {
        crate::PathData::from_local(
            self.outline()?,
            self.even_odd(),
            Vec2::ZERO,
            self.size - self.offset * 2.,
        )
    }

    pub fn even_odd(&self) -> bool {
        self.rule == FillRule::EvenOdd
    }

    pub(crate) fn new(
        path: Option<Path>,
        width: f32,
        height: f32,
        color: Rgba8,
        style: Style,
    ) -> Self {
        let dimensions = Vec2::new(width, height).max(Vec2::ONE);
        let stroke_pad = style.stroke.map_or(0., |s| match style.stroke_position {
            StrokePosition::Center => s.width * 0.5,
            StrokePosition::Outside => s.width,
            StrokePosition::Inside => 0.,
        });
        let mut pad = Vec2::splat(stroke_pad + style.glow.map_or(0., |s| s.width));
        if let Some(shadow) = style.shadow {
            pad += shadow.offset.abs() + Vec2::splat(shadow.blur);
        }
        if let Some(p) = &path {
            let bounds = p.bounds();
            pad += Vec2::new(-bounds.left(), -bounds.top())
                .max(Vec2::new(bounds.right(), bounds.bottom()) - dimensions)
                .max(Vec2::ZERO);
        }
        let offset = pad.ceil();
        Self {
            size: dimensions.ceil() + offset * 2.,
            path,
            tile: None,
            offset,
            rule: FillRule::Winding,
            color,
            style,
        }
    }

    /// Rasterize at the placed size, bounding scratch memory for very large
    /// transforms and long text. The compositor compensates for rounding.
    pub fn render(&self, scale: f32) -> PixelBuffer {
        let scale = scale
            .min(16384. / self.size.max_element())
            .min((16_777_216. / (self.size.x * self.size.y)).sqrt());
        let size = (self.size * scale).round().max(Vec2::ONE);
        let (w, h) = (size.x as u32, size.y as u32);
        let mut output = PixelBuffer::new(w, h);
        let Some(path) = &self.path else {
            return output;
        };
        let mut map = Pixmap::new(w, h).unwrap();
        let ratio = size / self.size;
        if let Some(tile) = &self.tile {
            tile.paint(&mut map, ratio);
            copy_to_buffer(&map, &mut output);
            return output;
        }
        let transform =
            Transform::from_scale(ratio.x, ratio.y).pre_translate(self.offset.x, self.offset.y);
        draw(
            &mut map,
            path,
            Some(self.color),
            &self.style,
            transform,
            self.rule,
        );
        crate::lighting::apply(&mut map, &self.style, scale, ratio);
        if let Some(shadow) = self.style.shadow {
            // Blur the silhouette only. The shadow includes both fill and stroke.
            let offset = (shadow.offset * ratio).round().as_ivec2();
            for (i, pixel) in map.pixels().iter().enumerate() {
                let x = i as i32 % w as i32 + offset.x;
                let y = i as i32 / w as i32 + offset.y;
                if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 {
                    output.set_pixel(x as u32, y as u32, Rgba8::new(0, 0, 0, pixel.alpha()));
                }
            }
            let blurred = oxylayer_filter::gaussian_blur(&output, (shadow.blur * scale).min(64.));
            let mut background = Pixmap::new(w, h).unwrap();
            let c = shadow.color;
            for (pixel, a) in background
                .pixels_mut()
                .iter_mut()
                .zip(blurred.as_raw().iter().skip(3).step_by(4))
            {
                let alpha = ((*a as u16 * c.a as u16 + 127) / 255) as u8;
                *pixel = tiny_skia::ColorU8::from_rgba(c.r, c.g, c.b, alpha).premultiply();
            }
            background.draw_pixmap(
                0,
                0,
                map.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
            map = background;
        }
        copy_to_buffer(&map, &mut output);
        output
    }
}
