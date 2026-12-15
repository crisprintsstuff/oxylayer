//! Canvas-space selection editing. These operations never mutate artwork.
use super::*;
use crate::{Document, LayerId};

impl Selection {
    pub fn empty(width: u32, height: u32) -> Self {
        Self {
            width: width as usize,
            height: height as usize,
            coverage: Arc::new(vec![0; width as usize * height as usize]),
        }
    }

    /// Render the layer or group in isolation. Ignore the canvas background,
    /// ancestors and siblings, but keep local opacity, effects and masks.
    pub fn layer_transparency(doc: &Document, id: LayerId) -> Option<Self> {
        let index = doc.layers.iter().position(|l| l.id == id)?;
        let first = doc.layer_tree()?[index].first;
        let mut isolated = Document::empty("", doc.width, doc.height);
        isolated.layers = doc.layers[first..=index].to_vec();
        let root = isolated.layers.last_mut()?;
        if root.is_adjustment() {
            return None;
        }
        root.visible = true;
        root.is_clipping_mask = false;
        let image = isolated.composite();
        let coverage: Vec<_> = image
            .as_raw()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3])
            .collect();
        coverage.iter().any(|&a| a != 0).then(|| Self {
            width: doc.width as usize,
            height: doc.height as usize,
            coverage: Arc::new(coverage),
        })
    }

    /// Remove small islands and holes by taking a local majority, with a
    /// narrow transition to antialias the new contour. Soft masks keep their
    /// original range in flat regions.
    pub fn smooth(&mut self, radius: u32) {
        if radius == 0 || self.coverage.is_empty() {
            return;
        }
        let r = radius.min(32) as usize;
        let mut scratch = vec![0; self.coverage.len()];
        let mut average = vec![0; self.coverage.len()];
        super::blur_transpose(self.alpha(), &mut scratch, self.width, self.height, r);
        super::blur_transpose(&scratch, &mut average, self.height, self.width, r);
        let contrast = (r as i32 + 1).min(8);
        Arc::make_mut(&mut self.coverage)
            .par_iter_mut()
            .zip(average)
            .for_each(|(a, mean)| {
                // Retain partial coverage on soft selections. Sharpen the mean
                // only on binary pixels to avoid turning smoothing into feather.
                *a = if *a == 0 || *a == 255 {
                    (128 + (mean as i32 - 128) * contrast).clamp(0, 255) as u8
                } else {
                    mean
                };
            });
    }

    /// Extract the inner edge. Unlike ordinary contraction the space beyond
    /// the canvas is empty, so Select All also produces a frame.
    pub fn border(&mut self, width: u32) {
        if width == 0 || self.coverage.is_empty() {
            return;
        }
        let r = width.min(1024) as usize;
        let mut inner = self.clone();
        inner.shift_edge(-(r as i32));
        let (w, h) = (self.width, self.height);
        Arc::make_mut(&mut self.coverage)
            .par_chunks_mut(w)
            .enumerate()
            .for_each(|(y, row)| {
                if y >= r && y + r < h {
                    for (x, a) in row.iter_mut().enumerate() {
                        if x >= r && x + r < w {
                            *a = a.saturating_sub(inner.alpha()[y * w + x]);
                        }
                    }
                }
            });
    }

    /// Paint a round-ended segment. Closest-point distance gives continuous
    /// coverage regardless of event frequency. Return the changed rectangle
    /// as left, top, width, height for partial overlay updates.
    pub fn paint_segment(
        &mut self,
        from: Vec2,
        to: Vec2,
        diameter: f32,
        hardness: f32,
        subtract: bool,
    ) -> Option<[usize; 4]> {
        if !from.is_finite()
            || !to.is_finite()
            || !diameter.is_finite()
            || diameter <= 0.
            || !hardness.is_finite()
        {
            return None;
        }
        let radius = diameter * 0.5;
        let falloff = (radius * (1. - hardness.clamp(0., 1.))).max(1.);
        let reach = radius + 0.5;
        let v = to - from;
        let len2 = v.length_squared();
        if !len2.is_finite() {
            return None;
        }
        let inv = if len2 > 0. { len2.recip() } else { 0. };
        let lo = from.min(to) - Vec2::splat(reach);
        let hi = from.max(to) + Vec2::splat(reach);
        let x0 = lo.x as usize;
        let x1 = (hi.x.ceil() as usize).min(self.width);
        let y0 = lo.y as usize;
        let y1 = (hi.y.ceil() as usize).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let coverage = Arc::make_mut(&mut self.coverage);
        let mut changed = false;
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - from.y;
            // Restrict long diagonal drags to the part near this scanline.
            let (start, end) = if v.y.abs() > reach {
                let t0 = ((dy - reach) / v.y).clamp(0., 1.);
                let t1 = ((dy + reach) / v.y).clamp(0., 1.);
                let a = from.x + v.x * t0;
                let b = from.x + v.x * t1;
                (
                    x0.max((a.min(b) - reach) as usize),
                    x1.min((a.max(b) + reach).ceil() as usize),
                )
            } else {
                (x0, x1)
            };
            for x in start..end {
                let p = Vec2::new(x as f32 + 0.5 - from.x, dy);
                let nearest = v * (p.dot(v) * inv).clamp(0., 1.);
                let distance = (p - nearest).length();
                let a = (((reach - distance) / falloff).clamp(0., 1.) * 255.).round() as u8;
                let old = &mut coverage[y * self.width + x];
                let next = if subtract {
                    (*old).min(255 - a)
                } else {
                    (*old).max(a)
                };
                changed |= next != *old;
                *old = next;
            }
        }
        changed.then_some([x0, y0, x1 - x0, y1 - y0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rgba8, StackEdit};
    use glam::vec2;

    #[test]
    fn brush_segments_are_continuous_clipped_and_independent_of_spacing() {
        let mut long = Selection::empty(40, 40);
        let mut split = long.clone();
        let a = vec2(-3.5, 43.5);
        let b = vec2(44.5, -4.5);
        assert_eq!(
            long.paint_segment(a, b, 5., 1., false),
            Some([0, 0, 40, 40])
        );
        for i in 0..48 {
            let p = a + vec2(1., -1.) * i as f32;
            split.paint_segment(p, p + vec2(1., -1.), 5., 1., false);
        }
        assert_eq!(long.alpha(), split.alpha());
        for y in 0..40 {
            assert_eq!(long.alpha()[y * 40 + 39 - y], 255);
        }
        assert!(long.paint_segment(a, b, 5., 1., false).is_none());
        let center = vec2(20.5, 19.5);
        long.paint_segment(center, center, 6., 0., true).unwrap();
        assert_eq!(long.sample(center), 0);
        assert!((1..255).contains(&long.sample(center + Vec2::X)));
        assert_eq!(split.sample(center), 255);
        assert!(long
            .paint_segment(Vec2::NAN, center, 2., 0., false)
            .is_none());
    }

    #[test]
    fn smoothing_removes_islands_and_holes_and_preserves_flat_alpha() {
        for (background, speck) in [(0, 255), (255, 0), (83, 83)] {
            let mut plane = Selection::empty(9, 9);
            let data = Arc::make_mut(&mut plane.coverage);
            data.fill(background);
            data[40] = speck;
            plane.smooth(0);
            assert_eq!(plane.alpha()[40], speck);
            plane.smooth(1);
            assert!(plane.alpha().iter().all(|&v| v == background));
        }
    }

    #[test]
    fn inside_border_includes_canvas_edges_and_never_grows_the_selection() {
        let mut frame = Selection::all(9, 9);
        frame.border(2);
        assert_eq!(frame.alpha().iter().filter(|&&a| a == 255).count(), 81 - 25);
        let mut part = Selection::from_outline(
            9,
            9,
            &[vec2(2., 2.), vec2(7., 2.), vec2(7., 7.), vec2(2., 7.)],
        )
        .unwrap();
        let before = part.clone();
        part.border(0);
        assert_eq!(part.alpha(), before.alpha());
        part.border(1);
        assert_eq!(part.alpha().iter().filter(|&&a| a == 255).count(), 16);
        assert_eq!(part.sample(vec2(2., 4.)), 255);
        assert_eq!(part.sample(vec2(4., 4.)), 0);
        assert_eq!(part.sample(vec2(1., 4.)), 0);
    }

    #[test]
    fn layer_alpha_uses_local_mask_opacity_and_transform_even_when_hidden() {
        let mut doc = Document::new("opaque background", 8, 8);
        let mut layer = Layer::new_raster("Ink", PixelBuffer::filled(3, 2, Rgba8::RED));
        layer.transform.translation = vec2(2., 3.);
        layer.opacity = 0.5;
        layer.mask = Some(PixelBuffer::filled(3, 2, Rgba8::new(255, 255, 255, 128)));
        layer.visible = false;
        layer.locked = true;
        let id = doc.add_layer(layer);
        let before = doc.clone();
        let coverage = Selection::layer_transparency(&doc, id).unwrap();
        assert_eq!(coverage.sample(vec2(2., 3.)), 64);
        assert_eq!(coverage.alpha().iter().filter(|&&a| a > 0).count(), 6);
        assert_eq!(doc, before);
        doc.selected_layer_mut().unwrap().opacity = 0.;
        assert!(Selection::layer_transparency(&doc, id).is_none());
    }

    #[test]
    fn group_transparency_includes_only_the_visible_members() {
        let mut doc = Document::new("paper", 8, 8);
        let a = doc.add_layer(Layer::new_raster(
            "Ink",
            PixelBuffer::filled(2, 2, Rgba8::BLACK),
        ));
        let mut hidden = Layer::new_raster("Hidden", PixelBuffer::filled(8, 8, Rgba8::WHITE));
        hidden.visible = false;
        let b = doc.add_layer(hidden);
        doc.edit_layers(&[a, b], StackEdit::Group).unwrap();
        doc.selected_layer_mut().unwrap().opacity = 0.5;
        let group = Selection::layer_transparency(&doc, doc.selected_layer_id.unwrap()).unwrap();
        assert_eq!(group.alpha().iter().filter(|&&a| a != 0).count(), 4);
        assert_eq!(group.alpha()[0], 128);
        assert_eq!(
            Selection::layer_transparency(&doc, a).unwrap().alpha()[0],
            255
        );
    }
}
