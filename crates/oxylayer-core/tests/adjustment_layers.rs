use oxylayer_core::{BlendMode, Document, Layer, PixelBuffer, Rgba8, StackEdit};
use oxylayer_filter::{Effect, Filter};

fn invert() -> Layer {
    let mut layer = Layer::new_adjustment("Invert");
    layer.adjustments.invert = true;
    layer
}

fn solid(width: u32, color: Rgba8) -> Layer {
    Layer::new_raster("Artwork", PixelBuffer::filled(width, 1, color))
}

const CYAN: Rgba8 = Rgba8::rgb(0, 255, 255);
const YELLOW: Rgba8 = Rgba8::rgb(255, 255, 0);

#[test]
fn stack_order_visibility_and_live_source_changes() {
    let mut doc = Document::empty("stack", 2, 1);
    let base = doc.add_layer(solid(2, Rgba8::RED));
    let edit = doc.add_layer(invert());
    doc.add_layer(solid(1, Rgba8::BLUE));
    let output = doc.composite();
    assert_eq!(output.get_pixel(0, 0), Some(Rgba8::BLUE));
    assert_eq!(output.get_pixel(1, 0), Some(CYAN));
    assert!(doc.move_layer_up(edit));
    assert_eq!(doc.composite().get_pixel(0, 0), Some(YELLOW));
    doc.find_layer_mut(edit).unwrap().visible = false;
    assert_eq!(doc.composite().get_pixel(1, 0), Some(Rgba8::RED));
    doc.find_layer_mut(edit).unwrap().visible = true;
    doc.find_layer_mut(base)
        .unwrap()
        .as_raster_mut()
        .unwrap()
        .set_pixel(1, 0, Rgba8::BLACK);
    assert_eq!(doc.composite().get_pixel(1, 0), Some(Rgba8::WHITE));
    doc.add_layer(invert());
    assert_eq!(doc.composite().get_pixel(1, 0), Some(Rgba8::BLACK));
}

#[test]
fn mask_and_opacity_mix_color_without_applying_source_alpha_twice() {
    let mut doc = Document::empty("mask", 3, 1);
    let red = Rgba8::new(255, 0, 0, 80);
    doc.add_layer(solid(2, red));
    let mut layer = invert();
    layer.opacity = 0.5;
    layer.mask = Some(PixelBuffer::filled(2, 1, Rgba8::new(255, 255, 255, 128)));
    layer.transform.translation.x = 1.;
    doc.add_layer(layer);
    let output = doc.composite();
    assert_eq!(output.get_pixel(0, 0), Some(red));
    assert_eq!(output.get_pixel(1, 0), Some(Rgba8::new(191, 64, 64, 80)));
    assert_eq!(output.get_pixel(2, 0), Some(Rgba8::TRANSPARENT));
    assert!(doc.crop(1, 0, 2, 1));
    assert_eq!(doc.composite().get_pixel(0, 0), output.get_pixel(1, 0));
}

#[test]
fn blend_and_spatial_filters_preserve_the_original_silhouette() {
    let mut doc = Document::empty("blend", 4, 1);
    doc.add_layer(solid(1, Rgba8::new(255, 0, 0, 115)));
    let mut edit = invert();
    edit.blend_mode = BlendMode::Multiply;
    edit.effects.push(Effect::new(Filter::Pixelate { size: 4 }));
    doc.add_layer(edit);
    let output = doc.composite();
    assert_eq!(output.get_pixel(0, 0), Some(Rgba8::new(0, 0, 0, 115)));
    assert_eq!(output.get_pixel(1, 0), Some(Rgba8::TRANSPARENT));
    doc.selected_layer_mut().unwrap().blend_mode = BlendMode::Normal;
    let output = doc.composite();
    assert_eq!(output.get_pixel(0, 0).unwrap().a, 115);
    assert_eq!(output.get_pixel(1, 0), Some(Rgba8::TRANSPARENT));
}

#[test]
fn group_scope_and_bypass_preserve_the_external_backdrop() {
    let mut doc = Document::empty("group", 2, 1);
    doc.add_layer(solid(2, Rgba8::RED));
    let mut blue = solid(1, Rgba8::BLUE);
    blue.blend_mode = BlendMode::Multiply;
    let child = doc.add_layer(blue);
    let edit = doc.add_layer(invert());
    doc.edit_layers(&[child, edit], StackEdit::Group).unwrap();
    let output = doc.composite();
    assert_eq!(output.get_pixel(0, 0), Some(YELLOW));
    assert_eq!(output.get_pixel(1, 0), Some(Rgba8::RED));
    doc.find_layer_mut(edit).unwrap().visible = false;
    assert_eq!(doc.composite().get_pixel(0, 0), Some(Rgba8::BLACK));
    let layer = doc.find_layer_mut(edit).unwrap();
    layer.visible = true;
    layer.adjustments = Default::default();
    assert_eq!(doc.composite().get_pixel(0, 0), Some(Rgba8::BLACK));
}

#[test]
fn inserting_above_a_base_keeps_clipped_siblings_together() {
    let mut doc = Document::empty("clip", 2, 1);
    doc.add_layer(solid(2, Rgba8::RED));
    let base = doc.add_layer(solid(1, Rgba8::GREEN));
    let mut blue = solid(2, Rgba8::BLUE);
    blue.is_clipping_mask = true;
    let overlay = doc.add_layer(blue);
    doc.edit_layers(&[base, overlay], StackEdit::Group).unwrap();
    doc.select_only(Some(base));
    doc.insert_above_selection(invert());
    let edit = doc.selected_layer_id.unwrap();
    assert_eq!(doc.state(edit).unwrap().clip_base, Some(1));
    assert_eq!(doc.state(overlay).unwrap().clip_base, Some(1));
    doc.selected_layer_mut().unwrap().is_clipping_mask = true;
    let output = doc.composite();
    assert_eq!(output.get_pixel(0, 0), Some(YELLOW));
    assert_eq!(output.get_pixel(1, 0), Some(Rgba8::RED));
    doc.find_layer_mut(base).unwrap().visible = false;
    assert_eq!(doc.composite(), PixelBuffer::filled(2, 1, Rgba8::RED));
}
