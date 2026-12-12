use oxylayer_core::{BlendMode, Document, Layer, LayerId, PixelBuffer, Rgba8, StackEdit};
use oxylayer_filter::{Effect, Filter};

fn solid(doc: &mut Document, color: Rgba8) -> LayerId {
    doc.add_layer(Layer::new_raster(
        "paint",
        PixelBuffer::filled(doc.width, doc.height, color),
    ))
}

fn group(doc: &mut Document, members: &[LayerId]) -> LayerId {
    doc.edit_layers(members, StackEdit::Group).unwrap();
    doc.selected_layer_id.unwrap()
}

#[test]
fn overlapping_children_share_one_opacity_and_blend() {
    let mut doc = Document::empty("nested", 1, 1);
    let red = solid(&mut doc, Rgba8::RED);
    let blue = solid(&mut doc, Rgba8::BLUE);
    let inner = group(&mut doc, &[red, blue]);
    doc.selected_layer_mut().unwrap().opacity = 0.5;
    assert_eq!(
        doc.composite().get_pixel(0, 0),
        Some(Rgba8::new(0, 0, 255, 128))
    );
    let clear = solid(&mut doc, Rgba8::TRANSPARENT);
    group(&mut doc, &[inner, clear]);
    let outer = doc.selected_layer_mut().unwrap();
    outer.opacity = 0.5;
    outer.blend_mode = BlendMode::Multiply;
    doc.background_color = Some(Rgba8::RED);
    assert_eq!(doc.composite().get_pixel(0, 0), Some(Rgba8::rgb(191, 0, 0)));
}

#[test]
fn plain_group_passes_through_and_partial_backdrop_only_blends_in_overlap() {
    let mut doc = Document::empty("edges", 1, 1);
    doc.background_color = Some(Rgba8::new(255, 0, 0, 128));
    let empty = solid(&mut doc, Rgba8::TRANSPARENT);
    let blue = solid(&mut doc, Rgba8::BLUE);
    doc.layers[1].blend_mode = BlendMode::Multiply;
    let before = doc.composite();
    assert_eq!(before.get_pixel(0, 0), Some(Rgba8::rgb(0, 0, 127)));
    group(&mut doc, &[empty, blue]);
    assert_eq!(doc.composite(), before);
    doc.selected_layer_mut().unwrap().mask = Some(PixelBuffer::filled(1, 1, Rgba8::WHITE));
    assert_eq!(doc.composite().get_pixel(0, 0), Some(Rgba8::BLUE));
}

#[test]
fn clip_chain_keeps_transformed_masked_base_alpha_and_blends_colors() {
    let mut doc = Document::empty("chain", 3, 1);
    let mut base = Layer::new_raster("base", PixelBuffer::filled(1, 1, Rgba8::RED));
    base.transform.translation.x = 1.;
    base.mask = Some(PixelBuffer::filled(1, 1, Rgba8::new(0, 0, 0, 127)));
    base.opacity = 0.5;
    doc.add_layer(base);
    solid(&mut doc, Rgba8::GREEN);
    doc.layers[1].is_clipping_mask = true;
    solid(&mut doc, Rgba8::BLUE);
    doc.layers[2].is_clipping_mask = true;
    doc.layers[2].blend_mode = BlendMode::Screen;
    doc.layers[2].opacity = 0.5;
    let output = doc.composite();
    assert_eq!(output.get_pixel(0, 0), Some(Rgba8::TRANSPARENT));
    assert_eq!(output.get_pixel(1, 0), Some(Rgba8::new(0, 255, 128, 64)));
    assert_eq!(output.get_pixel(2, 0), Some(Rgba8::TRANSPARENT));
    doc.layers[0].visible = false;
    assert_eq!(doc.composite(), PixelBuffer::new(3, 1));
}

#[test]
fn clipped_groups_and_bases_respect_parent_boundaries() {
    let mut doc = Document::empty("siblings", 2, 1);
    let a = solid(&mut doc, Rgba8::RED);
    let b = solid(&mut doc, Rgba8::BLUE);
    let base = group(&mut doc, &[a, b]);
    doc.selected_layer_mut().unwrap().mask = Some(PixelBuffer::filled(1, 1, Rgba8::WHITE));
    let c = solid(&mut doc, Rgba8::GREEN);
    let d = solid(&mut doc, Rgba8::WHITE);
    let clip = group(&mut doc, &[c, d]);
    doc.selected_layer_mut().unwrap().is_clipping_mask = true;
    assert_eq!(doc.state(clip).unwrap().clip_base, Some(2));
    assert_eq!(doc.state(c).unwrap().clip_base, None);
    assert_eq!(doc.composite().get_pixel(0, 0), Some(Rgba8::WHITE));
    assert_eq!(doc.composite().get_pixel(1, 0), Some(Rgba8::TRANSPARENT));
    doc.edit_layers(&[base], StackEdit::Delete).unwrap();
    assert_eq!(doc.composite(), PixelBuffer::new(2, 1));
    doc.find_layer_mut(clip).unwrap().is_clipping_mask = false;
    assert_eq!(doc.composite().get_pixel(1, 0), Some(Rgba8::WHITE));
}

#[test]
fn group_adjustments_and_filters_run_before_the_mask_and_survive_crop() {
    let mut doc = Document::empty("order", 2, 1);
    let a = solid(&mut doc, Rgba8::RED);
    let b = doc.add_layer(Layer::new_raster(
        "left",
        PixelBuffer::filled(1, 1, Rgba8::BLUE),
    ));
    group(&mut doc, &[a, b]);
    let folder = doc.selected_layer_mut().unwrap();
    folder.adjustments.invert = true;
    folder
        .effects
        .push(Effect::new(Filter::Pixelate { size: 2 }));
    folder.mask = Some(PixelBuffer::filled(1, 1, Rgba8::WHITE));
    folder.transform.translation.x = 1.;
    let output = doc.composite();
    assert_eq!(output.get_pixel(0, 0), Some(Rgba8::TRANSPARENT));
    let p = output.get_pixel(1, 0).unwrap();
    assert_eq!((p.g, p.a), (255, 255));
    assert!(p.r.abs_diff(128) <= 1 && p.b.abs_diff(128) <= 1);
    assert!(doc.crop(1, 0, 1, 1));
    assert_eq!(
        doc.composite().get_pixel(0, 0),
        Some(Rgba8::rgb(0, 255, 255))
    );
}
