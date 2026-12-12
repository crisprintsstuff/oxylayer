//! A bounded subset of SVG for editable paths. Never resolve external resources.
mod write;
use crate::{IoError, Project};
use glam::Vec2;
use oxylayer_core::{Document, Layer, LayerKind, Rgba8};
use oxylayer_vector::{
    ColorStop, Gradient, GradientKind, Outline, PathData, ShapeData, Spread, StrokePosition, Style,
    VectorShape,
};
use std::{fs::File, io::Read, path::Path};
use usvg::{roxmltree, Group, Node, Paint};

const LIMIT: u64 = 8 * 1024 * 1024;
const COMPLEX: IoError = IoError::Svg("Artwork exceeds the SVG size or complexity limits");
const UNSUPPORTED: IoError = IoError::Svg(
    "Use paths and basic shapes with solid colors, linear or centered radial gradients",
);

pub(super) fn open(path: &Path, title: &str) -> Result<Project, IoError> {
    let mut bytes = Vec::new();
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(COMPLEX);
    }
    let xml = std::str::from_utf8(&bytes).map_err(|_| IoError::Svg("Expected UTF-8 SVG"))?;
    let doc = roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 32768,
        },
    )
    .map_err(|_| IoError::Svg("Invalid XML or unsupported document type"))?;
    for element in doc.descendants().filter(|n| n.is_element()) {
        if element.ancestors().count() > 36 {
            return Err(COMPLEX);
        }
        match element.tag_name().name() {
            "svg" | "g" | "path" | "rect" | "line" | "circle" | "ellipse" | "polygon"
            | "polyline" | "defs" | "linearGradient" | "radialGradient" | "stop" | "title"
            | "desc" | "style" | "metadata" => {}
            "text" | "tspan" => {
                return Err(IoError::Svg("Convert text to outlines before importing"))
            }
            _ => return Err(UNSUPPORTED),
        }
        if element
            .attributes()
            .any(|a| a.name().starts_with("on") || a.name() == "href")
        {
            return Err(IoError::Svg("Scripts and linked content aren't supported"));
        }
    }
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&doc, &options)
        .map_err(|_| IoError::Svg("Invalid SVG drawing"))?;
    let (w, h) = (
        tree.size().width().ceil() as u32,
        tree.size().height().ceil() as u32,
    );
    if w.min(h) == 0 || w.max(h) > 16384 || u64::from(w) * u64::from(h) > 33_554_432 {
        return Err(COMPLEX);
    }
    let mut reader = Reader {
        doc: Document::empty(title, w, h),
        pixels: 0,
        commands: 0,
    };
    reader.children(tree.root(), 0)?;
    if reader.doc.layers.is_empty() {
        return Err(IoError::Svg("No supported paths found"));
    }
    Ok(Project {
        document: reader.doc,
        effects: Default::default(),
    })
}

struct Reader {
    doc: Document,
    pixels: u64,
    commands: usize,
}

impl Reader {
    fn children(
        &mut self,
        group: &Group,
        depth: usize,
    ) -> Result<Vec<oxylayer_core::LayerId>, IoError> {
        if depth > 32 {
            return Err(COMPLEX);
        }
        if group.clip_path().is_some()
            || group.mask().is_some()
            || !group.filters().is_empty()
            || group.blend_mode() != usvg::BlendMode::Normal
        {
            return Err(UNSUPPORTED);
        }
        let mut ids = Vec::new();
        for child in group.children() {
            let layer = match child {
                Node::Path(p) => {
                    let layer = path_layer(p, self.doc.layer_count() + 1)?;
                    let LayerKind::Shape(s) = &layer.kind else {
                        unreachable!()
                    };
                    let VectorShape::Path(data) = &s.shape else {
                        unreachable!()
                    };
                    self.commands += data.commands.len();
                    // The renderer rasterizes at the larger axis scale before placement.
                    let placed = layer.size().unwrap() * layer.transform.scale.abs().max_element();
                    self.pixels = self
                        .pixels
                        .saturating_add((placed.x * placed.y).ceil() as u64);
                    if self.commands > 131072 || self.pixels > 67_108_864 {
                        return Err(COMPLEX);
                    }
                    layer
                }
                Node::Group(g) => {
                    let members = self.children(g, depth + 1)?;
                    if members.is_empty() {
                        continue;
                    }
                    if members.len() == 1 && g.id().is_empty() {
                        self.doc.layers.last_mut().unwrap().opacity *= g.opacity().get();
                        ids.extend(members);
                        continue;
                    }
                    if g.opacity().get() < 1. {
                        self.pixels += u64::from(self.doc.width) * u64::from(self.doc.height);
                        if self.pixels > 67_108_864 {
                            return Err(COMPLEX);
                        }
                    }
                    let mut layer =
                        Layer::new_group(if g.id().is_empty() { "Group" } else { g.id() });
                    layer.kind = LayerKind::Group(members);
                    layer.opacity = g.opacity().get();
                    layer
                }
                _ => return Err(UNSUPPORTED),
            };
            if self.doc.layers.len() >= 4096 {
                return Err(COMPLEX);
            }
            ids.push(self.doc.add_layer(layer));
        }
        Ok(ids)
    }
}

fn rgba(c: usvg::Color, alpha: f32) -> Rgba8 {
    Rgba8::new(c.red, c.green, c.blue, (alpha * 255.).round() as u8)
}

fn gradient(p: &usvg::Path, paint: &Paint, opacity: f32) -> Result<(Rgba8, Gradient), IoError> {
    let (base, kind, from, axis): (&usvg::BaseGradient, _, _, _) = match paint {
        Paint::LinearGradient(g) => (
            g,
            GradientKind::Linear,
            Vec2::new(g.x1(), g.y1()),
            Vec2::new(g.x2() - g.x1(), g.y2() - g.y1()),
        ),
        Paint::RadialGradient(g) if g.fx() == g.cx() && g.fy() == g.cy() => (
            g,
            GradientKind::Radial,
            Vec2::new(g.cx(), g.cy()),
            Vec2::X * g.r().get(),
        ),
        _ => return Err(UNSUPPORTED),
    };
    let t = base.transform();
    let matrix = glam::Mat2::from_cols(Vec2::new(t.sx, t.ky), Vec2::new(t.kx, t.sy));
    let a = matrix * from + Vec2::new(t.tx, t.ty);
    let mut aspect = 1.;
    let direction = if kind == GradientKind::Linear {
        // Gradient values are constant along the transformed perpendicular.
        // Projecting onto its normal also handles non-square SVG object boxes.
        let normal = (matrix * axis.perp()).perp().normalize_or_zero();
        normal * normal.dot(matrix * axis)
    } else {
        let x = matrix * axis;
        let y = matrix * axis.perp();
        if x.normalize().dot(y.normalize()).abs() > 1e-5 {
            return Err(UNSUPPORTED);
        }
        aspect = y.length() / x.length();
        x
    };
    let stops = base.stops();
    let first = stops.first().ok_or(UNSUPPORTED)?;
    let last = stops.last().ok_or(UNSUPPORTED)?;
    let color = |s: &usvg::Stop| rgba(s.color(), opacity * s.opacity().get());
    let mut g = Gradient {
        end: color(last),
        kind,
        aspect,
        spread: match base.spread_method() {
            usvg::SpreadMethod::Pad => Spread::Pad,
            usvg::SpreadMethod::Repeat => Spread::Repeat,
            usvg::SpreadMethod::Reflect => Spread::Reflect,
        },
        ..Default::default()
    };
    for (i, s) in stops.iter().enumerate() {
        let position = s.offset().get();
        if (i == 0 && position == 0.) || (i + 1 == stops.len() && position == 1.) {
            continue;
        }
        if g.stops.len() >= Gradient::MAX_INTERIOR {
            return Err(IoError::Svg(
                "Use up to 16 gradient stops including both endpoints",
            ));
        }
        g.stops.push(ColorStop {
            position,
            color: color(s),
        });
    }
    if !g.place(p.data().bounds(), [a, a + direction]) || !g.valid() {
        return Err(UNSUPPORTED);
    }
    Ok((color(first), g))
}

fn path_layer(p: &usvg::Path, number: usize) -> Result<Layer, IoError> {
    let mut color = Rgba8::TRANSPARENT;
    let mut style = Style::default();
    if let Some(fill) = p.fill() {
        let opacity = fill.opacity().get();
        match fill.paint() {
            Paint::Color(c) => color = rgba(*c, opacity),
            Paint::LinearGradient(_) | Paint::RadialGradient(_) => {
                let (start, g) = gradient(p, fill.paint(), opacity)?;
                color = start;
                style.gradient = Some(g);
            }
            _ => return Err(UNSUPPORTED),
        }
    }
    if let Some(stroke) = p.stroke() {
        let Paint::Color(c) = stroke.paint() else {
            return Err(UNSUPPORTED);
        };
        if stroke.dasharray().is_some() {
            return Err(UNSUPPORTED);
        }
        style.stroke = Some(Outline {
            color: rgba(*c, stroke.opacity().get()),
            width: stroke.width().get(),
        });
    }
    if !style.valid() {
        return Err(IoError::Svg("Unsupported stroke width or gradient"));
    }
    let even_odd = p
        .fill()
        .is_some_and(|f| f.rule() == usvg::FillRule::EvenOdd);
    let t = p.abs_transform();
    let x = Vec2::new(t.sx, t.ky);
    let y = Vec2::new(t.kx, t.sy);
    let scale = Vec2::new(x.length(), y.length() * x.perp_dot(y).signum());
    if !scale.is_finite() || scale.abs().min_element() < 1e-6 {
        return Err(UNSUPPORTED);
    }
    let skewed = x.normalize().dot(y.normalize()).abs() > 1e-5;
    let transformed;
    let path = if skewed {
        if style.stroke.is_some() || style.gradient.is_some() {
            return Err(UNSUPPORTED);
        }
        transformed = p.data().clone().transform(t).ok_or(UNSUPPORTED)?;
        &transformed
    } else {
        p.data()
    };
    let (data, origin) = PathData::from_path(path, even_odd).ok_or(COMPLEX)?;
    let name = if p.id().is_empty() {
        format!("Path {number}")
    } else {
        p.id().to_owned()
    };
    let mut layer = Layer::new_shape(
        name,
        ShapeData {
            shape: VectorShape::Path(data),
            color,
            style,
        },
    );
    let drawing = layer.drawing().unwrap();
    layer.visible = p.is_visible();
    layer.transform.translation = origin - drawing.offset;
    if !skewed {
        let center = drawing.size * 0.5;
        let pivot = layer.transform.translation + center;
        layer.transform.scale = scale;
        layer.transform.rotation = x.to_angle();
        layer.transform.translation = x * pivot.x + y * pivot.y + Vec2::new(t.tx, t.ty) - center;
    }
    if !layer.transform.translation.is_finite() {
        return Err(COMPLEX);
    }
    Ok(layer)
}
