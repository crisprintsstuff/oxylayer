//! Import supported drawing data or an embedded preview. The PostScript
//! program, Illustrator private data and external references are never run.
mod artwork;
mod paths;
mod print;
use crate::{IoError, PixelBuffer};
use std::io::{Cursor, Read};
use std::path::Path;
use tiff::{decoder::Decoder, tags::Tag};

const INVALID: IoError = IoError::Eps("damaged or incomplete preview");
const MISSING: IoError = IoError::Eps(
    "unsupported drawing commands or missing preview. Re-save the EPS with a TIFF preview or export a PNG",
);
const LIMIT: u64 = 128 * 1024 * 1024;

fn dimensions(w: u32, h: u32) -> Result<(), IoError> {
    if w == 0 || h == 0 || w.max(h) > 16384 || w as u64 * h as u64 > 32 * 1024 * 1024 {
        return Err(IoError::Eps("invalid or oversized preview dimensions"));
    }
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>, IoError> {
    let mut data = Vec::new();
    std::fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err(IoError::Eps("file exceeds 128 MiB"));
    }
    Ok(data)
}

pub fn open(path: &Path, title: &str) -> Result<(crate::Project, &'static str), IoError> {
    let bytes = read(path)?;
    let (ps, preview) = sections(&bytes)?;
    if let Some(art) = print::parse(ps).or_else(|| paths::layers(ps)) {
        return Ok((art.project(title), "EPS artwork"));
    }
    let (image, kind) = raster(ps, preview)?;
    Ok((crate::Project::from_image(title, image), kind))
}

pub fn load(path: &Path) -> Result<(PixelBuffer, &'static str), IoError> {
    let bytes = read(path)?;
    let (ps, preview) = sections(&bytes)?;
    if let Some(art) = print::parse(ps).or_else(|| paths::layers(ps)) {
        return Ok((art.doc.composite(), "EPS artwork"));
    }
    raster(ps, preview)
}

#[cfg(test)]
fn decode(data: &[u8]) -> Result<(PixelBuffer, &'static str), IoError> {
    let (ps, preview) = sections(data)?;
    raster(ps, preview)
}

type Sections<'a> = (&'a [u8], Option<&'a [u8]>);

fn sections(data: &[u8]) -> Result<Sections<'_>, IoError> {
    let mut ps = data;
    if data.starts_with(&[0xc5, 0xd0, 0xd3, 0xc6]) {
        let field = |i: usize| -> Result<usize, IoError> {
            let bytes = data.get(i..i + 4).ok_or(INVALID)?;
            Ok(u32::from_le_bytes(bytes.try_into().unwrap()) as usize)
        };
        let section = |i| -> Result<&[u8], IoError> {
            let start = field(i)?;
            let end = start.checked_add(field(i + 4)?).ok_or(INVALID)?;
            if start < 30 {
                return Err(INVALID);
            }
            data.get(start..end).ok_or(INVALID)
        };
        ps = section(4)?;
        if !ps.starts_with(b"%!PS-Adobe-") {
            return Err(INVALID);
        }
        if field(24)? > 0 {
            return Ok((ps, Some(section(20)?)));
        }
    }
    if !ps.starts_with(b"%!PS-Adobe-") {
        return Err(IoError::Eps("missing EPS header"));
    }
    Ok((ps, None))
}

fn raster(ps: &[u8], preview: Option<&[u8]>) -> Result<(PixelBuffer, &'static str), IoError> {
    if let Some(bytes) = preview {
        return Ok((tiff_preview(bytes)?, "EPS TIFF preview"));
    }
    if ps.windows(15).any(|w| w == b"%%BeginPreview:") {
        return Ok((ascii_preview(ps)?, "EPSI preview"));
    }
    Ok((paths::render(ps)?, "EPS paths"))
}

fn tiff_preview(bytes: &[u8]) -> Result<PixelBuffer, IoError> {
    let mut decoder = Decoder::new(Cursor::new(bytes))?;
    let (width, height) = decoder.dimensions()?;
    dimensions(width, height)?;
    if decoder
        .find_tag_unsigned::<u32>(Tag::Orientation)?
        .unwrap_or(1)
        != 1
    {
        return Err(IoError::Eps("unsupported TIFF preview orientation"));
    }
    if decoder.get_tag_u32(Tag::PhotometricInterpretation)? != 3 {
        let mut reader =
            image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Tiff);
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(LIMIT);
        limits.max_image_width = Some(width);
        limits.max_image_height = Some(height);
        reader.limits(limits);
        return PixelBuffer::from_raw(width, height, reader.decode()?.into_rgba8().into_raw())
            .ok_or(INVALID);
    }
    // The TIFF decoder exposes the tags but cannot expand palette images.
    // Illustrator may store a second, interleaved alpha sample per index.
    let samples = decoder
        .find_tag_unsigned::<u32>(Tag::SamplesPerPixel)?
        .unwrap_or(1);
    let bits = decoder.get_tag_u32_vec(Tag::BitsPerSample)?;
    if !(1..=2).contains(&samples)
        || bits.is_empty()
        || bits.iter().any(|&b| b != 8)
        || decoder
            .find_tag_unsigned::<u32>(Tag::Compression)?
            .unwrap_or(1)
            != 1
        || decoder
            .find_tag_unsigned::<u32>(Tag::PlanarConfiguration)?
            .unwrap_or(1)
            != 1
    {
        return Err(IoError::Eps(
            "expected an uncompressed 8-bit indexed TIFF preview",
        ));
    }
    let palette = decoder.get_tag_u32_vec(Tag::ColorMap)?;
    let offsets = decoder.get_tag_u32_vec(Tag::StripOffsets)?;
    let counts = decoder.get_tag_u32_vec(Tag::StripByteCounts)?;
    let rows = decoder
        .find_tag_unsigned::<u32>(Tag::RowsPerStrip)?
        .unwrap_or(height);
    if rows == 0
        || offsets.len() != height.div_ceil(rows) as usize
        || counts.len() != offsets.len()
        || palette.len() != 768
    {
        return Err(INVALID);
    }
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for (n, (offset, count)) in offsets.into_iter().zip(counts).enumerate() {
        let need = width * samples * rows.min(height - n as u32 * rows);
        if count < need {
            return Err(INVALID);
        }
        let end = offset.checked_add(need).ok_or(INVALID)? as usize;
        for px in bytes
            .get(offset as usize..end)
            .ok_or(INVALID)?
            .chunks_exact(samples as usize)
        {
            let idx = px[0] as usize;
            for channel in [0, 256, 512] {
                out.push((palette[channel + idx] >> 8) as u8);
            }
            out.push(px.get(1).copied().unwrap_or(255));
        }
    }
    PixelBuffer::from_raw(width, height, out).ok_or(INVALID)
}

// EPSI is row-aligned hexadecimal grayscale with zero representing white.
fn ascii_preview(ps: &[u8]) -> Result<PixelBuffer, IoError> {
    let mut lines = ps
        .split(|&b| b == b'\n' || b == b'\r')
        .filter(|l| !l.is_empty());
    let header = lines
        .find_map(|l| l.strip_prefix(b"%%BeginPreview:"))
        .ok_or(MISSING)?;
    let mut fields = std::str::from_utf8(header)
        .map_err(|_| INVALID)?
        .split_whitespace();
    let mut next = || {
        fields
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or(INVALID)
    };
    let (w, h, bits, num_lines) = (next()?, next()?, next()?, next()?);
    dimensions(w, h)?;
    if !matches!(bits, 1 | 2 | 4 | 8) {
        return Err(IoError::Eps("unsupported EPSI bit depth"));
    }
    let stride = (w * bits).div_ceil(8) as usize;
    let expected = stride * h as usize;
    let mut raw = Vec::with_capacity(expected);
    let mut high = None;
    for _ in 0..num_lines {
        let line = lines
            .next()
            .and_then(|l| l.strip_prefix(b"%"))
            .ok_or(INVALID)?;
        for ch in line.iter().filter(|c| !c.is_ascii_whitespace()) {
            let digit = (*ch as char).to_digit(16).ok_or(INVALID)? as u8;
            if let Some(upper) = high.take() {
                if raw.len() >= expected {
                    return Err(INVALID);
                }
                raw.push(upper << 4 | digit)
            } else {
                high = Some(digit)
            }
        }
    }
    if high.is_some()
        || raw.len() != expected
        || !lines.next().is_some_and(|l| l.starts_with(b"%%EndPreview"))
    {
        return Err(INVALID);
    }
    let mask = (1u32 << bits) - 1;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in raw.chunks_exact(stride) {
        for x in 0..w {
            let bit = x * bits;
            let sample = (row[(bit / 8) as usize] as u32 >> (8 - bits - bit % 8)) & mask;
            let v = 255 - (sample * 255 / mask) as u8;
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
    }
    PixelBuffer::from_raw(w, h, rgba).ok_or(INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxylayer_core::Rgba8;

    fn indexed_eps() -> Vec<u8> {
        // Original 2 x 1 indexed image with an extra alpha byte per sample.
        let mut tif = b"II*\0\x08\0\0\0".to_vec();
        let palette = 8 + 2 + 12 * 12 + 4;
        let offset = palette + 768 * 2;
        tif.extend(12u16.to_le_bytes());
        for (tag, kind, n, value) in [
            (256u16, 3u16, 1u32, 2u32),
            (257, 3, 1, 1),
            (258, 3, 1, 8),
            (259, 3, 1, 1),
            (262, 3, 1, 3),
            (273, 4, 1, offset),
            (277, 3, 1, 2),
            (278, 4, 1, 1),
            (279, 4, 1, 4),
            (284, 3, 1, 1),
            (320, 3, 768, palette),
            (338, 3, 1, 2),
        ] {
            tif.extend(tag.to_le_bytes());
            tif.extend(kind.to_le_bytes());
            tif.extend(n.to_le_bytes());
            tif.extend(value.to_le_bytes());
        }
        tif.resize(offset as usize, 0);
        tif[palette as usize + 1] = 255;
        tif[palette as usize + 515] = 255;
        tif.extend([0, 255, 1, 80]);
        let mut eps = vec![0xc5, 0xd0, 0xd3, 0xc6];
        let ps = b"%!PS-Adobe-3.0 EPSF-3.0\n%%EOF";
        for value in [
            30 + tif.len() as u32,
            ps.len() as u32,
            0,
            0,
            30,
            tif.len() as u32,
        ] {
            eps.extend(value.to_le_bytes());
        }
        eps.extend([255, 255]);
        eps.extend(tif);
        eps.extend(ps);
        eps
    }

    #[test]
    fn indexed_preview_supports_alpha_and_rejects_corrupt_offsets() {
        let mut eps = indexed_eps();
        let image = decode(&eps).unwrap().0;
        assert_eq!(image.get_pixel(0, 0), Some(Rgba8::RED));
        assert_eq!(image.get_pixel(1, 0), Some(Rgba8::new(0, 255, 0, 80)));
        for n in 0..30 {
            assert!(decode(&eps[..n]).is_err());
        }
        eps[20..24].fill(255);
        assert!(decode(&eps).is_err());
    }

    #[test]
    fn epsi_rows_include_padding_and_ignore_program() {
        let ps=b"%!PS-Adobe-3.0 EPSF-3.0\r%%BeginPreview: 3 2 1 2\r% A0\r% 40\r%%EndPreview\runknownOp";
        let image = decode(ps).unwrap().0;
        assert_eq!(image.get_pixel(0, 0), Some(Rgba8::BLACK));
        assert_eq!(image.get_pixel(0, 1), Some(Rgba8::WHITE));
        assert!(decode(b"%!PS-Adobe-3.0 EPSF-3.0\nunknownOp").is_err());
        assert!(decode(b"%!PS-Adobe-3.0 EPSF-3.0\n%%BeginPreview: 50000 50000 8 1\n%FF").is_err());
    }
}
