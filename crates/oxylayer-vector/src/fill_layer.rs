//! A rectangular paint surface. Its original bounds remain local to the layer
//! when the document is cropped or the layer is transformed.
use crate::{Drawing, PixelBuffer, Rgba8, Style};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use tiny_skia::{FilterQuality, Paint, PathBuilder, Pixmap, Rect, SpreadMode, Transform};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FillLayer {
    pub width: u32,
    pub height: u32,
    pub color: Rgba8,
    pub style: Style,
    pub tile: Option<ImageTile>,
}

impl FillLayer {
    pub fn solid(width: u32, height: u32, color: Rgba8) -> Self {
        Self {
            width,
            height,
            color,
            style: Style::default(),
            tile: None,
        }
    }

    pub fn valid(&self) -> bool {
        (1..=32768).contains(&self.width)
            && (1..=32768).contains(&self.height)
            && self.width * self.height <= 100_000_000
            && self.style.valid()
            && self.style.stroke.is_none()
            && self.style.shadow.is_none()
            && self.style.glow.is_none()
            && self.style.inner_shadow.is_none()
            && self.tile.as_ref().is_none_or(|t| {
                self.style.gradient.is_none() && self.style.pattern.is_none() && t.valid()
            })
    }

    pub fn drawing(&self) -> Drawing {
        let (w, h) = (self.width as f32, self.height as f32);
        let path = Rect::from_xywh(0., 0., w, h).map(PathBuilder::from_rect);
        let mut drawing = Drawing::new(path, w, h, self.color, self.style.clone());
        drawing.tile = self.tile.clone();
        drawing
    }
}

/// Embed pixels, never a reference to the source document or a local file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageTile {
    pub image: PixelBuffer,
    pub scale: f32,
    pub angle: f32,
    pub offset: Vec2,
}

impl ImageTile {
    pub const MAX_SIDE: u32 = 4096;

    pub fn new(image: PixelBuffer) -> Self {
        Self {
            image,
            scale: 1.,
            angle: 0.,
            offset: Vec2::ZERO,
        }
    }

    pub fn valid(&self) -> bool {
        let (w, h) = (self.image.width(), self.image.height());
        (1..=Self::MAX_SIDE).contains(&w)
            && (1..=Self::MAX_SIDE).contains(&h)
            && self.image.as_raw().len() == (w * h * 4) as usize
            && (0.01..=10.).contains(&self.scale)
            && (-180.0..=180.).contains(&self.angle)
            && self.offset.is_finite()
            && self.offset.abs().max_element() <= 32768.
    }

    pub(crate) fn paint(&self, target: &mut Pixmap, ratio: Vec2) {
        if !self.valid() {
            return;
        }
        let mut source = Pixmap::new(self.image.width(), self.image.height()).unwrap();
        for (dst, &[r, g, b, a]) in source
            .pixels_mut()
            .iter_mut()
            .zip(self.image.as_raw().as_chunks::<4>().0)
        {
            *dst = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
        }
        // Repeat in the layer's own coordinates. Apply the rasterization
        // ratio last so previews preserve the same number of repetitions.
        let matrix = Transform::from_scale(self.scale, self.scale)
            .post_rotate(self.angle)
            .post_translate(self.offset.x, self.offset.y)
            .post_scale(ratio.x, ratio.y);
        let paint = Paint {
            shader: tiny_skia::Pattern::new(
                source.as_ref(),
                SpreadMode::Repeat,
                FilterQuality::Bilinear,
                1.,
                matrix,
            ),
            ..Default::default()
        };
        let rect = Rect::from_xywh(0., 0., target.width() as f32, target.height() as f32).unwrap();
        target.fill_rect(rect, &paint, Transform::identity(), None);
    }
}
