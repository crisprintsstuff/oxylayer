//! Color-based selections. Flood only from matching seeds so a matching
//! patch inside an enclosed object survives background removal.
use super::*;
use std::collections::VecDeque;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Combine {
    #[default]
    Replace,
    Add,
    Subtract,
    Intersect,
}

// Compare premultiplied channels and alpha. Transparent RGB noise is invisible.
fn visible([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let channel = |v: u8| ((v as u16 * a as u16 + 127) / 255) as u8;
    [channel(r), channel(g), channel(b), a]
}

fn distance(a: [u8; 4], b: [u8; 4]) -> u8 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .max(a[2].abs_diff(b[2]))
        .max(a[3].abs_diff(b[3]))
}

fn threshold(tolerance: u8) -> u8 {
    ((u16::from(tolerance.min(100)) * 255 + 50) / 100) as u8
}

// A short transition at the tolerance boundary avoids a jagged binary edge.
// Exact matching and selecting the entire range are both special endpoints.
fn strength(delta: u8, limit: u8) -> u8 {
    if delta > limit {
        return 0;
    }
    let soft = (limit / 4).min(16);
    if limit == 255 || delta <= limit - soft {
        return 255;
    }
    ((u16::from(limit - delta + 1) * 255) / u16::from(soft + 1)) as u8
}

fn border(w: usize, h: usize) -> impl Iterator<Item = usize> {
    (0..w)
        .chain((h - 1) * w..h * w)
        .chain((1..h - 1).map(move |y| y * w))
        .chain((1..h - 1).map(move |y| (y + 1) * w - 1))
}

// Mark on enqueue. Each eligible pixel enters the frontier at most once,
// regardless of the number of border seeds. No recursive stack on large fills.
fn connected(
    mut matches: Vec<u8>,
    width: usize,
    seeds: impl IntoIterator<Item = usize>,
) -> Vec<u8> {
    let mut result = vec![0; matches.len()];
    let end = result.len() - width;
    let mut queue = VecDeque::new();
    let mut visit = |index: usize, queue: &mut VecDeque<usize>| {
        let alpha = std::mem::take(&mut matches[index]);
        if alpha != 0 {
            result[index] = alpha;
            queue.push_back(index);
        }
    };
    for seed in seeds {
        visit(seed, &mut queue);
    }
    while let Some(i) = queue.pop_front() {
        if i % width != 0 {
            visit(i - 1, &mut queue);
        }
        if i % width != width - 1 {
            visit(i + 1, &mut queue);
        }
        if i >= width {
            visit(i - width, &mut queue);
        }
        if i < end {
            visit(i + width, &mut queue);
        }
    }
    result
}

impl Selection {
    /// Pick a connected region or all similar pixels of a rendered canvas.
    pub fn wand(
        image: &PixelBuffer,
        x: u32,
        y: u32,
        tolerance: u8,
        contiguous: bool,
    ) -> Option<Self> {
        Self::matching(image, [x, y], tolerance, contiguous, false, |_, _| 255)
    }

    /// Restrict connectivity before flooding so the fill cannot cross
    /// protected pixels. Mask RGB channels carry no coverage information.
    pub(crate) fn matching(
        image: &PixelBuffer,
        [x, y]: [u32; 2],
        tolerance: u8,
        contiguous: bool,
        mask: bool,
        coverage: impl Fn(u32, u32) -> u8 + Sync,
    ) -> Option<Self> {
        let channels = |p: [u8; 4]| if mask { [0, 0, 0, p[3]] } else { visible(p) };
        let seed = channels(image.get_pixel(x, y)?.to_array());
        if coverage(x, y) == 0 {
            return None;
        }
        let limit = threshold(tolerance);
        let width = image.width() as usize;
        let mut coverage: Vec<_> = image
            .as_raw()
            .as_chunks::<4>()
            .0
            .par_iter()
            .enumerate()
            .map(|(i, &p)| {
                let a = coverage((i % width) as u32, (i / width) as u32);
                let weight = strength(distance(seed, channels(p)), limit);
                ((a as u16 * weight as u16 + 127) / 255) as u8
            })
            .collect();
        if contiguous {
            coverage = connected(coverage, width, [y as usize * width + x as usize]);
        }
        Some(Self {
            width,
            height: image.height() as usize,
            coverage: Arc::new(coverage),
        })
    }

    /// Estimate a dominant backdrop from an evenly spaced perimeter sample.
    /// Require a majority color neighborhood before removing anything. Compare
    /// to a fixed reference instead of letting a flood drift across a gradient.
    pub fn subject(image: &PixelBuffer, tolerance: u8, include_enclosed: bool) -> Option<Self> {
        let (width, height) = (image.width() as usize, image.height() as usize);
        if width < 3 || height < 3 {
            return None;
        }
        let pixels = image.as_raw().as_chunks::<4>().0;
        let limit = threshold(tolerance);
        let step = (2 * (width + height) - 4).div_ceil(256);
        let samples: Vec<_> = border(width, height)
            .step_by(step)
            .map(|i| visible(pixels[i]))
            .collect();
        // Resolve ties in favor of the most representative color, rather
        // than favoring the first corner on a gently shaded backdrop.
        let (support, _, reference) = samples
            .iter()
            .map(|&candidate| {
                let mut support = 0;
                let mut error = 0u32;
                for &p in &samples {
                    let d = distance(candidate, p);
                    if d <= limit {
                        support += 1;
                        error += u32::from(d);
                    }
                }
                (support, std::cmp::Reverse(error), candidate)
            })
            .max()?;
        if support * 2 <= samples.len() {
            return None;
        }
        let matches: Vec<_> = pixels
            .par_iter()
            .map(|&p| {
                if p[3] == 0 {
                    255
                } else {
                    strength(distance(visible(p), reference), limit)
                }
            })
            .collect();
        let mut coverage = if include_enclosed {
            matches
        } else {
            connected(matches, width, border(width, height))
        };
        for (a, px) in coverage.iter_mut().zip(pixels) {
            *a = if px[3] == 0 { 0 } else { 255 - *a };
        }
        coverage.iter().any(|&a| a >= 128).then(|| Self {
            width,
            height,
            coverage: Arc::new(coverage),
        })
    }

    /// Project source coverage into the document for interactive refinement.
    pub fn to_canvas(&self, width: u32, height: u32, canvas_to_layer: Affine2) -> Option<Self> {
        let (width, height) = (width as usize, height as usize);
        if width == 0 || height == 0 || !canvas_to_layer.is_finite() {
            return None;
        }
        if canvas_to_layer == Affine2::IDENTITY && (width, height) == (self.width, self.height) {
            return Some(self.clone());
        }
        let mut coverage = vec![0; width.checked_mul(height)?];
        coverage
            .par_chunks_mut(width)
            .enumerate()
            .for_each(|(y, row)| {
                for (x, a) in row.iter_mut().enumerate() {
                    *a = self.sample(
                        canvas_to_layer.transform_point2(Vec2::new(x as f32 + 0.5, y as f32 + 0.5)),
                    );
                }
            });
        coverage.iter().any(|&a| a != 0).then(|| Self {
            width,
            height,
            coverage: Arc::new(coverage),
        })
    }

    /// A direct cutout stays at the original image resolution, including areas
    /// outside the canvas. Existing mask coverage can only decrease.
    pub fn cutout_mask(
        &self,
        source: &PixelBuffer,
        previous: Option<&PixelBuffer>,
    ) -> Option<PixelBuffer> {
        let fits = |b: &PixelBuffer| {
            (b.width() as usize, b.height() as usize) == (self.width, self.height)
        };
        if !fits(source) || !previous.is_none_or(fits) {
            return None;
        }
        let mut mask = previous.cloned().unwrap_or_else(|| {
            PixelBuffer::filled(source.width(), source.height(), crate::Rgba8::WHITE)
        });
        let mut removed = false;
        let mut retained = false;
        for ((px, src), &a) in mask
            .as_raw_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(source.as_raw().as_chunks::<4>().0)
            .zip(self.alpha())
        {
            let old = px[3];
            px[3] = ((u16::from(old) * u16::from(a) + 127) / 255) as u8;
            if src[3] != 0 {
                removed |= px[3] < old;
                retained |= px[3] != 0;
            }
        }
        (removed && retained).then_some(mask)
    }

    pub fn combine(&mut self, other: &Self, op: Combine) {
        if (self.width, self.height) != (other.width, other.height) {
            return;
        }
        if op == Combine::Replace {
            *self = other.clone();
            return;
        }
        Arc::make_mut(&mut self.coverage)
            .par_iter_mut()
            .zip(other.alpha())
            .for_each(|(a, &b)| {
                *a = match op {
                    Combine::Add => (*a).max(b),
                    Combine::Subtract => (*a).min(255 - b),
                    Combine::Intersect => (*a).min(b),
                    Combine::Replace => unreachable!(),
                };
            });
    }

    /// Square dilation or erosion. Sliding extrema keep work independent of
    /// radius. Ignore samples outside the image to preserve Select All.
    pub fn shift_edge(&mut self, amount: i32) {
        if amount == 0 {
            return;
        }
        let radius = amount.unsigned_abs().min(1024) as usize;
        let mut scratch = vec![0; self.coverage.len()];
        let pass = |src: &[u8], dst: &mut [u8], w: usize, h: usize| {
            let mut queue = VecDeque::new();
            for (y, row) in src.chunks_exact(w).enumerate() {
                queue.clear();
                let mut next = 0;
                for x in 0..w {
                    while next <= (x + radius).min(w - 1) {
                        while queue.back().is_some_and(|&j| {
                            if amount > 0 {
                                row[j] <= row[next]
                            } else {
                                row[j] >= row[next]
                            }
                        }) {
                            queue.pop_back();
                        }
                        queue.push_back(next);
                        next += 1;
                    }
                    if queue[0] + radius < x {
                        queue.pop_front();
                    }
                    dst[x * h + y] = row[queue[0]];
                }
            }
        };
        pass(self.alpha(), &mut scratch, self.width, self.height);
        pass(
            &scratch,
            Arc::make_mut(&mut self.coverage).as_mut_slice(),
            self.height,
            self.width,
        );
    }
}
