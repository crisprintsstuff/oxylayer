//! A narrow Illustrator EPS print-page dialect. Read only declarative geometry,
//! RGB paint and bounded image payloads. Never interpret the prolog, execute
//! operators, resolve references or look inside the private editing stream.
//! An unrecognized page discards the whole candidate before preview fallback.
mod image;
use super::{artwork::Artwork, dimensions, paths};
use oxylayer_core::Rgba8;
use oxylayer_vector::Gradient;
use tiny_skia::{Path, PathBuilder};

type Lines<'a> = dyn Iterator<Item = &'a str> + 'a;

fn expect(lines: &mut Lines<'_>, values: &[&str]) -> Option<()> {
    for value in values {
        if lines.next()? != *value {
            return None;
        }
    }
    Some(())
}

fn numbers<const N: usize>(s: &str) -> Option<[f32; N]> {
    let mut fields = s.split_ascii_whitespace();
    let mut out = [0f32; N];
    for x in &mut out {
        *x = fields.next()?.parse().ok()?;
        if !x.is_finite() || x.abs() > 32768. {
            return None;
        }
    }
    fields.next().is_none().then_some(out)
}

fn matrix(s: &str) -> Option<[f32; 6]> {
    numbers(s.strip_prefix('[')?.strip_suffix("]ct")?)
}

fn rgb(s: &str) -> Option<Rgba8> {
    let [r, g, b] = numbers(s)?;
    let byte = |x: f32| (0.0..=1.).contains(&x).then(|| (x * 255.).round() as u8);
    Some(Rgba8::new(byte(r)?, byte(g)?, byte(b)?, 255))
}

// Accept a single axial RGB ramp. Map its direction and endpoint colors
// to OxyLayer's editable two-stop gradient, approximating nonlinear ramps.
fn gradient(
    lines: &mut Lines<'_>,
    resources: &mut Vec<(Rgba8, Rgba8)>,
) -> Option<(Rgba8, Gradient)> {
    expect(lines, &["gsave", "clp"])?;
    let [dx, dy, _, _, _, _] = matrix(lines.next()?)?;
    if dx == 0. && dy == 0. {
        return None;
    }
    let resource = lines.next()?;
    let id = resource
        .split_whitespace()
        .next()?
        .strip_prefix('/')?
        .parse::<usize>()
        .ok()?;
    let paint = format!("/{id} /Gradient get_res clonedict shfill grestore");
    if resource == format!("/{id}") && id == resources.len() && id < 256 {
        expect(
            lines,
            &[
                "<<",
                "/ShadingType 2",
                "/ColorSpace /0 /CSA get_res",
                "/Coords [0 0 1 0 ]",
                "/Domain [0 1 ]",
                "/Extend[ true true]",
                "/Function",
                "<<",
                "/Domain[0 1 ]",
                "/FunctionType 3",
                "/Functions [",
                "<<",
                "/Domain[0 1 ]",
                "/FunctionType 2",
            ],
        )?;
        let mut start = rgb(lines.next()?.strip_prefix("/C0 [")?.strip_suffix(']')?)?;
        let mut end = rgb(lines.next()?.strip_prefix("/C1 [")?.strip_suffix(']')?)?;
        let [power] = numbers(lines.next()?.strip_prefix("/N ")?)?;
        if power <= 0. {
            return None;
        }
        expect(lines, &[">>", "]", "/Bounds []"])?;
        match lines.next()? {
            "/Encode [1 0 ]" => std::mem::swap(&mut start, &mut end),
            "/Encode [0 1 ]" => {}
            _ => return None,
        }
        expect(lines, &[">>", &format!(">>/Gradient add_res {paint}")])?;
        resources.push((start, end));
    } else if resource != paint {
        return None;
    }
    expect(lines, &["}if", "level3 not{"])?;
    // Skip the alternative pre-Level-3 representation of this same paint.
    lines.take(512).find(|s| *s == "}if")?;
    let &(color, end) = resources.get(id)?;
    Some((
        color,
        Gradient {
            end,
            angle: dy.atan2(dx).to_degrees(),
            ..Default::default()
        },
    ))
}

pub(super) fn parse(ps: &[u8]) -> Option<Artwork> {
    if ps.len() > 32 * 1024 * 1024 {
        return None;
    }
    let marker = b"%AI9_PrintingDataEnd";
    let end = ps.windows(marker.len()).position(|s| s == marker)?;
    let text = std::str::from_utf8(&ps[..end]).ok()?;
    let (header, page) = text.split_once("%%EndPageSetup")?;
    if !header.contains("%AI9_PrintingDataBegin") {
        return None;
    }
    let [0., 0., width, height] = paths::bounds(header)? else {
        return None;
    };
    let (w, h) = (width as u32, height as u32);
    dimensions(w, h).ok()?;
    let mut lines = page
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty());
    // These page and clip transforms establish top-left canvas coordinates.
    expect(
        &mut lines,
        &[
            &format!("1 -1 scale 0 -{h} translate"),
            "pgsv",
            "[1 0 0 1 0 0 ]ct",
            "gsave",
            "np",
            "gsave",
            "0 0 mo",
            &format!("0 {h} li"),
            &format!("{w} {h} li"),
            &format!("{w} 0 li"),
            "cp",
            "clp",
        ],
    )?;
    let mut art = Artwork::new(w, h);
    let mut path = PathBuilder::new();
    let mut clips: Vec<Path> = Vec::new();
    let mut stack = Vec::new();
    let mut color = Rgba8::BLACK;
    let mut gradients = Vec::new();
    loop {
        let line = lines.next()?;
        if path.len() > 65536 {
            return None;
        }
        match line {
            "cp" => path.close(),
            "np" => path = PathBuilder::new(),
            "gsave" if stack.len() < 8 => stack.push((color, clips.len())),
            "grestore" => {
                let (saved, len) = stack.pop()?;
                color = saved;
                clips.truncate(len);
            }
            "clp" if !stack.is_empty() && clips.len() < 4 => {
                clips.push(std::mem::take(&mut path).finish()?)
            }
            "false sop" => expect(&mut lines, &["/0", "[/DeviceRGB] /CSA add_res"])?,
            "/0 /CSA get_res setcolorspace" => {}
            "level3{" | "f" if clips.is_empty() => {
                let (fill, ramp) = if line == "f" {
                    (color, None)
                } else {
                    let (fill, ramp) = gradient(&mut lines, &mut gradients)?;
                    (fill, Some(ramp))
                };
                art.add_path(std::mem::take(&mut path).finish()?, fill, ramp, false)?;
            }
            _ if line.ends_with(" mo") => {
                let [x, y] = numbers(line.strip_suffix(" mo")?)?;
                path.move_to(x, y);
            }
            _ if line.ends_with(" li") && !path.is_empty() => {
                let [x, y] = numbers(line.strip_suffix(" li")?)?;
                path.line_to(x, y);
            }
            _ if line.ends_with(" cv") && !path.is_empty() => {
                let [a, b, c, d, x, y] = numbers(line.strip_suffix(" cv")?)?;
                path.cubic_to(a, b, c, d, x, y);
            }
            _ if line.ends_with(" rgb") => color = rgb(line.strip_suffix(" rgb")?)?,
            _ if line == format!("[1 0 0 -1 0 {h} ]ct") && !clips.is_empty() => {
                image::read(&mut lines, &mut art, &clips)?;
            }
            _ if line.starts_with("%ADOBeginClientInjection: EndPageContent") => {
                // Metadata epilogue is outside the drawing. Require a complete page.
                lines
                    .by_ref()
                    .take(8)
                    .find(|s| s.starts_with("%ADOEndClientInjection: EndPageContent"))?;
                expect(
                    &mut lines,
                    &["grestore", "grestore", "pgrs", "%%PageTrailer"],
                )?;
                break;
            }
            _ => return None,
        }
    }
    (stack.is_empty() && path.is_empty() && !art.doc.layers.is_empty()).then_some(art)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(body: &str) -> String {
        format!(
            "%!PS-Adobe-3.0 EPSF-3.0
%%BoundingBox: 0 0 8 8
%AI9_PrintingDataBegin
%%EndPageSetup
1 -1 scale 0 -8 translate
pgsv
[1 0 0 1 0 0 ]ct
gsave
np
gsave
0 0 mo
0 8 li
8 8 li
8 0 li
cp
clp
{body}
%ADOBeginClientInjection: EndPageContent
%ADOEndClientInjection: EndPageContent
grestore
grestore
pgrs
%%PageTrailer
%AI9_PrintingDataEnd"
        )
    }

    #[test]
    fn page_requires_complete_recognized_artwork() {
        let body = "1 1 mo\n1 7 li\n7 7 li\n7 1 4 1 1 1 cv\ncp\n1 0 0 rgb\nf";
        let art = parse(page(body).as_bytes()).unwrap();
        assert_eq!(art.doc.composite().get_pixel(2, 4), Some(Rgba8::RED));
        for suffix in ["unknown", "gsave", "NaN 1 mo", "1 1 mo"] {
            assert!(parse(page(&format!("{body}\n{suffix}")).as_bytes()).is_none());
        }
    }

    #[test]
    fn clipped_planar_rgb_image_keeps_channel_order_and_position() {
        // Two original pixels, red then green. Clip away the right pixel.
        let body = r#"1 1 mo
1 2 li
2 2 li
2 1 li
cp
gsave
clp
[1 0 0 -1 0 8 ]ct
[2 0 0 1 1 6 ]ct
snap_to_device
Adobe_AGM_Image/AGMIMG_fl cf /ASCII85Decode fl /RunLengthDecode filter ddf
<<
/T 1
/W 2
/H 1
/M[2 0 0 -1 0 1 ]
/BC 8
/D[0 1 0 1 0 1 ]
/DS [
[AGMIMG_fl 2 string /rs cvx /pop cvx] cvx
[AGMIMG_fl 2 string /rs cvx /pop cvx] cvx
[AGMIMG_fl 2 string /rs cvx /pop cvx] cvx
]
/O 2
>>
%%BeginBinary: 1
img
"oeQ&rr<%L~>
%%EndBinary
grestore
np"#;
        let art = parse(page(body).as_bytes()).unwrap();
        let buffer = art.doc.layers[0].as_raster().unwrap();
        assert_eq!(buffer.get_pixel(1, 0), Some(Rgba8::new(0, 255, 0, 0)));
        assert_eq!(art.doc.composite().get_pixel(1, 1), Some(Rgba8::RED));
        assert!(parse(page(body).replace("/BC 8", "/BC 16").as_bytes()).is_none());
    }

    #[test]
    fn gradient_resources_preserve_axis_and_endpoints() {
        let mut resources = vec![(Rgba8::RED, Rgba8::BLUE)];
        let mut lines="gsave\nclp\n[0 -5 5 0 4 5 ]ct\n/0 /Gradient get_res clonedict shfill grestore\n}if\nlevel3 not{\n}if".lines();
        let (fill, ramp) = gradient(&mut lines, &mut resources).unwrap();
        assert_eq!(fill, Rgba8::RED);
        assert_eq!(ramp.end, Rgba8::BLUE);
        assert_eq!(ramp.angle, -90.);
    }
}
