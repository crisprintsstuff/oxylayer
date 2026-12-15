use glam::{vec2, Vec2};
use oxylayer_core::{Anchor, Document, Layer, PixelBuffer, Rgba8, Sampling};

#[test]
fn all_nine_anchors_recover_off_canvas_pixels_and_detached_masks() {
    use Anchor::*;
    let mut doc = Document::empty("Artwork", 8, 6);
    let mut layer = Layer::new_raster("Photo", PixelBuffer::filled(8, 6, Rgba8::BLUE));
    layer.mask = Some(PixelBuffer::filled(8, 6, Rgba8::WHITE));
    assert!(layer.set_mask_linked(false));
    layer.offset_mask(vec2(1., 0.));
    doc.add_layer(layer);
    let original = doc.clone();
    for (x, dx) in [(Start, 0.), (Center, -2.), (End, -5.)] {
        for (y, dy) in [(Start, 0.), (Center, 1.), (End, 3.)] {
            assert!(doc.resize_canvas(3, 9, [x, y]));
            let layer = &doc.layers[0];
            assert_eq!(layer.transform.translation, vec2(dx, dy));
            assert_eq!(layer.mask_matrix().unwrap().translation, vec2(dx + 1., dy));
            assert_eq!(layer.pixel_dimensions(), Some((8, 6)));
            assert!(doc.resize_canvas(8, 6, [x, y]));
            assert_eq!(doc, original);
        }
    }
}

#[test]
fn nonuniform_resize_maps_rotated_flipped_art_and_masks_in_canvas_space() {
    let mut doc = Document::empty("Design", 120, 80);
    let mut layer = Layer::new_raster("Photo", PixelBuffer::new(16, 10));
    layer.transform.rotation = 0.7;
    layer.transform.pivot = vec2(0.35, 0.16);
    layer.transform.scale = vec2(-1.3, 0.75);
    layer.transform.translation = vec2(60., 30.);
    layer.mask = Some(PixelBuffer::filled(16, 10, Rgba8::WHITE));
    layer.offset_mask(vec2(1., 2.));
    layer.locked = true;
    layer.visible = false;
    doc.add_layer(layer);
    let mut group = Layer::new_group("Group");
    group.mask = Some(PixelBuffer::new(120, 80));
    group.transform.rotation = -0.48;
    group.set_mask_linked(false);
    doc.add_layer(group);
    doc.add_layer(Layer::new_text("Caption", "Hello", 18.));
    let original = doc.clone();
    for (width, height) in [(240, 40), (60, 160), (120, 80)] {
        let factor = vec2(width as f32 / 120., height as f32 / 80.);
        assert!(doc
            .resize_image(width, height, 300., Sampling::Bilinear)
            .unwrap());
        for (a, b) in original.layers.iter().zip(&doc.layers) {
            let sz = a.transform_size().unwrap();
            assert_eq!(a.kind, b.kind);
            assert_eq!(a.mask, b.mask);
            let check = |m: glam::Affine2, n: glam::Affine2| {
                for point in [Vec2::ZERO, sz, sz * Vec2::X, sz * Vec2::Y] {
                    let expected = m.transform_point2(point) * factor;
                    assert!(n.transform_point2(point).distance(expected) < 0.001);
                }
            };
            check(
                a.transform.to_affine2(sz.x, sz.y),
                b.transform.to_affine2(sz.x, sz.y),
            );
            if let Some(m) = a.mask_matrix() {
                check(m, b.mask_matrix().unwrap());
            }
        }
    }
}

#[test]
fn nearest_keeps_hard_edges_and_bilinear_interpolates_masked_alpha() {
    let mut doc = Document::empty("Sprite", 2, 1);
    let mut pixels = PixelBuffer::filled(2, 1, Rgba8::BLUE);
    pixels.set_pixel(1, 0, Rgba8::RED);
    let mut l = Layer::new_raster("Cutout", pixels.clone());
    let mut mask = PixelBuffer::new(2, 1);
    mask.set_pixel(0, 0, Rgba8::WHITE);
    l.mask = Some(mask);
    doc.add_layer(l);
    doc.resize_image(4, 2, 72., Sampling::Nearest).unwrap();
    let output = doc.composite();
    assert_eq!(output.get_pixel(1, 0), Some(Rgba8::BLUE));
    assert_eq!(output.get_pixel(2, 1).unwrap().a, 0);
    doc.resize_image(4, 2, 72., Sampling::Bilinear).unwrap();
    let edge = doc.composite().get_pixel(1, 0).unwrap();
    assert_eq!((edge.r, edge.b), (0, 255));
    assert!(edge.a.abs_diff(191) <= 1);
    assert_eq!(doc.layers[0].as_raster(), Some(&pixels));
}

#[test]
fn rejects_invalid_dimensions_and_transforms_without_partial_changes() {
    let mut doc = Document::new("Invalid", 24, 18);
    let before = doc.clone();
    for (w, h) in [
        (0, 1),
        (1, 0),
        (32769, 1),
        (10001, 10000),
        (u32::MAX, u32::MAX),
    ] {
        assert!(!doc.resize_canvas(w, h, [Anchor::End; 2]));
        assert!(doc.resize_image(w, h, 72., Sampling::Nearest).is_err());
    }
    assert!(doc
        .resize_image(40, 40, f32::NAN, Sampling::Nearest)
        .is_err());
    assert_eq!(doc, before);
    let mut invalid = Layer::new_raster("Bad transform", PixelBuffer::new(3, 5));
    invalid.transform.scale.x = 0.;
    doc.add_layer(invalid);
    let before = doc.clone();
    assert!(doc.resize_image(48, 36, 300., Sampling::Nearest).is_err());
    assert_eq!(doc, before);
}
