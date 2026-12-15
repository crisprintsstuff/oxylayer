//! Layer masks keep their painted alpha separate from their live settings.
//! Placement maps mask pixels to layer pixels while linked, or to canvas
//! pixels while detached. Switching frames preserves even a rotated mask.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MaskSettings {
    pub disabled: bool,
    pub density: u8,
    pub feather: u32,
    pub unlinked: bool,
    pub placement: Affine2,
}

impl Default for MaskSettings {
    fn default() -> Self {
        Self {
            disabled: false,
            density: 100,
            feather: 0,
            unlinked: false,
            placement: Affine2::IDENTITY,
        }
    }
}

impl MaskSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn valid(&self) -> bool {
        self.density <= 100
            && self.feather <= 100
            && self.placement.is_finite()
            && self.placement.matrix2.determinant().is_finite()
            && self.placement.matrix2.determinant() != 0.
            && self.placement.inverse().is_finite()
    }
}

// Sample alpha only. Transparent RGB must never tint a mask or its preview.
struct Coverage<'a> {
    raw: &'a PixelBuffer,
    blurred: Option<Selection>,
    inverse: Option<Affine2>,
    density: f32,
}

impl Coverage<'_> {
    fn at(&self, point: Vec2) -> u8 {
        let Some(inverse) = self.inverse else {
            return (255. * (1. - self.density)).round() as u8;
        };
        let p = inverse.transform_point2(point);
        let (w, h) = (self.raw.width(), self.raw.height());
        let alpha = if p.is_finite() && p.min_element() >= 0. && p.x < w as f32 && p.y < h as f32 {
            let v = (p - Vec2::splat(0.5)).max(Vec2::ZERO);
            let (x, y) = (v.x as u32, v.y as u32);
            let read = |x: u32, y: u32| {
                let index = (y.min(h - 1) * w + x.min(w - 1)) as usize;
                self.blurred
                    .as_ref()
                    .map_or_else(|| self.raw.as_raw()[4 * index + 3], |s| s.alpha()[index])
                    as f32
            };
            let row = |j| read(x, j) * (1. - v.x.fract()) + read(x + 1, j) * v.x.fract();
            row(y) * (1. - v.y.fract()) + row(y + 1) * v.y.fract()
        } else {
            0.
        };
        // At zero density even the area outside a shifted mask is revealed.
        (255. - (255. - alpha) * self.density).round() as u8
    }

    fn raster(&self, w: u32, h: u32, gray: bool) -> PixelBuffer {
        let mut out = PixelBuffer::new(w, h);
        if w == 0 {
            return out;
        }
        out.as_raw_mut()
            .par_chunks_exact_mut(w as usize * 4)
            .enumerate()
            .for_each(|(y, row)| {
                for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let a = self.at(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                    *px = if gray {
                        [a, a, a, 255]
                    } else {
                        [255, 255, 255, a]
                    };
                }
            });
        out
    }
}

impl Layer {
    pub fn masking(&self) -> bool {
        self.mask.is_some() && !self.mask_settings.disabled && self.mask_settings.density > 0
    }

    pub fn mask_matrix(&self) -> Option<Affine2> {
        let m = self.mask.as_ref()?;
        let frame = self
            .transform
            .to_affine2(m.width() as f32, m.height() as f32);
        let s = self.mask_settings;
        Some(if s.unlinked {
            s.placement
        } else {
            frame * s.placement
        })
    }

    pub fn set_mask_linked(&mut self, linked: bool) -> bool {
        let Some(matrix) = self.mask_matrix() else {
            return false;
        };
        if self.mask_settings.unlinked != linked {
            return false;
        }
        let placement = if linked {
            let mask = self.mask.as_ref().unwrap();
            let Some(inv) = self
                .transform
                .to_inverse_affine2(mask.width() as f32, mask.height() as f32)
            else {
                return false;
            };
            inv * matrix
        } else {
            matrix
        };
        let updated = MaskSettings {
            placement,
            unlinked: !linked,
            ..self.mask_settings
        };
        if !updated.valid() {
            return false;
        }
        self.mask_settings = updated;
        true
    }

    pub fn offset_mask(&mut self, delta: Vec2) {
        let s = &mut self.mask_settings;
        if !delta.is_finite() || self.mask.is_none() {
            return;
        }
        if s.unlinked {
            s.placement.translation += delta;
        } else if let Some(inv) = self.transform.to_inverse_affine2(1., 1.) {
            s.placement.translation += inv.transform_vector2(delta);
        }
    }

    /// Keep mask placement consistent when resampling a layer or preview.
    pub fn resize_mask(&mut self, w: u32, h: u32) {
        let Some(mask) = self.mask.as_mut() else {
            return;
        };
        if w == 0 || h == 0 || (w, h) == (mask.width(), mask.height()) {
            return;
        }
        let ratio = Vec2::new(
            w as f32 / mask.width() as f32,
            h as f32 / mask.height() as f32,
        );
        let s = &mut self.mask_settings;
        if s.unlinked {
            s.placement *= Affine2::from_scale(ratio.recip());
        } else if s.placement != Affine2::IDENTITY {
            s.placement =
                Affine2::from_scale(ratio) * s.placement * Affine2::from_scale(ratio.recip());
        }
        *mask = mask.resize_bilinear(w, h);
    }

    fn coverage(&self, matrix: Affine2) -> Option<Coverage<'_>> {
        let raw = self.mask.as_ref()?;
        let settings = self.mask_settings;
        let blurred = (settings.feather > 0).then(|| {
            let mut plane = Selection {
                width: raw.width() as usize,
                height: raw.height() as usize,
                coverage: Arc::new(raw.as_raw().iter().skip(3).step_by(4).copied().collect()),
            };
            plane.feather(settings.feather);
            plane
        });
        Some(Coverage {
            raw,
            blurred,
            inverse: (matrix.matrix2.determinant() != 0.).then(|| matrix.inverse()),
            density: settings.density as f32 / 100.,
        })
    }

    /// Evaluate live controls once per render, before sampling image pixels.
    pub fn local_mask(&self) -> Option<PixelBuffer> {
        if !self.masking() {
            return None;
        }
        let raw = self.mask.as_ref()?;
        let s = self.mask_settings;
        if s.is_default() {
            return Some(raw.clone());
        }
        let (w, h) = (raw.width(), raw.height());
        let local = if s.unlinked {
            self.transform.to_inverse_affine2(w as f32, h as f32)? * s.placement
        } else {
            s.placement
        };
        Some(self.coverage(local)?.raster(w, h, false))
    }

    pub fn mask_preview(&self, w: u32, h: u32) -> Option<PixelBuffer> {
        Some(self.coverage(self.mask_matrix()?)?.raster(w, h, true))
    }

    pub fn mask_covers(&self, p: Vec2) -> bool {
        !self.masking()
            || self.mask_settings.density < 100
            || self
                .coverage(self.mask_matrix().unwrap())
                .is_some_and(|c| c.at(p) > 0)
    }

    pub(crate) fn apply_canvas_mask(&self, buffer: &mut PixelBuffer) {
        if !self.masking() {
            return;
        }
        let raw = self.mask.as_ref().unwrap();
        if buffer.width() == 0 {
            return;
        }
        if self.mask_settings.is_default()
            && self.transform == Default::default()
            && (buffer.width(), buffer.height()) == (raw.width(), raw.height())
        {
            multiply_alpha(buffer, raw);
            return;
        }
        let coverage = self.coverage(self.mask_matrix().unwrap()).unwrap();
        let w = buffer.width() as usize;
        buffer
            .as_raw_mut()
            .par_chunks_exact_mut(4 * w)
            .enumerate()
            .for_each(|(y, row)| {
                for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    if px[3] == 0 {
                        continue;
                    }
                    let a = coverage.at(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                    px[3] = ((px[3] as u16 * a as u16 + 127) / 255) as u8;
                }
            });
    }

    /// Commit effective coverage to the image. Effects run before masking,
    /// so refuse a bake that could change the order of those operations.
    pub fn apply_mask(&mut self) -> bool {
        if self.locked || self.lock_alpha || self.has_active_effects() || self.as_raster().is_none()
        {
            return false;
        }
        let Some(mask) = self.local_mask() else {
            return false;
        };
        let buffer = self.as_raster_mut().unwrap();
        if (buffer.width(), buffer.height()) != (mask.width(), mask.height()) {
            return false;
        }
        multiply_alpha(buffer, &mask);
        self.mask = None;
        self.mask_settings = Default::default();
        true
    }
}

fn multiply_alpha(buffer: &mut PixelBuffer, mask: &PixelBuffer) {
    buffer
        .as_raw_mut()
        .par_chunks_exact_mut(4)
        .zip(mask.as_raw().par_chunks_exact(4))
        .for_each(|(p, m)| {
            p[3] = ((p[3] as u16 * m[3] as u16 + 127) / 255) as u8;
        });
}
