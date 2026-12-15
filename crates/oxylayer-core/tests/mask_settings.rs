use glam::{vec2, Vec2};
use oxylayer_core::{
    Document, Layer, LayerKind, MaskSettings, PixelBuffer, Rgba8, Selection, StackEdit,
};

fn stripe() -> PixelBuffer {
    let mut b = PixelBuffer::new(12, 6);
    for y in 0..6 {
        for x in 2..6 {
            b.set_pixel(x, y, Rgba8::WHITE);
        }
    }
    b
}

fn image() -> Layer {
    let mut layer = Layer::new_raster("Ink", PixelBuffer::filled(12, 6, Rgba8::RED));
    layer.mask = Some(stripe());
    layer
}

#[test]
fn density_feather_and_offset_leave_original_alpha_untouched() {
    let mut layer = image();
    let mut doc = Document::empty("Test", 12, 6);
    layer.mask_settings.feather = 1;
    layer.mask_settings.density = 50;
    layer.offset_mask(vec2(1., 0.));
    let id = doc.add_layer(layer);
    let preview = doc.layers[0].mask_preview(12, 6).unwrap();
    let result = doc.composite();
    let alpha = Selection::layer_transparency(&doc, id).unwrap();
    for (x, expected) in [
        (0, 128),
        (1, 128),
        (2, 170),
        (3, 213),
        (4, 255),
        (6, 213),
        (7, 170),
        (8, 128),
    ] {
        assert_eq!(result.get_pixel(x, 2).unwrap().a, expected);
        assert_eq!(
            preview.get_pixel(x, 2),
            Some(Rgba8::rgb(expected, expected, expected))
        );
        assert_eq!(alpha.sample(vec2(x as f32, 2.)), expected);
    }
    doc.layers[0].mask_settings.density = 0;
    assert_eq!(&doc.composite(), doc.layers[0].as_raster().unwrap());
    doc.layers[0].mask_settings.density = 100;
    doc.layers[0].mask_settings.disabled = true;
    assert_eq!(&doc.composite(), doc.layers[0].as_raster().unwrap());
    assert_eq!(doc.layers[0].mask, Some(stripe()));
}

#[test]
fn detached_mask_stays_on_the_canvas_and_relinks_without_a_jump() {
    let mut doc = Document::empty("Move", 18, 6);
    let mut layer = image();
    layer.transform.translation.x = 2.;
    assert!(layer.set_mask_linked(false));
    layer.transform.translation.x = 4.;
    doc.add_layer(layer);
    let detached = doc.composite();
    assert_eq!(detached.get_pixel(4, 3), Some(Rgba8::RED));
    assert_eq!(detached.get_pixel(8, 3).unwrap().a, 0);
    assert!(doc.layers[0].set_mask_linked(true));
    assert_eq!(doc.composite(), detached);
    doc.layers[0].transform.translation.x += 2.;
    assert_eq!(doc.composite().get_pixel(8, 3), Some(Rgba8::RED));
    doc.layers[0].set_mask_linked(false);
    assert!(doc.crop(3, 0, 12, 6));
    assert_eq!(doc.composite().get_pixel(3, 3), Some(Rgba8::RED));
    assert_eq!(doc.composite().get_pixel(7, 3).unwrap().a, 0);
}

#[test]
fn link_switch_preserves_rotated_and_reflected_mask_coordinates() {
    let mut l = image();
    l.transform.rotation = 0.48;
    l.transform.scale = vec2(-2., 0.75);
    l.offset_mask(vec2(3., 1.));
    let mask = l.mask_matrix().unwrap();
    assert!(l.set_mask_linked(false));
    l.transform.rotation = -1.2;
    l.transform.scale = vec2(1.5, 3.);
    assert_eq!(mask, l.mask_matrix().unwrap());
    assert!(l.set_mask_linked(true));
    for p in [Vec2::ZERO, vec2(2., 1.), vec2(10., 6.)] {
        assert!(
            mask.transform_point2(p)
                .distance(l.mask_matrix().unwrap().transform_point2(p))
                < 1e-4
        );
    }
}

#[test]
fn group_and_adjustment_masks_use_the_same_density_and_position() {
    let mut doc = Document::empty("Groups", 12, 6);
    let a = doc.add_layer(Layer::new_raster(
        "R",
        PixelBuffer::filled(12, 6, Rgba8::RED),
    ));
    let b = doc.add_layer(Layer::new_raster("B", PixelBuffer::new(12, 6)));
    doc.edit_layers(&[a, b], StackEdit::Group).unwrap();
    let group = doc.selected_layer_mut().unwrap();
    group.mask = Some(stripe());
    group.offset_mask(vec2(2., 0.));
    group.mask_settings.density = 50;
    let mut adjust = Layer::new_adjustment("Invert");
    adjust.adjustments.invert = true;
    adjust.mask = group.mask.clone();
    adjust.mask_settings = group.mask_settings;
    doc.add_layer(adjust);
    let pixels = doc.composite();
    assert_eq!(pixels.get_pixel(5, 2), Some(Rgba8::rgb(0, 255, 255)));
    assert_eq!(pixels.get_pixel(2, 2).unwrap().a, 128);
    assert!(pixels.get_pixel(2, 2).unwrap().r.abs_diff(128) <= 1);
    for layer in &mut doc.layers {
        layer.mask_settings.disabled = true;
    }
    assert_eq!(
        doc.composite(),
        PixelBuffer::filled(12, 6, Rgba8::rgb(0, 255, 255))
    );
}

#[test]
fn apply_multiplies_pixel_alpha_once_and_preserves_layer_properties() {
    let mut layer = image();
    layer.kind = LayerKind::Raster(PixelBuffer::filled(12, 6, Rgba8::new(90, 120, 240, 180)));
    layer.mask_settings.feather = 1;
    layer.mask_settings.density = 77;
    layer.offset_mask(Vec2::X);
    layer.opacity = 0.8;
    let mut doc = Document::empty("Bake", 12, 6);
    doc.add_layer(layer);
    let before = doc.composite();
    assert!(doc.layers[0].apply_mask());
    assert!(doc.layers[0].mask.is_none());
    assert_eq!(doc.layers[0].mask_settings, MaskSettings::default());
    assert_eq!(doc.layers[0].opacity, 0.8);
    assert!(before
        .as_raw()
        .iter()
        .zip(doc.composite().as_raw())
        .all(|(x, y)| x.abs_diff(*y) <= 1));
    let mut protected = image();
    protected.mask_settings.disabled = true;
    assert!(!protected.apply_mask());
    protected.mask_settings.disabled = false;
    protected.adjustments.invert = true;
    assert!(!protected.apply_mask());
    assert_eq!(protected.mask, Some(stripe()));
}

#[test]
fn lifted_pixels_keep_the_effective_mask_in_their_new_local_grid() {
    let mut l = image();
    l.offset_mask(vec2(2., 0.));
    l.set_mask_linked(false);
    let (lifted, _) = Selection::all(12, 6).lift(&l, false).unwrap();
    assert_eq!(lifted.size(), Some(vec2(4., 6.)));
    assert_eq!(lifted.transform.translation, vec2(4., 0.));
    assert!(lifted.mask_settings.is_default());
    let mut doc = Document::empty("Lifted", 12, 6);
    doc.add_layer(lifted);
    let pixels = doc.composite();
    doc.layers[0] = l;
    assert_eq!(pixels, doc.composite());
}
