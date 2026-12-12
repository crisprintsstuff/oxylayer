use oxylayer_core::{BlendMode, Document, HistoryManager, Layer, PixelBuffer, Rgba32F, Rgba8};

#[test]
fn test_color_srgb_linear_roundtrip() {
    let original = Rgba32F::new(0.5, 0.25, 0.75, 1.0);
    let linear = original.srgb_to_linear();
    let back = linear.linear_to_srgb();

    assert!((original.r - back.r).abs() < 1e-4);
    assert!((original.g - back.g).abs() < 1e-4);
    assert!((original.b - back.b).abs() < 1e-4);
}

#[test]
fn test_color_hsl_roundtrip() {
    let original = Rgba32F::new(0.2, 0.6, 0.9, 1.0);
    let (h, s, l, a) = original.to_hsl();
    let back = Rgba32F::from_hsl(h, s, l, a);

    assert!((original.r - back.r).abs() < 1e-3);
    assert!((original.g - back.g).abs() < 1e-3);
    assert!((original.b - back.b).abs() < 1e-3);
}

#[test]
fn test_blend_modes() {
    let white = Rgba32F::WHITE;
    let black = Rgba32F::BLACK;
    let red = Rgba32F::new(1.0, 0.0, 0.0, 1.0);

    // Normal blend
    let res = BlendMode::Normal.blend(white, red, 1.0);
    assert_eq!(res.r, 1.0);
    assert_eq!(res.g, 0.0);
    assert_eq!(res.b, 0.0);

    // Multiply: white * red = red
    let res = BlendMode::Multiply.blend(white, red, 1.0);
    assert_eq!(res.r, 1.0);
    assert_eq!(res.g, 0.0);
    assert_eq!(res.b, 0.0);

    // Multiply: black * red = black
    let res = BlendMode::Multiply.blend(black, red, 1.0);
    assert_eq!(res.r, 0.0);
    assert_eq!(res.g, 0.0);
    assert_eq!(res.b, 0.0);

    // Screen: black + red = red
    let res = BlendMode::Screen.blend(black, red, 1.0);
    assert_eq!(res.r, 1.0);
    assert_eq!(res.g, 0.0);
    assert_eq!(res.b, 0.0);
}

#[test]
fn test_buffer_flip_and_resize() {
    let mut buf = PixelBuffer::new(2, 2);
    buf.set_pixel(0, 0, Rgba8::RED);
    buf.set_pixel(1, 0, Rgba8::BLUE);
    buf.set_pixel(0, 1, Rgba8::GREEN);
    buf.set_pixel(1, 1, Rgba8::WHITE);

    buf.flip_horizontal();
    assert_eq!(buf.get_pixel(0, 0).unwrap(), Rgba8::BLUE);
    assert_eq!(buf.get_pixel(1, 0).unwrap(), Rgba8::RED);

    let resized = buf.resize_bilinear(4, 4);
    assert_eq!(resized.width(), 4);
    assert_eq!(resized.height(), 4);
}

#[test]
fn test_document_composite() {
    let mut doc = Document::new("Test Canvas", 100, 100);
    assert_eq!(doc.layer_count(), 1);

    let top_buf = PixelBuffer::filled(100, 100, Rgba8::new(255, 0, 0, 128));
    let mut top_layer = Layer::new_raster("Red Overlay", top_buf);
    top_layer.opacity = 0.5;
    doc.add_layer(top_layer);

    let comp = doc.composite();
    assert_eq!(comp.width(), 100);
    assert_eq!(comp.height(), 100);

    // Top left should be a blend of white background and red overlay
    let px = comp.get_pixel(0, 0).unwrap();
    assert!(px.r > 200);
    assert!(px.g > 100 && px.g < 255);
}

#[test]
fn test_history_undo_redo() {
    let mut doc = Document::new("Doc", 50, 50);
    let mut history = HistoryManager::new(10);

    history.push_snapshot(&doc);
    let layer = Layer::new_raster("Extra", PixelBuffer::new(50, 50));
    doc.add_layer(layer);
    assert_eq!(doc.layer_count(), 2);

    assert!(history.can_undo());
    assert!(history.undo(&mut doc));
    assert_eq!(doc.layer_count(), 1);

    assert!(history.can_redo());
    assert!(history.redo(&mut doc));
    assert_eq!(doc.layer_count(), 2);
}

#[test]
fn history_shares_unedited_pixels_and_isolates_writes() {
    let mut doc = Document::new("Shared", 16, 16);
    let original = doc.clone();
    let pixels = original.layers[0].as_raster().unwrap().as_raw().as_ptr();
    doc.layers[0].transform.translation.x = 2.;
    assert_eq!(doc.layers[0].as_raster().unwrap().as_raw().as_ptr(), pixels);
    doc.layers[0]
        .as_raster_mut()
        .unwrap()
        .set_pixel(0, 0, Rgba8::RED);
    assert_ne!(doc.layers[0].as_raster().unwrap().as_raw().as_ptr(), pixels);
    assert_eq!(
        original.layers[0].as_raster().unwrap().get_pixel(0, 0),
        Some(Rgba8::WHITE)
    );
}

#[test]
fn flipped_layer_keeps_edge_pixels_and_transparent_colors_do_not_bleed() {
    let mut doc = Document::new("Flip", 2, 1);
    doc.background_color = None;
    let layer = &mut doc.layers[0];
    layer.transform.scale.x = -1.;
    let buf = layer.as_raster_mut().unwrap();
    buf.set_pixel(0, 0, Rgba8::RED);
    buf.set_pixel(1, 0, Rgba8::new(0, 0, 255, 0));
    let halfway = buf.sample_bilinear(0.5, 0.);
    assert_eq!(halfway, Rgba32F::new(1., 0., 0., 0.5));
    let result = doc.composite();
    assert_eq!(result.get_pixel(0, 0), Some(Rgba8::TRANSPARENT));
    assert_eq!(result.get_pixel(1, 0), Some(Rgba8::RED));
}

#[test]
fn selection_even_odd_fill_feather_and_inverse() {
    use glam::vec2;
    use oxylayer_core::Selection;
    let polygon = [
        vec2(1., 1.),
        vec2(7., 1.),
        vec2(7., 4.),
        vec2(4., 4.),
        vec2(4., 7.),
        vec2(1., 7.),
    ];
    let mut sel = Selection::from_outline(8, 8, &polygon).unwrap();
    assert_eq!(sel.alpha().iter().filter(|&&a| a == 255).count(), 27);
    assert_eq!(sel.sample(vec2(-0.1, 3.)), 0);
    assert_eq!(sel.sample(vec2(5., 5.)), 0);
    sel.feather(1);
    assert_eq!(sel.sample(vec2(2., 2.)), 255);
    assert_eq!(sel.sample(vec2(4., 0.)), 85);
    assert_eq!(sel.sample(vec2(4., 1.)), 170);
    sel.invert();
    assert_eq!(sel.sample(vec2(4., 1.)), 85);
    assert_eq!(sel.sample(vec2(2., 2.)), 0);
    assert!(Selection::from_outline(8, 8, &polygon[..2]).is_none());
}

#[test]
fn masked_composite_interpolates_coverage_before_color() {
    let mut doc = Document::new("Mask", 2, 1);
    doc.background_color = None;
    let layer = &mut doc.layers[0];
    let buf = layer.as_raster_mut().unwrap();
    buf.set_pixel(0, 0, Rgba8::BLUE);
    buf.set_pixel(1, 0, Rgba8::RED);
    let mut mask = PixelBuffer::new(2, 1);
    mask.set_pixel(0, 0, Rgba8::WHITE);
    layer.mask = Some(mask);
    let rendered = doc.composite();
    assert_eq!(rendered.get_pixel(0, 0), Some(Rgba8::BLUE));
    assert_eq!(rendered.get_pixel(1, 0), Some(Rgba8::TRANSPARENT));
    doc.layers[0].transform.translation.x = 0.5;
    assert_eq!(
        doc.composite().get_pixel(1, 0),
        Some(Rgba8::new(0, 0, 255, 128))
    );
}

#[test]
fn crop_preserves_hidden_and_locked_layer_pixels() {
    let mut doc = Document::new("Crop", 8, 6);
    doc.layers[0].locked = true;
    doc.layers[0].visible = false;
    let mut mark = Layer::new_raster("Mark", PixelBuffer::filled(2, 1, Rgba8::RED));
    mark.transform.translation = glam::vec2(3., 2.);
    mark.mask = Some(PixelBuffer::filled(2, 1, Rgba8::WHITE));
    doc.add_layer(mark);
    let before = doc.clone();
    assert!(!doc.crop(0, 0, 0, 4));
    assert!(!doc.crop(u32::MAX, 0, 1, 1));
    assert!(!doc.crop(0, 0, 8, 6));
    assert_eq!(doc, before);
    assert!(doc.crop(2, 1, 4, 4));
    assert_eq!(doc.layers[0].transform.translation, glam::vec2(-2., -1.));
    for (old, new) in before.layers.iter().zip(&doc.layers) {
        assert_eq!(old.kind, new.kind);
        assert_eq!(old.mask, new.mask);
    }
    assert_eq!(doc.composite().get_pixel(1, 1), Some(Rgba8::RED));
}

#[test]
fn layer_adjustments_precede_local_effects_mask_and_transform() {
    use oxylayer_filter::{Effect, Filter, Levels};
    let mut doc = Document::new("Layers", 4, 1);
    doc.layers = vec![Layer::new_raster(
        "Base",
        PixelBuffer::filled(4, 1, Rgba8::BLUE),
    )];
    let source = PixelBuffer::filled(2, 1, Rgba8::RED);
    let mut photo = Layer::new_raster("Photo", source.clone());
    photo.transform.translation.x = 1.;
    let mut mask = PixelBuffer::new(2, 1);
    mask.set_pixel(0, 0, Rgba8::WHITE);
    photo.mask = Some(mask);
    photo.adjustments.invert = true;
    photo.effects.push(Effect::new(Filter::Levels(Levels {
        output_white: 200,
        ..Default::default()
    })));
    doc.add_layer(photo);
    let rendered = doc.composite();
    assert_eq!(rendered.get_pixel(0, 0), Some(Rgba8::BLUE));
    assert_eq!(rendered.get_pixel(1, 0), Some(Rgba8::new(0, 200, 200, 255)));
    assert_eq!(rendered.get_pixel(2, 0), Some(Rgba8::BLUE));
    assert_eq!(doc.layers[1].as_raster(), Some(&source));
}

#[test]
fn history_labels_follow_redo_eviction_and_branching() {
    let mut h = HistoryManager::new(2);
    h.push_named(&0, "First");
    h.push_named(&1, "Second");
    h.push_named(&2, "Third");
    let mut now = 3;
    assert!(h.undo(&mut now));
    assert_eq!(h.position(), 1);
    assert_eq!(h.actions().collect::<Vec<_>>(), ["Second", "Third"]);
    assert!(h.redo(&mut now));
    assert_eq!(now, 3);
    h.undo(&mut now);
    h.push_named(&now, "Other");
    assert!(!h.can_redo());
    assert_eq!(h.actions().collect::<Vec<_>>(), ["Second", "Other"]);
}

#[test]
fn bounded_composite_matches_full_canvas_inverse_sampling() {
    let mut doc = Document::empty("bounds", 81, 63);
    let mut layer = Layer::new_raster("small", PixelBuffer::filled(7, 11, Rgba8::RED));
    layer.transform.rotation = 0.85;
    layer.transform.scale = glam::vec2(-2.25, 1.3);
    layer.transform.pivot = glam::vec2(0.25, 0.8);
    for at in [(-2., -3.), (30.7, 40.4), (77., 55.), (120., 100.)] {
        layer.transform.translation = at.into();
        let inverse = layer.transform.to_inverse_affine2(7., 11.).unwrap();
        doc.layers = vec![layer.clone()];
        let result = doc.composite();
        for y in 0..doc.height {
            for x in 0..doc.width {
                let p = inverse.transform_point2(glam::vec2(x as f32 + 0.5, y as f32 + 0.5));
                let inside = (0.0..7.).contains(&p.x) && (0.0..11.).contains(&p.y);
                assert_eq!(result.get_pixel(x, y).unwrap().a > 0, inside);
            }
        }
    }
}
