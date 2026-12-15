//! Document-space edits leave the layer pixel grids, paths and text intact.
use crate::Document;
use glam::{vec2, Affine2, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sampling {
    #[default]
    Bilinear,
    Nearest,
}

impl Sampling {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::Bilinear
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Anchor {
    Start,
    #[default]
    Center,
    End,
}

impl Anchor {
    pub fn offset(self, old: u32, new: u32) -> i64 {
        let delta = i64::from(new) - i64::from(old);
        match self {
            Self::Start => 0,
            // Keep whole pixels. An odd extra pixel goes on the right/bottom.
            Self::Center => delta / 2,
            Self::End => delta,
        }
    }
}

pub fn valid_dimensions(width: u32, height: u32) -> bool {
    (1..=32_768).contains(&width) && (1..=32_768).contains(&height) && width * height <= 100_000_000
}

impl Document {
    pub fn resize_canvas(&mut self, width: u32, height: u32, anchor: [Anchor; 2]) -> bool {
        if !valid_dimensions(width, height) || (width, height) == (self.width, self.height) {
            return false;
        }
        let offset = vec2(
            anchor[0].offset(self.width, width) as f32,
            anchor[1].offset(self.height, height) as f32,
        );
        self.reframe(width, height, offset);
        true
    }

    pub(super) fn reframe(&mut self, width: u32, height: u32, offset: Vec2) {
        for guide in &mut self.guides {
            guide.position += offset[guide.axis()];
        }
        for layer in &mut self.layers {
            layer.transform.translation += offset;
            if layer.mask_settings.unlinked {
                layer.mask_settings.placement.translation += offset;
            }
        }
        self.width = width;
        self.height = height;
    }

    /// Scale the entire composition, including hidden layers and group masks.
    /// Calculate every placement before committing so invalid geometry is atomic.
    pub fn resize_image(
        &mut self,
        width: u32,
        height: u32,
        dpi: f32,
        sampling: Sampling,
    ) -> Result<bool, &'static str> {
        if !valid_dimensions(width, height) || !(1.0..=9600.0).contains(&dpi) {
            return Err("Invalid dimensions or resolution");
        }
        if (width, height) != (self.width, self.height) {
            let ratio = vec2(
                width as f32 / self.width as f32,
                height as f32 / self.height as f32,
            );
            let mut placements = Vec::with_capacity(self.layers.len());
            for layer in &self.layers {
                let mut t = layer.transform;
                let mut mask = layer.mask_settings;
                if let Some(size) = layer.transform_size() {
                    t.resize_world(size, ratio);
                    if !t
                        .to_inverse_affine2(size.x, size.y)
                        .is_some_and(|m| m.is_finite())
                    {
                        return Err("This size would make a layer transform invalid");
                    }
                }
                if mask.unlinked {
                    mask.placement = Affine2::from_scale(ratio) * mask.placement;
                    if !mask.valid() {
                        return Err("This size would make a mask transform invalid");
                    }
                }
                placements.push((t, mask));
            }
            for guide in &mut self.guides {
                guide.position *= ratio[guide.axis()];
            }
            for (layer, (t, mask)) in self.layers.iter_mut().zip(placements) {
                layer.transform = t;
                layer.mask_settings = mask;
            }
        } else if self.dpi == dpi && self.sampling == sampling {
            return Ok(false);
        }
        self.width = width;
        self.height = height;
        self.dpi = dpi;
        self.sampling = sampling;
        Ok(true)
    }
}
