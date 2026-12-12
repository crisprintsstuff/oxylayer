use crate::buffer::PixelBuffer;
use crate::color::Rgba8;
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
        self.selected_layer_id = Some(id);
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
        if let Some(pos) = self.layers.iter().position(|l| l.id == id) {
            let removed = self.layers.remove(pos);
            if self.selected_layer_id == Some(id) {
                self.selected_layer_id = self.layers.last().map(|l| l.id);
            }
            Some(removed)
        } else {
            None
        }
    }

    pub fn duplicate_layer(&mut self, id: LayerId) -> Option<LayerId> {
        if let Some(pos) = self.layers.iter().position(|l| l.id == id) {
            let mut clone = self.layers[pos].clone();
            clone.id = LayerId::new();
            clone.name = format!("{} copy", clone.name);
            let new_id = clone.id;
            self.layers.insert(pos + 1, clone);
            self.selected_layer_id = Some(new_id);
            Some(new_id)
        } else {
            None
        }
    }

    pub fn move_layer_up(&mut self, id: LayerId) -> bool {
        if let Some(pos) = self.layers.iter().position(|l| l.id == id) {
            if pos + 1 < self.layers.len() {
                self.layers.swap(pos, pos + 1);
                return true;
            }
        }
        false
    }

    pub fn move_layer_down(&mut self, id: LayerId) -> bool {
        if let Some(pos) = self.layers.iter().position(|l| l.id == id) {
            if pos > 0 {
                self.layers.swap(pos, pos - 1);
                return true;
            }
        }
        false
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

    /// Parallel non-destructive document compositor
    pub fn composite(&self) -> PixelBuffer {
        let w = self.width;
        let h = self.height;

        let mut output = match self.background_color {
            Some(bg) => PixelBuffer::filled(w, h, bg),
            None => PixelBuffer::new(w, h),
        };

        for layer in &self.layers {
            if !layer.visible || layer.opacity <= 0.0 {
                continue;
            }

            if let Some(buf) = layer.as_raster() {
                if layer.has_active_effects() {
                    let mut rendered = buf.clone();
                    layer.apply_effects(&mut rendered, 1.);
                    self.composite_raster_layer(&mut output, layer, &rendered);
                } else {
                    self.composite_raster_layer(&mut output, layer, buf);
                }
            } else if let Some(drawing) = layer.drawing() {
                let mut placed = layer.clone();
                let mut rendered = drawing.render(layer.transform.scale.abs().max_element());
                let size = glam::vec2(rendered.width() as f32, rendered.height() as f32);
                // Keep the world-space pivot fixed when rasterizing outlines at
                // output resolution, including flipped or rotated artwork.
                placed.transform.translation += (drawing.size - size) * layer.transform.pivot;
                placed.transform.scale *= drawing.size / size;
                placed.apply_effects(&mut rendered, (size / drawing.size).max_element());
                self.composite_raster_layer(&mut output, &placed, &rendered);
            }
        }

        output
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

        let blend_mode = layer.blend_mode;
        let opacity = layer.opacity;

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
                    let res = blend_mode.blend_u8(dst_px, src_px, opacity * alpha);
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

                        let res = blend_mode
                            .blend(dst_px.to_f32(), sampled, opacity)
                            .to_rgba8();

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
