//! Inner shadow and glow use the same painted alpha, including transparent
//! stops and strokes. Sliding sums keep cost independent of the blur radius.
use crate::{Rgba8, Style};
use glam::Vec2;
use tiny_skia::{Pixmap, PremultipliedColorU8};

fn blur(alpha: &mut [u8], w: usize, radius: usize) {
    if radius == 0 {
        return;
    }
    let h = alpha.len() / w;
    let mut temp = vec![0; alpha.len()];
    // Transpose as we go, with transparent samples beyond the image edges.
    let pass = |src: &[u8], dst: &mut [u8], width: usize, height: usize, r: usize| {
        for (y, row) in src.chunks_exact(width).enumerate() {
            let mut sum = row.iter().take(r).map(|v| usize::from(*v)).sum::<usize>();
            for x in 0..width {
                if let Some(v) = row.get(x + r) {
                    sum += usize::from(*v);
                }
                if x > r {
                    sum -= usize::from(row[x - r - 1]);
                }
                dst[x * height + y] = ((sum + r) / (2 * r + 1)) as u8;
            }
        }
    };
    for r in [radius.div_ceil(2), radius / 2] {
        if r != 0 {
            pass(alpha, &mut temp, w, h, r);
            pass(&temp, alpha, h, w, r);
        }
    }
}

fn tint(pixel: &mut PremultipliedColorU8, color: Rgba8, coverage: u8, inside: bool) {
    let opacity = (coverage as u32 * color.a as u32 + 127) / 255;
    let alpha = pixel.alpha() as u32;
    let weight = if inside { alpha } else { 255 - alpha };
    let amount = (weight * opacity + 127) / 255;
    let mix = |src: u8, base: u8| {
        let keep = if inside { 255 - opacity } else { 255 };
        ((src as u32 * amount + base as u32 * keep + 127) / 255) as u8
    };
    let out = if inside { alpha } else { alpha + amount } as u8;
    *pixel = PremultipliedColorU8::from_rgba(
        mix(color.r, pixel.red()).min(out),
        mix(color.g, pixel.green()).min(out),
        mix(color.b, pixel.blue()).min(out),
        out,
    )
    .unwrap();
}

pub(crate) fn apply(map: &mut Pixmap, style: &Style, scale: f32, ratio: Vec2) {
    let w = map.width() as usize;
    let h = map.height() as usize;
    let silhouette = |map: &Pixmap| map.pixels().iter().map(|p| p.alpha()).collect::<Vec<_>>();
    if let Some(s) = style.inner_shadow {
        let mut alpha = silhouette(map);
        blur(&mut alpha, w, (s.blur * scale).round().min(128.) as usize);
        let d = (s.offset * ratio).round().as_ivec2();
        for (i, p) in map.pixels_mut().iter_mut().enumerate() {
            if p.alpha() == 0 {
                continue;
            }
            let x = (i % w) as i32 - d.x;
            let y = (i / w) as i32 - d.y;
            let a = if (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
                alpha[y as usize * w + x as usize]
            } else {
                0
            };
            tint(p, s.color, 255 - a, true);
        }
    }
    if let Some(g) = style.glow {
        let mut alpha = silhouette(map);
        blur(&mut alpha, w, (g.width * scale).round().min(256.) as usize);
        for (pixel, a) in map.pixels_mut().iter_mut().zip(alpha) {
            tint(pixel, g.color, a, false);
        }
    }
}
