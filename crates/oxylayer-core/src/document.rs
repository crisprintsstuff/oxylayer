use crate::buffer::PixelBuffer;
use crate::color::{Rgba32F, Rgba8};
use crate::layer::{Layer, LayerId};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub id: Uuid,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub dpi: f32,
    pub background_color: Option<Rgba8>,
    pub layers: Vec<Layer>,
    pub selected_layer_id: Option<LayerId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_layers: Vec<LayerId>,
}

impl Document {
    /// Transparent canvas for importers that supply all layers.
    pub fn empty(title: impl Into<String>, width: u32, height: u32) -> Self {
        Self {
            id: Uuid::new_v4(),
            title: title.into(),
            width,
            height,
            dpi: 72.0,
            background_color: None,
            layers: Vec::new(),
            selected_layer_id: None,
            additional_layers: Vec::new(),
        }
    }

    pub fn new(title: impl Into<String>, width: u32, height: u32) -> Self {
        let mut doc = Self::empty(title, width, height);
        doc.background_color = Some(Rgba8::WHITE);
        // Create default background layer
        let bg_layer = Layer::new_raster(
            "Background",
            PixelBuffer::filled(width, height, Rgba8::WHITE),
        );
        let bg_id = bg_layer.id;
        doc.layers.push(bg_layer);
        doc.selected_layer_id = Some(bg_id);

        doc
    }

    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }

    pub fn add_layer(&mut self, layer: Layer) -> LayerId {
        let id = layer.id;
        self.layers.push(layer);
        self.select_only(Some(id));
        id
    }

    pub fn selected_layer(&self) -> Option<&Layer> {
        let id = self.selected_layer_id?;
        self.layers.iter().find(|l| l.id == id)
    }

    pub fn selected_layer_mut(&mut self) -> Option<&mut Layer> {
        let id = self.selected_layer_id?;
        self.layers.iter_mut().find(|l| l.id == id)
    }

    pub fn find_layer(&self, id: LayerId) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    pub fn find_layer_mut(&mut self, id: LayerId) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    pub fn remove_layer(&mut self, id: LayerId) -> Option<Layer> {
        let layer = self.find_layer(id)?.clone();
        self.edit_layers(&[id], crate::StackEdit::Delete).ok()?;
        Some(layer)
    }

    pub fn duplicate_layer(&mut self, id: LayerId) -> Option<LayerId> {
        self.edit_layers(&[id], crate::StackEdit::Duplicate).ok()?;
        self.selected_layer_id
    }

    fn move_sibling(&mut self, id: LayerId, up: bool) -> bool {
        let Some(tree) = self.layer_tree() else {
            return false;
        };
        let Some(i) = self.layers.iter().position(|l| l.id == id) else {
            return false;
        };
        let same = |&j: &usize| tree[j].parent == tree[i].parent;
        let next = if up {
            (i + 1..tree.len()).find(same)
        } else {
            (0..i).rev().find(same)
        };
        next.is_some_and(|j| {
            self.edit_layers(&[id], crate::StackEdit::Reorder(self.layers[j].id))
                .is_ok()
        })
    }

    pub fn move_layer_up(&mut self, id: LayerId) -> bool {
        self.move_sibling(id, true)
    }

    pub fn move_layer_down(&mut self, id: LayerId) -> bool {
        self.move_sibling(id, false)
    }

    /// Change the canvas window without discarding off-canvas pixels or masks.
    pub fn crop(&mut self, x: u32, y: u32, width: u32, height: u32) -> bool {
        if width == 0
            || height == 0
            || x > self.width
            || y > self.height
            || width > self.width - x
            || height > self.height - y
            || (width == self.width && height == self.height)
        {
            return false;
        }
        let origin = glam::Vec2::new(x as f32, y as f32);
        for layer in &mut self.layers {
            layer.transform.translation -= origin;
        }
        self.width = width;
        self.height = height;
        true
    }

    pub fn composite(&self) -> PixelBuffer {
        self.composite_scaled(1.)
    }

    /// The caller has already scaled the canvas and layer transforms. Group
    /// filters work in canvas pixels, so their radii need the same scaling.
    pub fn composite_scaled(&self, scale: f32) -> PixelBuffer {
        let mut output = match self.background_color {
            Some(bg) => PixelBuffer::filled(self.width, self.height, bg),
            None => PixelBuffer::new(self.width, self.height),
        };
        self.composite_over(&mut output, scale);
        output
    }

    /// Paint onto a previously composited backdrop. The caller may split
    /// only between complete root siblings, never inside a clipping chain.
    pub fn composite_over(&self, output: &mut PixelBuffer, scale: f32) {
        assert_eq!((output.width(), output.height()), (self.width, self.height));
        if let Some(tree) = self.layer_tree() {
            Composite {
                doc: self,
                tree: &tree,
                scale,
            }
            .siblings(output, 0, tree.len());
        }
    }

    fn paint_leaf(&self, output: &mut PixelBuffer, layer: &Layer) {
        if let Some(buf) = layer.as_raster() {
            if layer.has_active_effects() {
                let mut rendered = buf.clone();
                layer.apply_effects(&mut rendered, 1.);
                self.composite_raster_layer(output, layer, &rendered);
            } else {
                self.composite_raster_layer(output, layer, buf);
            }
        } else if let Some(drawing) = layer.drawing() {
            let mut placed = layer.clone();
            let mut rendered = drawing.render(layer.transform.scale.abs().max_element());
            let size = glam::vec2(rendered.width() as f32, rendered.height() as f32);
            // Keep the world-space pivot fixed when rasterizing outlines at
            // output resolution, including flipped or rotated artwork.
            placed.transform.translation += (drawing.size - size) * layer.transform.pivot;
            placed.transform.scale *= drawing.size / size;
            // A fill's editable mask stays at its original resolution. Match
            // only this temporary copy to the rasterized paint before sampling.
            if let Some(mask) = &layer.mask {
                if (mask.width(), mask.height()) != (rendered.width(), rendered.height()) {
                    placed.mask = Some(mask.resize_bilinear(rendered.width(), rendered.height()));
                }
            }
            placed.apply_effects(&mut rendered, (size / drawing.size).max_element());
            self.composite_raster_layer(output, &placed, &rendered);
        }
    }

    fn composite_raster_layer(&self, output: &mut PixelBuffer, layer: &Layer, buf: &PixelBuffer) {
        let doc_w = self.width;
        let doc_h = self.height;
        let buf_w = buf.width();
        let buf_h = buf.height();

        if buf_w == 0 || buf_h == 0 {
            return;
        }

        // Fast path: 1:1 identity transform at (0, 0) without rotation
        let is_identity = layer.transform.translation == glam::Vec2::ZERO
            && layer.transform.rotation == 0.0
            && layer.transform.scale == glam::Vec2::ONE
            && buf_w == doc_w
            && buf_h == doc_h;

        let blend = |dst: Rgba8, src: Rgba32F, opacity: f32| {
            if layer.is_clipping_mask {
                // Source-atop. Blend colors as if the base were opaque, then
                // keep its exact coverage through every overlay in the chain.
                if dst.a == 0 {
                    return dst;
                }
                let opaque = Rgba8 { a: 255, ..dst };
                let color = layer
                    .blend_mode
                    .blend(opaque.to_f32(), src, opacity)
                    .to_rgba8();
                Rgba8 { a: dst.a, ..color }
            } else {
                layer
                    .blend_mode
                    .blend(dst.to_f32(), src, opacity)
                    .to_rgba8()
            }
        };

        if is_identity {
            let out_data = output.as_raw_mut();
            let src_data = buf.as_raw();

            out_data
                .par_chunks_exact_mut(4)
                .zip(src_data.par_chunks_exact(4))
                .enumerate()
                .for_each(|(index, (dst_chunk, src_chunk))| {
                    let dst_px = Rgba8 {
                        r: dst_chunk[0],
                        g: dst_chunk[1],
                        b: dst_chunk[2],
                        a: dst_chunk[3],
                    };
                    let src_px = Rgba8 {
                        r: src_chunk[0],
                        g: src_chunk[1],
                        b: src_chunk[2],
                        a: src_chunk[3],
                    };

                    let alpha = layer.mask.as_ref().map_or(1., |m| {
                        m.as_raw().get(index * 4 + 3).copied().unwrap_or(0) as f32 / 255.
                    });
                    let res = blend(dst_px, src_px.to_f32(), layer.opacity * alpha);
                    dst_chunk[0] = res.r;
                    dst_chunk[1] = res.g;
                    dst_chunk[2] = res.b;
                    dst_chunk[3] = res.a;
                });
        } else {
            // General transformed sampling using inverse 2D affine matrix
            let inv_opt = layer
                .transform
                .to_inverse_affine2(buf_w as f32, buf_h as f32);
            let Some(inv) = inv_opt else { return };

            // Transform all four corners. The inverse check below remains
            // authoritative for rotations, flips and subpixel edges.
            let size = glam::vec2(buf_w as f32, buf_h as f32);
            let forward = layer.transform.to_affine2(size.x, size.y);
            let mut min = glam::vec2(doc_w as f32, doc_h as f32);
            let mut max = glam::Vec2::ZERO;
            for point in [
                glam::Vec2::ZERO,
                size,
                size * glam::Vec2::X,
                size * glam::Vec2::Y,
            ] {
                let p = forward.transform_point2(point);
                min = min.min(p);
                max = max.max(p);
            }
            let x0 = (min.x.floor() as u32).saturating_sub(1);
            let y0 = (min.y.floor() as usize).saturating_sub(1);
            let x1 = (max.x.ceil() as u32).saturating_add(1).min(doc_w);
            let y1 = (max.y.ceil() as usize)
                .saturating_add(1)
                .min(doc_h as usize);
            if x0 >= x1 || y0 >= y1 {
                return;
            }
            let stride = doc_w as usize * 4;
            let rows = &mut output.as_raw_mut()[y0 * stride..y1 * stride];
            let blend_row = |(y_idx, row_chunk): (usize, &mut [u8])| {
                let cy = (y_idx + y0) as f32 + 0.5;
                for x_idx in x0..x1 {
                    let cx = x_idx as f32 + 0.5;
                    let src_pt = inv.transform_point2(glam::Vec2::new(cx, cy));

                    if src_pt.x >= 0.0
                        && src_pt.x < buf_w as f32
                        && src_pt.y >= 0.0
                        && src_pt.y < buf_h as f32
                    {
                        let u = (src_pt.x - 0.5).max(0.0) / (buf_w - 1).max(1) as f32;
                        let v = (src_pt.y - 0.5).max(0.0) / (buf_h - 1).max(1) as f32;
                        let sampled = buf.sample_masked(u, v, layer.mask.as_ref());

                        let dst_offset = (x_idx * 4) as usize;
                        let dst_px = Rgba8 {
                            r: row_chunk[dst_offset],
                            g: row_chunk[dst_offset + 1],
                            b: row_chunk[dst_offset + 2],
                            a: row_chunk[dst_offset + 3],
                        };

                        let res = blend(dst_px, sampled, layer.opacity);

                        row_chunk[dst_offset] = res.r;
                        row_chunk[dst_offset + 1] = res.g;
                        row_chunk[dst_offset + 2] = res.b;
                        row_chunk[dst_offset + 3] = res.a;
                    }
                }
            };
            if (x1 - x0) as usize * (y1 - y0) < 32768 {
                rows.chunks_exact_mut(stride)
                    .enumerate()
                    .for_each(blend_row);
            } else {
                rows.par_chunks_exact_mut(stride)
                    .enumerate()
                    .for_each(blend_row);
            }
        }
    }
}

struct Composite<'a> {
    doc: &'a Document,
    tree: &'a [crate::LayerInfo],
    scale: f32,
}

impl Composite<'_> {
    fn siblings(&self, output: &mut PixelBuffer, start: usize, end: usize) {
        // Skip whole subtrees on the backward walk, then paint bottom up.
        let mut order = Vec::new();
        let mut cursor = end;
        while cursor > start {
            order.push(cursor - 1);
            cursor = self.tree[cursor - 1].first;
        }
        order.reverse();
        let mut siblings = order.as_slice();
        while let Some((&i, rest)) = siblings.split_first() {
            let layer = &self.doc.layers[i];
            let count = rest
                .iter()
                .take_while(|&&j| {
                    self.tree[j].clip_base == Some(i) && self.doc.layers[j].is_clipping_mask
                })
                .count();
            let (clips, next) = rest.split_at(count);
            siblings = next;
            // A clipped layer with no base stays hidden until released or moved.
            if layer.is_clipping_mask || !layer.visible || layer.opacity <= 0. {
                continue;
            }
            let mut visible_clips = clips
                .iter()
                .copied()
                .filter(|&j| {
                    let clip = &self.doc.layers[j];
                    clip.visible
                        && clip.opacity > 0.
                        && (!clip.is_adjustment() || clip.has_active_effects())
                })
                .peekable();
            if visible_clips.peek().is_some() {
                let mut source = self.isolate(i);
                for j in visible_clips {
                    self.paint(&mut source, j);
                }
                self.merge(output, layer, &source);
            } else if layer.is_group()
                && layer.opacity == 1.
                && layer.blend_mode == crate::BlendMode::Normal
                && layer.mask.is_none()
                && !layer.has_active_effects()
                && !self.has_local_adjustment(i)
            {
                // Plain folders preserve pre-existing interactions with the backdrop.
                self.siblings(output, self.tree[i].first, i);
            } else {
                self.paint(output, i);
            }
        }
    }

    // Isolate only the folder containing the adjustment. A nested folder
    // handles its own scope. Clipped adjustments already run on their base.
    fn has_local_adjustment(&self, group: usize) -> bool {
        (self.tree[group].first..group).any(|i| {
            let layer = &self.doc.layers[i];
            self.tree[i].parent == Some(group)
                && layer.is_adjustment()
                && !layer.is_clipping_mask
                && layer.visible
                && layer.opacity > 0.
                && layer.has_active_effects()
        })
    }

    fn paint(&self, output: &mut PixelBuffer, i: usize) {
        let layer = &self.doc.layers[i];
        if layer.is_adjustment() {
            self.adjust(output, layer);
        } else if layer.is_group() {
            self.merge(output, layer, &self.isolate(i));
        } else {
            self.doc.paint_leaf(output, layer);
        }
    }

    fn adjust(&self, output: &mut PixelBuffer, layer: &Layer) {
        if !layer.has_active_effects() {
            return;
        }
        let mut filtered = output.clone();
        layer.apply_effects(&mut filtered, self.scale);
        // The adjustment changes color only. Even filters that spread alpha
        // must not fill transparent pixels or thicken soft edges.
        if layer.mask.is_none()
            && layer.opacity == 1.
            && layer.blend_mode == crate::BlendMode::Normal
        {
            output
                .as_raw_mut()
                .par_chunks_exact_mut(4)
                .zip(filtered.as_raw().par_chunks_exact(4))
                .for_each(|(dst, src)| {
                    if dst[3] != 0 {
                        dst[..3].copy_from_slice(&src[..3]);
                    }
                });
            return;
        }
        // Source-atop uses the original coverage once. The filtered image's
        // alpha now describes only the strength of the adjustment mask.
        filtered
            .as_raw_mut()
            .par_chunks_exact_mut(4)
            .for_each(|p| p[3] = 255);
        if let Some(mask) = &layer.mask {
            apply_canvas_mask(&mut filtered, layer.transform, mask);
        }
        let mut overlay = layer.clone();
        overlay.is_clipping_mask = true;
        self.merge(output, &overlay, &filtered);
    }

    fn isolate(&self, i: usize) -> PixelBuffer {
        let layer = &self.doc.layers[i];
        let mut source = PixelBuffer::new(self.doc.width, self.doc.height);
        if layer.is_group() {
            self.siblings(&mut source, self.tree[i].first, i);
            layer.apply_effects(&mut source, self.scale);
            if let Some(mask) = &layer.mask {
                apply_canvas_mask(&mut source, layer.transform, mask);
            }
        } else {
            let mut base = layer.clone();
            base.opacity = 1.;
            base.blend_mode = crate::BlendMode::Normal;
            self.doc.paint_leaf(&mut source, &base);
        }
        source
    }

    // The children, effects and mask are already positioned in canvas space.
    fn merge(&self, output: &mut PixelBuffer, layer: &Layer, source: &PixelBuffer) {
        let mut placed = layer.clone();
        placed.transform = Default::default();
        placed.mask = None;
        self.doc.composite_raster_layer(output, &placed, source);
    }
}

fn apply_canvas_mask(source: &mut PixelBuffer, transform: crate::Transform2D, mask: &PixelBuffer) {
    let (w, h) = (mask.width() as f32, mask.height() as f32);
    if transform == crate::Transform2D::default()
        && source.width() == mask.width()
        && source.height() == mask.height()
    {
        source
            .as_raw_mut()
            .par_chunks_exact_mut(4)
            .zip(mask.as_raw().par_chunks_exact(4))
            .for_each(|(px, m)| {
                px[3] = ((px[3] as u16 * m[3] as u16 + 127) / 255) as u8;
            });
        return;
    }
    let inverse = transform.to_inverse_affine2(w, h);
    let stride = source.width() as usize * 4;
    if stride == 0 {
        return;
    }
    source
        .as_raw_mut()
        .par_chunks_exact_mut(stride)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if px[3] == 0 {
                    continue;
                }
                let coverage = inverse.map_or(0., |inv| {
                    let p = inv.transform_point2(glam::vec2(x as f32 + 0.5, y as f32 + 0.5));
                    if p.min_element() < 0. || p.x >= w || p.y >= h {
                        return 0.;
                    }
                    mask.sample_bilinear(
                        ((p.x - 0.5) / (w - 1.).max(1.)).clamp(0., 1.),
                        ((p.y - 0.5) / (h - 1.).max(1.)).clamp(0., 1.),
                    )
                    .a
                });
                px[3] = (px[3] as f32 * coverage).round() as u8;
            }
        });
}
