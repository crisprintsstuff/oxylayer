//! A bounded, declarative path reader, not a PostScript VM. Only literal
//! numbers and the drawing vocabulary below are accepted. Fail the entire
//! import on procedures, names, image data or any unsupported operation.
use super::{dimensions, IoError, PixelBuffer, MISSING};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

const INVALID: IoError = IoError::Eps("invalid EPS path or bounding box");
const COMPLEX: IoError = IoError::Eps("drawing exceeds the simple path import limits");

#[derive(Clone)]
struct State {
    path: PathBuilder,
    transform: Transform,
    color: Color,
    stroke: Stroke,
}

fn args<const N: usize>(stack: &mut Vec<f32>) -> Result<[f32; N], IoError> {
    let start = stack.len().checked_sub(N).ok_or(INVALID)?;
    let result = stack[start..].try_into().unwrap();
    stack.truncate(start);
    Ok(result)
}

// Approximate each arc with cubic segments no longer than a quarter turn.
fn arc(
    path: &mut PathBuilder,
    [cx, cy, r, start, end]: [f32; 5],
    clockwise: bool,
) -> Result<(), IoError> {
    if r <= 0. || (end - start).abs() > 360. {
        return Err(INVALID);
    }
    let sign = if clockwise { -1. } else { 1. };
    let mut sweep = (end - start) * sign;
    if sweep < 0. {
        sweep += 360.;
    }
    let count = (sweep / 90.).ceil().max(1.) as u32;
    let step = (sign * sweep / count as f32).to_radians();
    let k = 4. / 3. * (step * 0.25).tan();
    let mut angle = start.to_radians();
    let (s, c) = angle.sin_cos();
    if path.is_empty() {
        path.move_to(cx + r * c, cy + r * s);
    } else {
        path.line_to(cx + r * c, cy + r * s);
    }
    for _ in 0..count {
        let (a, b) = angle.sin_cos();
        angle += step;
        let (u, v) = angle.sin_cos();
        path.cubic_to(
            cx + r * (b - k * a),
            cy + r * (a + k * b),
            cx + r * (v + k * u),
            cy + r * (u - k * v),
            cx + r * v,
            cy + r * u,
        );
    }
    Ok(())
}

pub(super) fn bounds(s: &str) -> Option<[f32; 4]> {
    for tag in ["%%HiResBoundingBox:", "%%BoundingBox:"] {
        for line in s.split(['\r', '\n']) {
            if let Some(value) = line.strip_prefix(tag) {
                let mut fields = value.split_ascii_whitespace();
                let mut rect = [0_f32; 4];
                if rect.iter_mut().all(|v| {
                    *v = fields
                        .next()
                        .and_then(|x| x.parse().ok())
                        .unwrap_or(f32::NAN);
                    v.abs() <= 1_000_000.
                }) {
                    return Some(rect);
                }
            }
        }
    }
    None
}

pub(super) fn render(data: &[u8]) -> Result<PixelBuffer, IoError> {
    let mut map = None;
    parse(data, |w, h, path, state, op| {
        let map = map.get_or_insert_with(|| Pixmap::new(w, h).unwrap());
        let mut paint = Paint::default();
        paint.set_color(state.color);
        if op.ends_with("stroke") {
            map.stroke_path(&path, &paint, &state.stroke, state.transform, None);
        } else {
            let rule = if op == "eofill" {
                FillRule::EvenOdd
            } else {
                FillRule::Winding
            };
            map.fill_path(&path, &paint, rule, state.transform, None);
        }
        Ok(())
    })?;
    let map = map.ok_or(INVALID)?;
    let (w, h) = (map.width(), map.height());
    let mut bytes = Vec::with_capacity((w * h * 4) as usize);
    for pixel in map.pixels() {
        let c = pixel.demultiply();
        bytes.extend([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    PixelBuffer::from_raw(w, h, bytes).ok_or(INVALID)
}

pub(super) fn layers(data: &[u8]) -> Option<super::artwork::Artwork> {
    let mut art = None;
    parse(data, |w, h, path, state, op| {
        let art = art.get_or_insert_with(|| super::artwork::Artwork::new(w, h));
        let path = if op.ends_with("stroke") {
            if state.stroke.width == 0. {
                return Err(INVALID);
            }
            path.stroke(&state.stroke, 1.).ok_or(INVALID)?
        } else {
            path
        };
        let color = state.color.to_color_u8();
        let fill = oxylayer_core::Rgba8::new(color.red(), color.green(), color.blue(), 255);
        art.add_path(
            path.transform(state.transform).ok_or(INVALID)?,
            fill,
            None,
            op == "eofill",
        )
        .ok_or(COMPLEX)
    })
    .ok()?;
    art
}

fn parse(
    data: &[u8],
    mut paint: impl FnMut(u32, u32, tiny_skia::Path, &State, &str) -> Result<(), IoError>,
) -> Result<(), IoError> {
    if data.len() > 2 * 1024 * 1024 {
        return Err(MISSING);
    }
    let text = std::str::from_utf8(data).map_err(|_| MISSING)?;
    let [left, bottom, right, top] = bounds(text).ok_or(MISSING)?;
    let (w, h) = ((right - left).ceil() as u32, (top - bottom).ceil() as u32);
    dimensions(w, h)?;

    let mut state = State {
        path: PathBuilder::new(),
        transform: Transform::from_row(1., 0., 0., -1., -left, top),
        color: Color::BLACK,
        stroke: Stroke {
            miter_limit: 10.,
            ..Default::default()
        },
    };
    let mut stack = Vec::new();
    let mut saved = Vec::new();
    let mut paints = 0u64;
    let mut segments = 0;
    for line in text.split(['\r', '\n']) {
        if line.trim() == "%%EOF" {
            break;
        }
        let code = line.split('%').next().unwrap_or_default();
        for op in code.split_ascii_whitespace() {
            if let Ok(n) = op.parse::<f32>() {
                if !n.is_finite() || n.abs() > 1_000_000. || stack.len() >= 64 {
                    return Err(COMPLEX);
                }
                stack.push(n);
                continue;
            }
            if state.path.len() > 8192 {
                return Err(COMPLEX);
            }
            match op {
                "newpath" => state.path = PathBuilder::new(),
                "moveto" => {
                    let [x, y] = args(&mut stack)?;
                    state.path.move_to(x, y);
                }
                "lineto" | "rlineto" | "rmoveto" => {
                    let [x, y] = args(&mut stack)?;
                    let p = state.path.last_point().ok_or(INVALID)?;
                    match op {
                        "lineto" => state.path.line_to(x, y),
                        "rlineto" => state.path.line_to(x + p.x, y + p.y),
                        _ => state.path.move_to(x + p.x, y + p.y),
                    }
                }
                "curveto" if !state.path.is_empty() => {
                    let [a, b, c, d, x, y] = args(&mut stack)?;
                    state.path.cubic_to(a, b, c, d, x, y);
                }
                "arc" | "arcn" => arc(&mut state.path, args(&mut stack)?, op == "arcn")?,
                "closepath" => state.path.close(),
                "setrgbcolor" => {
                    let [r, g, b] = args(&mut stack)?;
                    state.color = Color::from_rgba(r, g, b, 1.).ok_or(INVALID)?;
                }
                "setgray" => {
                    let [v] = args(&mut stack)?;
                    state.color = Color::from_rgba(v, v, v, 1.).ok_or(INVALID)?;
                }
                "setlinewidth" => {
                    let [v] = args(&mut stack)?;
                    if !(0.0..=4096.).contains(&v) {
                        return Err(INVALID);
                    }
                    state.stroke.width = v;
                }
                "setlinecap" => {
                    state.stroke.line_cap = match args(&mut stack)? {
                        [0.] => LineCap::Butt,
                        [1.] => LineCap::Round,
                        [2.] => LineCap::Square,
                        _ => return Err(INVALID),
                    }
                }
                "setlinejoin" => {
                    state.stroke.line_join = match args(&mut stack)? {
                        [0.] => LineJoin::Miter,
                        [1.] => LineJoin::Round,
                        [2.] => LineJoin::Bevel,
                        _ => return Err(INVALID),
                    }
                }
                "translate" | "scale" | "rotate" if state.path.is_empty() => {
                    let t = state.transform;
                    state.transform = match op {
                        "translate" => {
                            let [x, y] = args(&mut stack)?;
                            t.pre_translate(x, y)
                        }
                        "scale" => {
                            let [x, y] = args(&mut stack)?;
                            t.pre_scale(x, y)
                        }
                        _ => {
                            let [degrees] = args(&mut stack)?;
                            t.pre_rotate(degrees)
                        }
                    };
                    let t = state.transform;
                    if !t.is_valid()
                        || [t.sx, t.sy, t.kx, t.ky].iter().any(|n| n.abs() > 1024.)
                        || t.tx.abs().max(t.ty.abs()) > 1_000_000.
                    {
                        return Err(COMPLEX);
                    }
                }
                "gsave" if saved.len() < 16 => saved.push(state.clone()),
                "grestore" => state = saved.pop().ok_or(INVALID)?,
                "fill" | "eofill" | "stroke" | "rectfill" | "rectstroke" => {
                    let path = if op.starts_with("rect") {
                        let [x, y, width, height] = args(&mut stack)?;
                        PathBuilder::from_rect(Rect::from_xywh(x, y, width, height).ok_or(INVALID)?)
                    } else {
                        std::mem::take(&mut state.path).finish().ok_or(INVALID)?
                    };
                    paints += 1;
                    segments += path.len();
                    if paints > 4096
                        || paints * w as u64 * h as u64 > 256_000_000
                        || segments > 65536
                    {
                        return Err(COMPLEX);
                    }
                    paint(w, h, path, &state, op)?;
                }
                "showpage" => {}
                _ => return Err(MISSING),
            }
        }
    }
    if !stack.is_empty() || !saved.is_empty() || paints == 0 {
        return Err(INVALID);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxylayer_core::Rgba8;

    #[test]
    fn eps_without_preview_honors_origin_y_axis_and_saved_paths() {
        let ps=b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: -5 10 15 30\n-5 10 translate\n1 0 0 setrgbcolor 0 0 10 5 rectfill\n2 12 moveto 14 12 lineto 8 19 lineto closepath gsave 0 0 1 setrgbcolor fill grestore stroke\nshowpage";
        let b = super::super::decode(ps).unwrap().0;
        assert_eq!(b.get_pixel(2, 18), Some(Rgba8::RED));
        assert_eq!(b.get_pixel(8, 5), Some(Rgba8::BLUE));
        assert_eq!(b.get_pixel(18, 1), Some(Rgba8::TRANSPARENT));
    }

    #[test]
    fn circular_arc_is_filled() {
        let b =
            render(b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 24 24\n12 12 8 0 360 arc fill")
                .unwrap();
        assert_eq!(b.get_pixel(12, 12), Some(Rgba8::BLACK));
        assert_eq!(b.get_pixel(2, 2), Some(Rgba8::TRANSPARENT));
    }

    #[test]
    fn unsupported_tokens_fail_even_after_a_valid_paint() {
        for extra in [
            "unknownOp",
            "/X { fill } def",
            "(file) run",
            "NaN 1 lineto",
            "stroke",
        ] {
            let ps = format!(
                "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n0 0 5 5 rectfill {extra}"
            );
            assert!(render(ps.as_bytes()).is_err());
        }
    }
}
