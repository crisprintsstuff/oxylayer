use super::{expect, matrix, Artwork, Lines};
use glam::Vec2;
use oxylayer_core::{Layer, PixelBuffer};
use tiny_skia::{FillRule, Mask, Path, Transform};

fn ascii85(lines: &mut Lines<'_>) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut value = 0u64;
    let mut count = 0;
    loop {
        let line = lines.next()?;
        let end = line.strip_suffix("~>");
        for c in end
            .unwrap_or(line)
            .bytes()
            .filter(|c| !c.is_ascii_whitespace())
        {
            match c {
                b'z' if count == 0 => bytes.extend([0; 4]),
                b'!'..=b'u' => {
                    value = value * 85 + (c - b'!') as u64;
                    count += 1;
                    if count == 5 {
                        bytes.extend(u32::try_from(value).ok()?.to_be_bytes());
                        count = 0;
                        value = 0;
                    }
                }
                _ => return None,
            }
            if bytes.len() > 32 * 1024 * 1024 {
                return None;
            }
        }
        if end.is_some() {
            break;
        }
    }
    if count == 1 {
        return None;
    }
    if count > 1 {
        for _ in count..5 {
            value = value * 85 + 84;
        }
        bytes.extend_from_slice(&u32::try_from(value).ok()?.to_be_bytes()[..count - 1]);
    }
    Some(bytes)
}

fn run_length(mut data: &[u8], expected: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(expected);
    loop {
        let (&code, rest) = data.split_first()?;
        if code == 128 {
            return (out.len() == expected && rest.is_empty()).then_some(out);
        }
        let n = if code < 128 {
            code as usize + 1
        } else {
            257 - code as usize
        };
        if n > expected - out.len() {
            return None;
        }
        if code < 128 {
            let (bytes, tail) = rest.split_at_checked(n)?;
            out.extend_from_slice(bytes);
            data = tail;
        } else {
            let (&byte, tail) = rest.split_first()?;
            out.resize(out.len() + n, byte);
            data = tail;
        }
    }
}

pub(super) fn read(lines: &mut Lines<'_>, art: &mut Artwork, clips: &[Path]) -> Option<()> {
    let [width, 0., 0., height, x, y] = matrix(lines.next()?)? else {
        return None;
    };
    if width < 0.1 || height < 0.1 {
        return None;
    }
    let top_left = Vec2::new(x, art.doc.height as f32 - y - height);
    expect(
        lines,
        &[
            "snap_to_device",
            "Adobe_AGM_Image/AGMIMG_fl cf /ASCII85Decode fl /RunLengthDecode filter ddf",
            "<<",
            "/T 1",
        ],
    )?;
    let w = lines.next()?.strip_prefix("/W ")?.parse::<u32>().ok()?;
    let h = lines.next()?.strip_prefix("/H ")?.parse::<u32>().ok()?;
    super::dimensions(w, h).ok()?;
    art.reserve(w as u64 * h as u64, clips.iter().map(Path::len).sum())?;
    let row = format!("[AGMIMG_fl {w} string /rs cvx /pop cvx] cvx");
    expect(
        lines,
        &[
            &format!("/M[{w} 0 0 -{h} 0 {h} ]"),
            "/BC 8",
            "/D[0 1 0 1 0 1 ]",
            "/DS [",
            &row,
            &row,
            &row,
            "]",
            "/O 2",
            ">>",
            "%%BeginBinary: 1",
            "img",
        ],
    )?;
    let samples = run_length(&ascii85(lines)?, (w * h * 3) as usize)?;
    expect(lines, &["%%EndBinary"])?;
    let size = Vec2::new(w as f32, h as f32);
    let placed = Vec2::new(width, height);
    let ratio = size / placed;
    let transform = Transform::from_scale(ratio.x, ratio.y).pre_translate(-top_left.x, -top_left.y);
    let mut mask = Mask::new(w, h)?;
    mask.data_mut().fill(255);
    for clip in clips {
        mask.intersect_path(clip, FillRule::Winding, true, transform);
    }
    // Planar RGB scanlines. Bake the intersection of the page clips into alpha.
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let w = w as usize;
    for (row, alpha) in samples.chunks_exact(3 * w).zip(mask.data().chunks_exact(w)) {
        for i in 0..w {
            rgba.extend([row[i], row[w + i], row[2 * w + i], alpha[i]]);
        }
    }
    let mut layer = Layer::new_raster(
        format!("Image {}", art.doc.layer_count() + 1),
        PixelBuffer::from_raw(w as u32, h, rgba)?,
    );
    layer.transform.scale = placed / size;
    layer.transform.translation = top_left + (placed - size) * 0.5;
    art.doc.add_layer(layer);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enforce_exact_lengths_and_reject_invalid_streams() {
        assert_eq!(run_length(&[255, 2, 0, 3, 128], 3).unwrap(), [2, 2, 3]);
        for bytes in [&[129, 2, 128][..], &[2, 3], &[254, 1], &[254, 1, 128, 0]] {
            assert!(run_length(bytes, 3).is_none());
        }
        for input in ["!~>", "!z~>", "uuuuu~>", "!!!!!", "v~>"] {
            assert!(ascii85(&mut input.lines()).is_none());
        }
        assert_eq!(ascii85(&mut "z!!~>".lines()).unwrap(), [0; 5]);
    }
}
