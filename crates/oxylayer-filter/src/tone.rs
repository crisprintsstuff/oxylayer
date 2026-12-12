//! Tone controls are expressed in the document's 8-bit sRGB code values.
//! Build a lookup table once per edit rather than solving a curve per pixel.
use oxylayer_pixels::PixelBuffer;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Levels {
    pub black: u8,
    pub white: u8,
    pub gamma: f32,
    pub output_black: u8,
    pub output_white: u8,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            black: 0,
            white: 255,
            gamma: 1.,
            output_black: 0,
            output_white: 255,
        }
    }
}

impl Levels {
    pub fn table(&self) -> [u8; 256] {
        let span = self.white.saturating_sub(self.black).max(1) as f32;
        let low = self.output_black as f32;
        let range = self.output_white as f32 - low;
        let exponent = self.gamma.clamp(0.1, 10.).recip();
        std::array::from_fn(|x| {
            let t = ((x as f32 - self.black as f32) / span).clamp(0., 1.);
            (low + range * t.powf(exponent)).round() as u8
        })
    }
}

/// Ordered input/output pairs. Endpoints may move vertically.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    pub points: Vec<[u8; 2]>,
}

impl Default for Curve {
    fn default() -> Self {
        Self {
            points: vec![[0, 0], [255, 255]],
        }
    }
}

impl Curve {
    pub fn valid(&self) -> bool {
        self.points.first().is_some_and(|p| p[0] == 0)
            && self.points.last().is_some_and(|p| p[0] == 255)
            && self.points.windows(2).all(|pair| pair[0][0] < pair[1][0])
    }

    // Piecewise cubic Hermite interpolation. The harmonic mean limits tangent
    // slopes, and a horizontal tangent at each extremum prevents overshoot.
    pub fn table(&self) -> [u8; 256] {
        if !self.valid() {
            return std::array::from_fn(|i| i as u8);
        }
        let slopes: Vec<_> = self
            .points
            .windows(2)
            .map(|pair| (pair[1][1] as f32 - pair[0][1] as f32) / (pair[1][0] - pair[0][0]) as f32)
            .collect();
        let tangent = |i: usize| {
            if i == 0 {
                return slopes[0];
            }
            if i == slopes.len() {
                return slopes[i - 1];
            }
            let (a, b) = (slopes[i - 1], slopes[i]);
            if a * b <= 0. {
                0.
            } else {
                2. * a * b / (a + b)
            }
        };
        let mut table = [0; 256];
        for (i, pair) in self.points.windows(2).enumerate() {
            let [x0, y0] = pair[0];
            let [x1, y1] = pair[1];
            let span = (x1 - x0) as f32;
            let m0 = tangent(i) * span;
            let m1 = tangent(i + 1) * span;
            for x in x0..=x1 {
                let t = (x - x0) as f32 / span;
                let s = 1. - t;
                let y = s * s * ((1. + 2. * t) * y0 as f32 + t * m0)
                    + t * t * ((1. + 2. * s) * y1 as f32 - s * m1);
                table[x as usize] = y.round() as u8;
            }
        }
        table
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Curves {
    /// Master RGB followed by the red, green and blue channels.
    pub channels: [Curve; 4],
}

impl Curves {
    pub fn tables(&self) -> [[u8; 256]; 3] {
        let master = self.channels[0].table();
        std::array::from_fn(|c| {
            let channel = self.channels[c + 1].table();
            master.map(|v| channel[v as usize])
        })
    }
}

pub(crate) fn map_rgb(buffer: &mut PixelBuffer, tables: &[[u8; 256]; 3]) {
    buffer.as_raw_mut().par_chunks_exact_mut(4).for_each(|p| {
        for c in 0..3 {
            p[c] = tables[c][p[c] as usize];
        }
    });
}
