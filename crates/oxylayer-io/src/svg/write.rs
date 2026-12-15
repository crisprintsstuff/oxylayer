use super::*;
use crate::{write_atomic, ImageCodec};
use oxylayer_core::{BlendMode, LayerInfo};
use std::io::Write;

const APPEARANCE: IoError = IoError::Svg(
    "Use PNG for effects, shadows, glow, patterns, angular fills, non-centered strokes, clipping, masks or blend modes",
);

fn color(c: Rgba8) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

impl ImageCodec {
    /// Export editable vector outlines. Keep canvas coordinates when exporting
    /// a selection, so the artwork can be placed back at the same location.
    pub fn save_svg(project: &Project, selection: bool, path: &Path) -> Result<(), IoError> {
        let doc = &project.document;
        let effects = &project.effects;
        if !selection
            && (effects.vignette_enabled
                || effects.focus_enabled
                || !effects.color_adjustments.is_identity()
                || effects.stack.iter().any(|e| e.is_active()))
        {
            return Err(APPEARANCE);
        }
        let mut tree = doc.layer_tree().ok_or(IoError::InvalidFormat)?;
        if selection {
            // Keep ancestor opacity and grouping, but exclude unrelated siblings.
            for i in 0..tree.len() {
                if tree[i].included {
                    if let Some(parent) = tree[i].parent {
                        tree[parent].included = true;
                    }
                } else {
                    tree[i].visible = false;
                }
            }
        }
        let (w, h) = (doc.width, doc.height);
        let mut out = Vec::new();
        writeln!(
            out,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#
        )?;
        if !selection {
            if let Some(bg) = doc.background_color {
                rect(&mut out, w, h, bg, 1.)?;
            }
        }
        if !write_layers(doc, &tree, &mut out, 0, tree.len())? {
            return Err(IoError::Svg("No visible artwork to export"));
        }
        writeln!(out, "</svg>")?;
        write_atomic(path, |f| {
            f.write_all(&out)?;
            Ok(())
        })
    }
}

fn rect(out: &mut Vec<u8>, w: u32, h: u32, c: Rgba8, opacity: f32) -> Result<(), IoError> {
    writeln!(
        out,
        r#"<rect width="{w}" height="{h}" fill="{}" fill-opacity="{}"/>"#,
        color(c),
        opacity * c.a as f32 / 255.
    )?;
    Ok(())
}

fn write_layers(
    doc: &Document,
    tree: &[LayerInfo],
    out: &mut Vec<u8>,
    start: usize,
    end: usize,
) -> Result<bool, IoError> {
    let mut any = false;
    for i in start..end {
        let layer = &doc.layers[i];
        if tree[i].parent.unwrap_or(tree.len()) != end || !tree[i].visible || layer.opacity <= 0. {
            continue;
        }
        if layer.mask.is_some()
            || layer.is_clipping_mask
            || layer.has_active_effects()
            || layer.blend_mode != BlendMode::Normal
        {
            return Err(APPEARANCE);
        }
        // Generate identifiers independently of user-controlled layer names.
        let (fill, style) = match &layer.kind {
            // Active adjustments were rejected by the appearance check.
            LayerKind::Adjustment => continue,
            LayerKind::Group(_) => {
                writeln!(out, r#"<g id="group-{i}" opacity="{}">"#, layer.opacity)?;
                any |= write_layers(doc, tree, out, tree[i].first, i)?;
                writeln!(out, "</g>")?;
                continue;
            }
            LayerKind::Raster(b) => {
                if b.as_raw().iter().skip(3).step_by(4).all(|a| *a == 0) {
                    continue;
                }
                if layer.transform == Default::default()
                    && (b.width(), b.height()) == (doc.width, doc.height)
                {
                    if let Some(c) = b.get_pixel(0, 0).filter(|c| {
                        b.as_raw()
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .all(|px| *px == c.to_array())
                    }) {
                        rect(out, doc.width, doc.height, c, layer.opacity)?;
                        any = true;
                        continue;
                    }
                }
                return Err(IoError::Svg(
                    "Hide photos or export only selected vector layers",
                ));
            }
            LayerKind::Fill(f) if f.tile.is_some() => return Err(APPEARANCE),
            LayerKind::Fill(f) => (f.color, &f.style),
            LayerKind::Shape(s) => (s.color, &s.style),
            LayerKind::Text(t) => (t.color, &t.style),
        };
        if style.shadow.is_some()
            || style.inner_shadow.is_some()
            || style.glow.is_some()
            || style.pattern.is_some()
            || (style.stroke.is_some() && style.stroke_position != StrokePosition::Center)
        {
            return Err(APPEARANCE);
        }
        let drawing = layer.drawing().unwrap();
        let Some(outline) = drawing.outline() else {
            continue;
        };
        let (path, origin) = PathData::from_path(outline, drawing.even_odd()).ok_or(COMPLEX)?;
        let d = path.svg_path(origin);
        let m = layer.transform.to_affine2(drawing.size.x, drawing.size.y)
            * glam::Affine2::from_translation(drawing.offset);
        if !m.is_finite() {
            return Err(COMPLEX);
        }
        let [a, b, c, e, x, y] = m.to_cols_array();
        let rule = if path.even_odd { "evenodd" } else { "nonzero" };
        let paint = if let Some(g) = &style.gradient {
            let bounds = outline.bounds();
            let spread = match g.spread {
                Spread::Pad => "pad",
                Spread::Repeat => "repeat",
                Spread::Reflect => "reflect",
            };
            let tag = match g.kind {
                GradientKind::Linear => {
                    let [from, to] = g.endpoints(bounds);
                    writeln!(
                        out,
                        r#"<defs><linearGradient id="paint-{i}" gradientUnits="userSpaceOnUse" spreadMethod="{spread}" x1="{}" y1="{}" x2="{}" y2="{}">"#,
                        from.x, from.y, to.x, to.y
                    )?;
                    "linearGradient"
                }
                GradientKind::Radial => {
                    let [a, b, c, d, x, y] = g.radial_matrix(bounds);
                    writeln!(
                        out,
                        r#"<defs><radialGradient id="paint-{i}" gradientUnits="userSpaceOnUse" spreadMethod="{spread}" cx="0" cy="0" r="1" gradientTransform="matrix({a} {b} {c} {d} {x} {y})">"#
                    )?;
                    "radialGradient"
                }
                GradientKind::Angular => return Err(APPEARANCE),
            };
            for stop in g.colors(fill) {
                writeln!(
                    out,
                    r#"<stop offset="{}" stop-color="{}" stop-opacity="{}"/>"#,
                    stop.position,
                    color(stop.color),
                    stop.color.a as f32 / 255.
                )?;
            }
            writeln!(out, "</{tag}></defs>")?;
            format!(r#"fill="url(#paint-{i})""#)
        } else {
            format!(
                r#"fill="{}" fill-opacity="{}""#,
                color(fill),
                fill.a as f32 / 255.
            )
        };
        write!(
            out,
            r#"<path id="path-{i}" d="{d}" transform="matrix({a} {b} {c} {e} {x} {y})" opacity="{}" fill-rule="{rule}" {paint}"#,
            layer.opacity
        )?;
        if let Some(s) = style.stroke {
            write!(
                out,
                r#" stroke="{}" stroke-width="{}" stroke-opacity="{}" stroke-linejoin="round""#,
                color(s.color),
                s.width,
                s.color.a as f32 / 255.
            )?;
        }
        writeln!(out, "/>")?;
        any = true;
    }
    Ok(any)
}
