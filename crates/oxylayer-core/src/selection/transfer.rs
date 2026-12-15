//! Transfer regions without resampling source pixels. Clipboard images use
//! canvas coordinates, while lifted layers retain their original resolution.
use super::Selection;
use crate::{Layer, LayerId, LayerKind, PixelBuffer};
use glam::Vec2;
use rayon::prelude::*;

fn crop(source: &PixelBuffer, [x, y, w, h]: [u32; 4]) -> PixelBuffer {
    let mut out = PixelBuffer::new(w, h);
    let stride = source.width() as usize * 4;
    for (i, row) in out
        .as_raw_mut()
        .chunks_exact_mut(w as usize * 4)
        .enumerate()
    {
        let start = (i + y as usize) * stride + x as usize * 4;
        row.copy_from_slice(&source.as_raw()[start..start + row.len()]);
    }
    out
}

impl Selection {
    pub fn all(width: u32, height: u32) -> Self {
        Self {
            width: width as usize,
            height: height as usize,
            coverage: std::sync::Arc::new(vec![255; width as usize * height as usize]),
        }
    }

    /// Left, top, width and height including the feathered edge.
    pub fn bounds(&self) -> Option<[u32; 4]> {
        bounds(self.width, &self.coverage)
    }

    /// Copy Merged is sampled after all canvas effects. Erase hidden RGB
    /// before transferring transparent pixels to the system clipboard.
    pub fn copy_canvas(&self, image: &PixelBuffer) -> Option<(PixelBuffer, Vec2)> {
        if (image.width() as usize, image.height() as usize) != (self.width, self.height) {
            return None;
        }
        let rect @ [x, y, w, _] = self.bounds()?;
        let mut out = crop(image, rect);
        let any = out
            .as_raw_mut()
            .par_chunks_exact_mut(w as usize * 4)
            .enumerate()
            .map(|(i, row)| {
                let start = (y as usize + i) * self.width + x as usize;
                let mut visible = false;
                for (px, &a) in row
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(&self.coverage[start..])
                {
                    px[3] = scale(px[3], a);
                    if px[3] == 0 {
                        *px = [0; 4];
                    } else {
                        visible = true;
                    }
                }
                visible
            })
            .reduce(|| false, |a, b| a || b);
        any.then_some((out, Vec2::new(x as f32, y as f32)))
    }

    fn selected_alpha(&self, layer: &Layer) -> Option<Vec<u8>> {
        let source = layer.as_raster()?;
        let (w, h) = (source.width(), source.height());
        layer.transform.to_inverse_affine2(w as f32, h as f32)?;
        if w == 0
            || h == 0
            || layer
                .mask
                .as_ref()
                .is_some_and(|m| (m.width(), m.height()) != (w, h))
        {
            return None;
        }
        let forward = layer.transform.to_affine2(w as f32, h as f32);
        let mask = layer.local_mask();
        let mut alpha = vec![0; w as usize * h as usize];
        alpha
            .par_chunks_mut(w as usize)
            .enumerate()
            .for_each(|(y, row)| {
                for (x, a) in row.iter_mut().enumerate() {
                    let index = (y * w as usize + x) * 4 + 3;
                    let original = source.as_raw()[index];
                    if original == 0 || mask.as_ref().is_some_and(|m| m.as_raw()[index] == 0) {
                        continue;
                    }
                    let p = forward.transform_point2(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                    *a = scale(original, self.sample(p));
                }
            });
        Some(alpha)
    }

    /// Cutting to the system clipboard only needs the remaining pixels.
    /// Avoid constructing an extra cropped layer and mask.
    pub fn cut_remainder(&self, layer: &Layer) -> Option<PixelBuffer> {
        let source = layer.as_raster()?;
        let alpha = self.selected_alpha(layer)?;
        alpha
            .iter()
            .any(|&a| a != 0)
            .then(|| subtract(source, &alpha))
    }

    /// Split the image at layer pixel centers, just like Clear and Fill.
    /// The original is never mutated. The caller can still cancel a drag or
    /// fail to write the clipboard without changing history or the document.
    pub fn lift(&self, layer: &Layer, cut: bool) -> Option<(Layer, Option<PixelBuffer>)> {
        let source = layer.as_raster()?;
        let w = source.width();
        let forward = layer.transform.to_affine2(w as f32, source.height() as f32);
        let alpha = self.selected_alpha(layer)?;
        let rect @ [x, y, width, height] = bounds(w as usize, &alpha)?;
        let mut pixels = crop(source, rect);
        let remaining = cut.then(|| subtract(source, &alpha));
        for (i, row) in pixels
            .as_raw_mut()
            .chunks_exact_mut(width as usize * 4)
            .enumerate()
        {
            let start = (y as usize + i) * w as usize + x as usize;
            for (j, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let a = alpha[start + j];
                if a == 0 {
                    *px = [0; 4];
                } else {
                    px[3] = a;
                }
            }
        }
        let mut part = layer.clone();
        part.id = LayerId::new();
        part.name = "Selection".into();
        part.locked = false;
        part.is_clipping_mask = false;
        part.kind = LayerKind::Raster(pixels);
        part.mask = layer.local_mask().map(|mask| crop(&mask, rect));
        part.mask_settings = Default::default();
        // A smaller buffer changes the pivot in pixels. Pin its local origin
        // to the old position before applying any user translation.
        let offset = Vec2::new(x as f32, y as f32);
        part.transform.translation += forward.transform_point2(offset)
            - part
                .transform
                .to_affine2(width as f32, height as f32)
                .transform_point2(Vec2::ZERO);
        Some((part, remaining))
    }
}

fn subtract(source: &PixelBuffer, alpha: &[u8]) -> PixelBuffer {
    let mut out = source.clone();
    out.as_raw_mut()
        .par_chunks_exact_mut(4)
        .zip(alpha)
        .for_each(|(p, a)| p[3] -= *a);
    out
}

fn scale(a: u8, weight: u8) -> u8 {
    ((a as u16 * weight as u16 + 127) / 255) as u8
}

fn bounds(width: usize, coverage: &[u8]) -> Option<[u32; 4]> {
    if width == 0 {
        return None;
    }
    let (mut left, mut top, mut right, mut bottom) = (width, usize::MAX, 0, 0);
    for (y, row) in coverage.chunks_exact(width).enumerate() {
        if let Some(x) = row.iter().position(|&a| a != 0) {
            left = left.min(x);
            right = right.max(row.iter().rposition(|&a| a != 0).unwrap() + 1);
            top = top.min(y);
            bottom = y + 1;
        }
    }
    (left < right).then(|| {
        [
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rgba8;
    use glam::vec2;

    #[test]
    fn clipboard_crops_feather_and_scrubs_protected_rgb() {
        let sel = Selection {
            width: 5,
            height: 1,
            coverage: std::sync::Arc::new(vec![0, 128, 0, 255, 0]),
        };
        let source = PixelBuffer::filled(5, 1, Rgba8::new(99, 177, 70, 145));
        let (out, origin) = sel.copy_canvas(&source).unwrap();
        assert_eq!(origin, Vec2::X);
        assert_eq!(out.width(), 3);
        assert_eq!(out.get_pixel(0, 0), Some(Rgba8::new(99, 177, 70, 73)));
        assert_eq!(out.get_pixel(1, 0), Some(Rgba8::TRANSPARENT));
        assert_eq!(out.get_pixel(2, 0), source.get_pixel(3, 0));
        let (part, rest) = sel.lift(&Layer::new_raster("Paper", source), true).unwrap();
        assert_eq!(part.as_raster(), Some(&out));
        assert_eq!(rest.unwrap().get_pixel(1, 0).unwrap().a, 72);
    }

    #[test]
    fn lifted_native_pixels_keep_noncentral_pivot_rotation_flip_and_mask() {
        let mut source = Layer::new_raster("Image", PixelBuffer::filled(6, 4, Rgba8::RED));
        source.transform.translation = vec2(12., 10.);
        source.transform.scale = vec2(-2., 3.);
        source.transform.rotation = std::f32::consts::FRAC_PI_2;
        source.transform.pivot = vec2(0.25, 0.);
        let matrix = source.transform.to_affine2(6., 4.);
        let mut mask = PixelBuffer::filled(6, 4, Rgba8::WHITE);
        mask.set_pixel(1, 1, Rgba8::TRANSPARENT);
        mask.set_pixel(2, 1, Rgba8::new(0, 0, 0, 139));
        source.mask = Some(mask);
        let points = [vec2(1., 1.), vec2(4., 1.), vec2(4., 3.), vec2(1., 3.)]
            .map(|p| matrix.transform_point2(p));
        let sel = Selection::from_outline(32, 32, &points).unwrap();
        let (part, remaining) = sel.lift(&source, true).unwrap();
        let rest = remaining.unwrap();
        assert_ne!(source.id, part.id);
        assert_eq!(part.size(), Some(vec2(3., 2.)));
        assert_eq!(part.transform.rotation, source.transform.rotation);
        assert_eq!(part.transform.scale, source.transform.scale);
        assert_eq!(part.mask.as_ref().unwrap().get_pixel(1, 0).unwrap().a, 139);
        assert_eq!(rest.get_pixel(1, 1), Some(Rgba8::RED));
        assert_eq!(rest.get_pixel(2, 1).unwrap().a, 0);
        assert_eq!(rest.get_pixel(4, 2), Some(Rgba8::RED));
        let shifted = part.transform.to_affine2(3., 2.);
        for p in [vec2(0.5, 0.5), vec2(2.5, 1.5)] {
            assert!(
                shifted
                    .transform_point2(p)
                    .distance(matrix.transform_point2(p + Vec2::ONE))
                    < 1e-4
            );
        }
        assert_eq!(
            source.as_raster().unwrap().get_pixel(2, 1),
            Some(Rgba8::RED)
        );
    }

    #[test]
    fn empty_and_singular_targets_never_lift() {
        let mut sel = Selection::all(4, 4);
        let mut layer = Layer::new_raster("Base", PixelBuffer::filled(4, 4, Rgba8::RED));
        layer.transform.scale.x = 0.;
        assert!(sel.lift(&layer, true).is_none());
        layer.transform.scale.x = 1.;
        sel.invert();
        assert!(sel.bounds().is_none());
        assert!(sel.lift(&layer, true).is_none());
        assert!(sel.copy_canvas(layer.as_raster().unwrap()).is_none());
    }
}
