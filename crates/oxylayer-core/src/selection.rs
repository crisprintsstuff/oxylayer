//! Temporary canvas-space pixel coverage. Layer masks instead live in raster
//! coordinates, so that they travel with a layer and survive project saves.
mod refine;
mod smart;
mod transfer;
use crate::{Layer, PixelBuffer};
use glam::{Affine2, Vec2};
use rayon::prelude::*;
pub use smart::Combine;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Selection {
    width: usize,
    height: usize,
    coverage: Arc<Vec<u8>>,
}

impl Selection {
    /// Fill a closed outline using even-odd scanline intersections. Sampling at
    /// pixel centers matches the layer compositor and avoids double-counting vertices.
    pub fn from_outline(width: u32, height: u32, points: &[Vec2]) -> Option<Self> {
        if points.len() < 3 || width == 0 || height == 0 {
            return None;
        }
        let (w, h) = (width as usize, height as usize);
        let mut coverage = vec![0u8; w.checked_mul(h)?];
        coverage
            .par_chunks_mut(w)
            .enumerate()
            .for_each_init(Vec::<f32>::new, |xs, (y, row)| {
                xs.clear();
                let scan = y as f32 + 0.5;
                let mut prev = points[points.len() - 1];
                for &p in points {
                    if (prev.y > scan) != (p.y > scan) {
                        xs.push(prev.x + (p.x - prev.x) * (scan - prev.y) / (p.y - prev.y));
                    }
                    prev = p;
                }
                xs.sort_unstable_by(f32::total_cmp);
                let edge = |x: f32| ((x - 0.5).ceil() as usize).min(w);
                for pair in xs.as_chunks::<2>().0 {
                    row[edge(pair[0])..edge(pair[1])].fill(255);
                }
            });
        coverage.contains(&255).then_some(Self {
            width: w,
            height: h,
            coverage: Arc::new(coverage),
        })
    }

    pub fn alpha(&self) -> &[u8] {
        &self.coverage
    }

    pub fn invert(&mut self) {
        Arc::make_mut(&mut self.coverage)
            .iter_mut()
            .for_each(|a| *a = 255 - *a);
    }

    /// Separable sliding box filters. Work per pixel is independent of the
    /// radius. Replicate the border so Select All stays fully selected.
    pub fn feather(&mut self, radius: u32) {
        if radius == 0 {
            return;
        }
        let mut scratch = vec![0; self.coverage.len()];
        let r = radius.min(1024) as usize;
        let coverage = Arc::make_mut(&mut self.coverage);
        for half in [r.div_ceil(2), r / 2] {
            if half == 0 {
                continue;
            }
            blur_transpose(coverage, &mut scratch, self.width, self.height, half);
            blur_transpose(&scratch, coverage, self.height, self.width, half);
        }
    }

    pub fn sample(&self, p: Vec2) -> u8 {
        if p.x < 0. || p.y < 0. || p.x >= self.width as f32 || p.y >= self.height as f32 {
            return 0;
        }
        self.coverage[p.y as usize * self.width + p.x as usize]
    }

    /// Map coverage into the original layer, including rotated or mirrored images.
    pub fn layer_mask(&self, layer: &Layer) -> Option<PixelBuffer> {
        let (w, h, matrix) = if layer.is_group() || layer.is_adjustment() {
            (self.width as u32, self.height as u32, Affine2::IDENTITY)
        } else {
            let source = layer.as_raster()?;
            let (w, h) = (source.width(), source.height());
            (w, h, layer.transform.to_affine2(w as f32, h as f32))
        };
        let mut mask = PixelBuffer::new(w, h);
        self.visit(&mut mask, matrix, |px, a| {
            px.copy_from_slice(&[255, 255, 255, a])
        });
        Some(mask)
    }

    pub fn clear(&self, buffer: &mut PixelBuffer, matrix: Affine2) {
        self.visit(buffer, matrix, |px, a| {
            px[3] = ((px[3] as u16 * (255 - a) as u16 + 127) / 255) as u8
        });
    }

    fn visit(
        &self,
        buffer: &mut PixelBuffer,
        matrix: Affine2,
        apply: impl Fn(&mut [u8], u8) + Sync,
    ) {
        let width = buffer.width() as usize;
        if width == 0 {
            return;
        }
        buffer
            .as_raw_mut()
            .par_chunks_exact_mut(width * 4)
            .enumerate()
            .for_each(|(y, row)| {
                for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let p = matrix.transform_point2(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                    apply(px, self.sample(p));
                }
            });
    }
}

fn blur_transpose(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let count = (2 * r + 1) as u32;
    for (y, row) in src.chunks_exact(w).enumerate() {
        let mut sum =
            row[0] as u32 * r as u32 + (0..=r).map(|i| row[i.min(w - 1)] as u32).sum::<u32>();
        for x in 0..w {
            dst[x * h + y] = ((sum + count / 2) / count) as u8;
            sum -= row[x.saturating_sub(r)] as u32;
            sum += row[(x + r + 1).min(w - 1)] as u32;
        }
    }
}
