use crate::{convolution::blur_rgba, pixelate, sharpen, tone::map_rgb, vignette, Curves, Levels};
use oxylayer_pixels::PixelBuffer;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Filter {
    Levels(Levels),
    Curves(Curves),
    Blur { radius: f32 },
    Sharpen { amount: f32 },
    Pixelate { size: u32 },
    Vignette { radius: f32, softness: f32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub enabled: bool,
    pub mix: f32,
    pub filter: Filter,
}

impl Effect {
    pub fn new(filter: Filter) -> Self {
        Self {
            enabled: true,
            mix: 1.,
            filter,
        }
    }

    pub fn valid(&self) -> bool {
        (0.0..=1.).contains(&self.mix)
            && match &self.filter {
                Filter::Levels(l) => l.black < l.white && (0.1..=10.).contains(&l.gamma),
                Filter::Curves(c) => c.channels.iter().all(|curve| curve.valid()),
                Filter::Blur { radius } => (0.0..=40.).contains(radius),
                Filter::Sharpen { amount } => (0.0..=5.).contains(amount),
                Filter::Pixelate { size } => (1..=256).contains(size),
                Filter::Vignette { radius, softness } => {
                    (0.0..=1.).contains(radius) && (0.01..=1.).contains(softness)
                }
            }
    }

    pub fn is_active(&self) -> bool {
        self.enabled
            && self.mix > 0.
            && match &self.filter {
                Filter::Levels(l) => *l != Levels::default(),
                Filter::Curves(c) => c
                    .channels
                    .iter()
                    .any(|curve| curve.points.iter().any(|[x, y]| x != y)),
                Filter::Blur { radius } => *radius > 0.05,
                Filter::Sharpen { amount } => *amount > 0.,
                Filter::Pixelate { size } => *size > 1,
                Filter::Vignette { radius, .. } => *radius < 1.,
            }
    }
}

fn mix_pixels(original: &PixelBuffer, filtered: &mut PixelBuffer, mix: f32) {
    filtered
        .as_raw_mut()
        .par_chunks_exact_mut(4)
        .zip(original.as_raw().par_chunks_exact(4))
        .for_each(|(out, src)| {
            let a = (1. - mix) * src[3] as f32;
            let b = mix * out[3] as f32;
            if a + b > 0. {
                for i in 0..3 {
                    out[i] = ((src[i] as f32 * a + out[i] as f32 * b) / (a + b)).round() as u8;
                }
            }
            out[3] = (a + b).round() as u8;
        });
}

/// Apply enabled entries in list order. Scale is the preview-to-source ratio.
pub fn apply_stack(buffer: &mut PixelBuffer, stack: &[Effect], scale: f32) {
    for effect in stack.iter().filter(|e| e.is_active()) {
        let original = (effect.mix < 1.).then(|| buffer.clone());
        match &effect.filter {
            Filter::Levels(levels) => map_rgb(buffer, &[levels.table(); 3]),
            Filter::Curves(curves) => map_rgb(buffer, &curves.tables()),
            Filter::Blur { radius } => {
                let r = radius.clamp(0., 40.) * scale;
                if r > 0.05 {
                    *buffer = blur_rgba(buffer, r);
                }
            }
            Filter::Sharpen { amount } => *buffer = sharpen(buffer, amount.clamp(0., 5.)),
            Filter::Pixelate { size } => {
                let block = ((*size).clamp(1, 256) as f32 * scale).round() as u32;
                if block > 1 {
                    *buffer = pixelate(buffer, block);
                }
            }
            Filter::Vignette { radius, softness } => vignette(buffer, *radius, *softness),
        }
        if let Some(original) = original {
            mix_pixels(&original, buffer, effect.mix);
        }
    }
}
