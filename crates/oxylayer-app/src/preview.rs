//! During an Arrange gesture, send one textured quad per visible layer
//! through egui's wgpu renderer. Keep the CPU composite authoritative.
use crate::view_ui::Projection;
use eframe::egui::{self, Color32, Mesh, Painter, Rect, TextureHandle};
use glam::Vec2;
use oxylayer_core::{BlendMode, Document, Layer, PixelBuffer};
use oxylayer_io::Effects;

const MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Preview {
    pub enabled: bool,
    pub available: bool,
    pub cpu: oxylayer_io::PreviewCache,
    textures: Vec<(PixelBuffer, TextureHandle)>,
}

fn visible(doc: &Document) -> impl Iterator<Item = &Layer> {
    doc.layers.iter().filter(|l| l.visible && l.opacity > 0.)
}

fn supported(doc: &Document, effects: &Effects, max_side: usize) -> bool {
    if doc.sampling == oxylayer_core::Sampling::Nearest
        || effects.vignette_enabled
        || effects.focus_enabled
        || !effects.color_adjustments.is_identity()
        || effects.stack.iter().any(|e| e.is_active())
        || doc
            .layers
            .iter()
            .any(|l| l.is_group() || l.is_clipping_mask)
    {
        return false;
    }
    let mut remaining = MAX_BYTES;
    for layer in visible(doc) {
        let Some(pixels) = layer.as_raster() else {
            return false;
        };
        if layer.blend_mode != BlendMode::Normal
            || layer.has_active_effects()
            || layer.mask.is_some()
            || pixels.width().max(pixels.height()) as usize > max_side
            || pixels.as_raw().len() > remaining
            || layer
                .transform
                .to_inverse_affine2(pixels.width() as f32, pixels.height() as f32)
                .is_none()
        {
            return false;
        }
        remaining -= pixels.as_raw().len();
    }
    true
}

fn quad(layer: &Layer, texture: egui::TextureId, canvas: Rect, zoom: f32) -> Mesh {
    let size = layer.size().unwrap();
    let forward = layer.transform.to_affine2(size.x, size.y);
    let mut mesh = Mesh::with_texture(texture);
    let color = Color32::from_white_alpha((layer.opacity * 255.).round() as u8);
    for uv in [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y] {
        let p = forward.transform_point2(uv * size);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: canvas.min + egui::vec2(p.x, p.y) * zoom,
            uv: egui::pos2(uv.x, uv.y),
            color,
        });
    }
    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
    mesh
}

// The GPU scissor is screen-aligned. Clip each layer quad in the flat
// canvas first, interpolating UVs at intersections, then rotate the polygon.
fn clip_quad(mut mesh: Mesh, view: Projection) -> Option<Mesh> {
    let r = view.rect;
    for (axis, edge, side) in [
        (0, r.left(), 1.),
        (0, r.right(), -1.),
        (1, r.top(), 1.),
        (1, r.bottom(), -1.),
    ] {
        let inside = |v: &egui::epaint::Vertex| (v.pos[axis] - edge) * side >= 0.;
        if mesh.vertices.iter().all(inside) {
            continue;
        }
        let input = std::mem::take(&mut mesh.vertices);
        let mut prev = *input.last()?;
        for curr in input {
            if inside(&prev) != inside(&curr) {
                let t = (edge - prev.pos[axis]) / (curr.pos[axis] - prev.pos[axis]);
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: prev.pos.lerp(curr.pos, t),
                    uv: prev.uv.lerp(curr.uv, t),
                    color: curr.color,
                });
            }
            if inside(&curr) {
                mesh.vertices.push(curr);
            }
            prev = curr;
        }
        if mesh.vertices.len() < 3 {
            return None;
        }
    }
    for v in &mut mesh.vertices {
        v.pos = view.turn(v.pos);
    }
    mesh.indices.clear();
    for i in 2..mesh.vertices.len() as u32 {
        mesh.indices.extend([0, i - 1, i]);
    }
    Some(mesh)
}

impl Preview {
    pub fn clear(&mut self) {
        self.textures.clear();
        self.cpu = Default::default();
    }

    pub fn draw(
        &mut self,
        painter: &Painter,
        view: Projection,
        doc: &Document,
        effects: &Effects,
    ) -> bool {
        if !self.enabled
            || !self.available
            || !supported(doc, effects, painter.ctx().input(|i| i.max_texture_side))
        {
            self.textures.clear();
            return false;
        }
        if let Some(bg) = doc.background_color {
            painter.add(egui::Shape::convex_polygon(
                view.corners(view.rect).to_vec(),
                Color32::from_rgba_unmultiplied(bg.r, bg.g, bg.b, bg.a),
                egui::Stroke::NONE,
            ));
        }
        // Keep a COW reference to identify unchanged uploads without hashing
        // the image. Drop the entire cache when the pointer is released.
        let mut count = 0;
        for layer in visible(doc) {
            let pixels = layer.as_raster().unwrap();
            if !self
                .textures
                .get(count)
                .is_some_and(|(old, _)| std::ptr::eq(old.as_raw(), pixels.as_raw()))
            {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [pixels.width() as usize, pixels.height() as usize],
                    pixels.as_raw(),
                );
                let texture =
                    painter
                        .ctx()
                        .load_texture("Arrange", image, egui::TextureOptions::LINEAR);
                self.textures.truncate(count);
                self.textures.push((pixels.clone(), texture));
            }
            let mesh = quad(layer, self.textures[count].1.id(), view.rect, view.zoom);
            if let Some(mesh) = clip_quad(mesh, view) {
                painter.add(egui::Shape::mesh(mesh));
            }
            count += 1;
        }
        self.textures.truncate(count);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxylayer_core::Rgba8;

    #[test]
    fn rotated_preview_clips_a_placed_image_without_stretching_uvs() {
        let mut layer = Layer::new_raster("Wide", PixelBuffer::new(20, 10));
        layer.transform.translation.x = -5.;
        let rect = Rect::from_min_size(egui::pos2(2., 4.), egui::Vec2::splat(10.));
        let view = Projection::new(rect, 1., 36.);
        let mesh = quad(&layer, egui::TextureId::Managed(1), rect, 1.);
        let clipped = clip_quad(mesh, view).unwrap();
        assert_eq!(clipped.indices.len(), 6);
        for vertex in clipped.vertices {
            let p = view.world(vertex.pos);
            assert!(p.min_element() >= -0.001 && p.max_element() <= 10.001);
            assert!((p.x + 5. - vertex.uv.x * 20.).abs() < 0.001);
            assert!((p.y - vertex.uv.y * 10.).abs() < 0.001);
        }
        layer.transform.translation.x = 12.;
        assert!(clip_quad(quad(&layer, egui::TextureId::Managed(1), rect, 1.), view).is_none());
    }

    #[test]
    fn transformed_quad_keeps_uv_and_opacity_on_flips() {
        let mut layer = Layer::new_raster("tile", PixelBuffer::new(10, 4));
        layer.transform.scale.x = -1.;
        layer.transform.translation.x = 5.;
        layer.opacity = 0.5;
        let mesh = quad(
            &layer,
            egui::TextureId::Managed(1),
            Rect::from_min_size(egui::pos2(3., 2.), egui::Vec2::splat(80.)),
            2.,
        );
        assert_eq!(mesh.vertices[0].pos, egui::pos2(33., 2.));
        assert_eq!(mesh.vertices[2].pos, egui::pos2(13., 10.));
        assert_eq!(mesh.vertices[2].uv, egui::pos2(1., 1.));
        assert_eq!(mesh.vertices[2].color.to_array(), [128; 4]);
    }

    #[test]
    fn cache_only_reuses_unchanged_pixels_and_falls_back_for_masks() {
        let mut preview = Preview::default();
        let mut doc = Document::empty("test", 10, 10);
        doc.add_layer(Layer::new_raster(
            "tile",
            PixelBuffer::filled(10, 10, Rgba8::RED),
        ));
        let ctx = egui::Context::default();
        ctx.run_ui(Default::default(), |ui| {
            let canvas = ui.max_rect();
            let draw = |p: &mut Preview, d: &Document| {
                p.draw(
                    ui.painter(),
                    Projection::new(canvas, 1., 0.),
                    d,
                    &Effects::default(),
                )
            };
            preview.enabled = true;
            assert!(!draw(&mut preview, &doc));
            preview.available = true;
            assert!(draw(&mut preview, &doc));
            let texture = preview.textures[0].1.id();
            doc.layers[0].transform.rotation = 0.4;
            assert!(draw(&mut preview, &doc));
            assert_eq!(preview.textures[0].1.id(), texture);
            doc.layers[0]
                .as_raster_mut()
                .unwrap()
                .set_pixel(1, 1, Rgba8::GREEN);
            assert!(draw(&mut preview, &doc));
            assert_ne!(preview.textures[0].1.id(), texture);
            doc.layers[0].mask = Some(PixelBuffer::new(10, 10));
            assert!(!draw(&mut preview, &doc));
            assert!(preview.textures.is_empty());
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn complex_or_oversize_stacks_require_the_cpu() {
        let mut doc = Document::new("test", 32, 32);
        let mut effects = Effects::default();
        assert!(!supported(&doc, &effects, 16));
        effects.focus_enabled = true;
        assert!(!supported(&doc, &effects, 64));
        effects.focus_enabled = false;
        doc.layers[0].blend_mode = BlendMode::Multiply;
        assert!(!supported(&doc, &effects, 64));
        doc.layers[0].blend_mode = BlendMode::Normal;
        doc.add_layer(Layer::new_adjustment("color"));
        assert!(!supported(&doc, &effects, 64));
    }
}
