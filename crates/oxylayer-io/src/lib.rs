mod eps;
mod project;
mod svg;
pub use project::{Effects, PreviewCache, Project};

use image::{DynamicImage, ImageBuffer, ImageFormat, Rgba};
use oxylayer_core::{Document, LayerKind, PixelBuffer};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

#[derive(thiserror::Error, Debug)]
pub enum IoError {
    #[error("SVG error. {0}")]
    Svg(&'static str),
    #[error("EPS import failed. {0}")]
    Eps(&'static str),
    #[error("EPS TIFF preview error. {0}")]
    Preview(#[from] tiff::TiffError),
    #[error("File system error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Image codec error: {0}")]
    Image(#[from] image::ImageError),
    #[error("PNG encoding error: {0}")]
    Png(#[from] png::EncodingError),
    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Invalid document file format")]
    InvalidFormat,
}

// Print metadata is optional. Ignore unknown units and non-square densities.
// A failed metadata read must never prevent opening a decodable image.
fn image_dpi(path: &Path) -> Option<f32> {
    use std::io::{BufReader, Seek};
    let mut file = BufReader::new(File::open(path).ok()?);
    let mut header = [0; 18];
    file.read_exact(&mut header).ok()?;
    let dpi = if header.starts_with(b"\x89PNG\r\n\x1a\n") {
        file.rewind().ok()?;
        let mut decoder = png::Decoder::new(file);
        decoder.set_ignore_text_chunk(true);
        decoder.set_ignore_iccp_chunk(true);
        let dims = decoder.read_info().ok()?.info().pixel_dims?;
        if dims.unit != png::Unit::Meter || dims.xppu != dims.yppu {
            return None;
        }
        dims.xppu as f32 * 0.0254
    } else if header.starts_with(&[0xff, 0xd8, 0xff, 0xe0])
        && u16::from_be_bytes([header[4], header[5]]) >= 16
        && &header[6..11] == b"JFIF\0"
        && header[14..16] == header[16..18]
    {
        let density = u16::from_be_bytes([header[14], header[15]]) as f32;
        match header[13] {
            1 => density,
            2 => density * 2.54,
            _ => return None,
        }
    } else {
        return None;
    };
    (1.0..=9600.).contains(&dpi.round()).then(|| dpi.round())
}

pub struct ImageCodec;

impl ImageCodec {
    pub fn is_svg(path: &Path) -> bool {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    }

    pub fn is_eps(path: &Path) -> bool {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("eps") || ext.eq_ignore_ascii_case("epsi"))
    }

    /// Open supported EPS and SVG drawings as editable layers. Use a single
    /// raster layer for preview-only files and ordinary bitmap formats.
    pub fn open_image(path: &Path) -> Result<(Project, Option<&'static str>), IoError> {
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled");
        if Self::is_svg(path) {
            return svg::open(path, title).map(|p| (p, Some("SVG artwork")));
        }
        if Self::is_eps(path) {
            return eps::open(path, title).map(|(project, source)| (project, Some(source)));
        }
        let mut project = Project::from_image(title, Self::load_image(path)?);
        if let Some(dpi) = image_dpi(path) {
            project.document.dpi = dpi;
        }
        Ok((project, None))
    }

    /// Loads an image file into a PixelBuffer
    pub fn load_image<P: AsRef<Path>>(path: P) -> Result<PixelBuffer, IoError> {
        Self::import_image(path.as_ref()).map(|(buffer, _)| buffer)
    }

    /// Include the EPS source type so the editor can distinguish a preview
    /// from paths rendered at one pixel per point.
    pub fn import_image(path: &Path) -> Result<(PixelBuffer, Option<&'static str>), IoError> {
        if Self::is_svg(path) {
            let project = svg::open(path, "SVG")?;
            return Ok((project.document.composite(), Some("SVG artwork")));
        }
        if Self::is_eps(path) {
            return eps::load(path).map(|(buffer, source)| (buffer, Some(source)));
        }
        let img = image::open(path)?.to_rgba8();
        let (width, height) = img.dimensions();
        let raw = img.into_raw();
        Ok((PixelBuffer::from_raw(width, height, raw).unwrap(), None))
    }

    /// Saves PixelBuffer as PNG
    pub fn save_png<P: AsRef<Path>>(buffer: &PixelBuffer, path: P) -> Result<(), IoError> {
        let w = buffer.width();
        let h = buffer.height();
        let img: ImageBuffer<Rgba<u8>, _> =
            ImageBuffer::from_raw(w, h, buffer.as_raw().to_vec()).expect("Valid buffer dimensions");
        write_atomic(path.as_ref(), |file| {
            img.write_to(file, ImageFormat::Png)?;
            Ok(())
        })
    }

    pub fn save_png_with_dpi(buffer: &PixelBuffer, path: &Path, dpi: u16) -> Result<(), IoError> {
        let ppm = (f64::from(dpi) / 0.0254).round() as u32;
        write_atomic(path, |file| {
            let mut encoder = png::Encoder::new(file, buffer.width(), buffer.height());
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_pixel_dims(Some(png::PixelDimensions {
                xppu: ppm,
                yppu: ppm,
                unit: png::Unit::Meter,
            }));
            let mut writer = encoder.write_header()?;
            writer.write_image_data(buffer.as_raw())?;
            writer.finish()?;
            Ok(())
        })
    }

    /// Saves PixelBuffer as JPEG
    pub fn save_jpeg<P: AsRef<Path>>(
        buffer: &PixelBuffer,
        path: P,
        quality: u8,
    ) -> Result<(), IoError> {
        Self::save_jpeg_with_dpi(buffer, path.as_ref(), quality, None)
    }

    pub fn save_jpeg_with_dpi(
        buffer: &PixelBuffer,
        path: &Path,
        quality: u8,
        dpi: Option<u16>,
    ) -> Result<(), IoError> {
        use image::codecs::jpeg::{JpegEncoder, PixelDensity};
        let w = buffer.width();
        let h = buffer.height();
        let img: ImageBuffer<Rgba<u8>, _> =
            ImageBuffer::from_raw(w, h, buffer.as_raw().to_vec()).expect("Valid buffer dimensions");
        // Convert to RGB for standard JPEG
        let rgb_img = DynamicImage::ImageRgba8(img).to_rgb8();
        write_atomic(path, |file| {
            let mut encoder = JpegEncoder::new_with_quality(file, quality.clamp(1, 100));
            if let Some(dpi) = dpi {
                encoder.set_pixel_density(PixelDensity::dpi(dpi));
            }
            encoder.encode_image(&rgb_img)?;
            Ok(())
        })
    }

    /// Saves PixelBuffer as WebP
    pub fn save_webp<P: AsRef<Path>>(buffer: &PixelBuffer, path: P) -> Result<(), IoError> {
        let w = buffer.width();
        let h = buffer.height();
        let img: ImageBuffer<Rgba<u8>, _> =
            ImageBuffer::from_raw(w, h, buffer.as_raw().to_vec()).expect("Valid buffer dimensions");
        write_atomic(path.as_ref(), |file| {
            img.write_to(file, ImageFormat::WebP)?;
            Ok(())
        })
    }
}

pub struct ProjectFile;

impl ProjectFile {
    const MAGIC: &'static [u8; 4] = b"OXY1";

    /// Saves full non-destructive document to compressed `.oxy` archive
    pub fn save<P: AsRef<Path>>(doc: &Document, path: P) -> Result<(), IoError> {
        Self::write(doc, path.as_ref())
    }

    /// Load a layered document from an OXY1 archive.
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Document, IoError> {
        Ok(serde_json::from_slice(&Self::read(path.as_ref())?)?)
    }

    /// Save a project with the optional document effects.
    pub fn save_project<P: AsRef<Path>>(project: &Project, path: P) -> Result<(), IoError> {
        Self::write(project, path.as_ref())
    }

    /// Open a project. Older OXY1 documents default to disabled effects.
    pub fn load_project<P: AsRef<Path>>(path: P) -> Result<Project, IoError> {
        // A flattened serde struct buffers every sample in a generic value
        // before decoding. Read the typed document directly, then scan the
        // same OXY1 bytes for effects, skipping the raster arrays.
        #[derive(Deserialize)]
        struct Settings {
            #[serde(default)]
            effects: Effects,
        }
        let bytes = Self::read(path.as_ref())?;
        let project = Project {
            document: serde_json::from_slice(&bytes)?,
            effects: serde_json::from_slice::<Settings>(&bytes)?.effects,
        };
        let doc = &project.document;
        let valid_buffer =
            |buf: &PixelBuffer| pixel_bytes(buf.width(), buf.height()) == Some(buf.as_raw().len());
        if doc.layer_tree().is_none()
            || doc.guides.len() > oxylayer_core::Guide::LIMIT
            || doc.guides.iter().any(|g| !g.position.is_finite())
            || pixel_bytes(doc.width, doc.height).is_none()
            || project.effects.stack.iter().any(|e| !e.valid())
            || project
                .effects
                .vignette_mix
                .is_some_and(|mix| !(0.0..=1.).contains(&mix))
            || doc.layers.iter().any(|layer| {
                !layer.mask_settings.valid()
                    || layer.effects.iter().any(|e| !e.valid())
                    || match &layer.kind {
                        LayerKind::Text(text) => !text.valid(),
                        LayerKind::Shape(shape) => !shape.valid(),
                        LayerKind::Fill(f) => {
                            !f.valid()
                                || layer
                                    .mask
                                    .as_ref()
                                    .is_some_and(|m| (m.width(), m.height()) != (f.width, f.height))
                        }
                        LayerKind::Raster(buf) => !valid_buffer(buf),
                        LayerKind::Group(_) | LayerKind::Adjustment => false,
                    }
                    || layer.mask.as_ref().is_some_and(|buf| !valid_buffer(buf))
            })
        {
            return Err(IoError::InvalidFormat);
        }
        Ok(project)
    }

    fn write(value: &impl Serialize, path: &Path) -> Result<(), IoError> {
        let json_bytes = serde_json::to_vec(value)?;
        let compressed = zstd::encode_all(&json_bytes[..], 3)?;
        write_atomic(path, |file| {
            file.write_all(Self::MAGIC)?;
            file.write_all(&compressed)?;
            Ok(())
        })
    }

    fn read(path: &Path) -> Result<Vec<u8>, IoError> {
        let mut file = File::open(path)?;
        let mut magic = [0u8; 4];
        file.read_exact(&mut magic)?;

        if &magic != Self::MAGIC {
            return Err(IoError::InvalidFormat);
        }

        Ok(zstd::decode_all(file)?)
    }
}

fn pixel_bytes(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)
}

/// Replace a local file only after its sibling temporary file is complete.
pub fn write_atomic(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), IoError>,
) -> Result<(), IoError> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    write(temporary.as_file_mut())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_atomic_write_preserves_the_previous_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preserved.oxy");
        std::fs::write(&path, b"original").unwrap();

        let result = write_atomic(&path, |file| {
            file.write_all(b"partial")?;
            Err(std::io::Error::other("interrupted write").into())
        });

        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
