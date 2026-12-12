use oxylayer_core::{LayerKind, StackEdit};
use oxylayer_io::{ImageCodec, ProjectFile};
use std::path::Path;

#[test]
fn grouped_paths_reopen_and_export_with_inherited_visibility() {
    let (mut project, _) = ImageCodec::open_image(Path::new("tests/fixtures/Tide.eps")).unwrap();
    let doc = &mut project.document;
    let before = doc.composite();
    let ids: Vec<_> = doc.layers[1..4].iter().map(|l| l.id).collect();
    doc.edit_layers(&ids, StackEdit::Group).unwrap();
    assert_eq!(doc.composite(), before);
    doc.selected_layer_mut().unwrap().visible = false;
    let expected = doc.composite();
    assert_ne!(expected.get_pixel(400, 200), before.get_pixel(400, 200));
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("project.oxy");
    ProjectFile::save_project(&project, &file).unwrap();
    let reopened = ProjectFile::load_project(&file).unwrap();
    assert_eq!(project, reopened);
    assert_eq!(reopened.effects.render(&reopened.document), expected);
    let group = project.document.selected_layer_mut().unwrap();
    group.kind = LayerKind::Group(vec![group.id]);
    ProjectFile::save_project(&project, &file).unwrap();
    assert!(ProjectFile::load_project(file).is_err());
}

#[test]
fn clipped_paths_and_styled_group_round_trip_and_export() {
    use oxylayer_core::{BlendMode, PixelBuffer, Rgba8};
    use oxylayer_filter::{Effect, Filter};
    let (mut project, _) = ImageCodec::open_image(Path::new("tests/fixtures/Tide.eps")).unwrap();
    let doc = &mut project.document;
    let ids: Vec<_> = doc.layers.iter().map(|l| l.id).collect();
    doc.edit_layers(&ids[1..4], StackEdit::Group).unwrap();
    doc.edit_layers(&ids[4..], StackEdit::Group).unwrap();
    let ocean = doc.selected_layer_mut().unwrap();
    ocean.is_clipping_mask = true;
    ocean.opacity = 0.8;
    ocean.blend_mode = BlendMode::Multiply;
    ocean
        .effects
        .push(Effect::new(Filter::Pixelate { size: 16 }));
    ocean.mask = Some(PixelBuffer::filled(400, 800, Rgba8::WHITE));
    let expected = project.effects.render(doc);
    assert_ne!(expected.get_pixel(360, 430), expected.get_pixel(440, 430));
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("clipping.oxy");
    let png = dir.path().join("clipping.png");
    ProjectFile::save_project(&project, &file).unwrap();
    let opened = ProjectFile::load_project(file).unwrap();
    assert_eq!(opened, project);
    ImageCodec::save_png(&opened.effects.render(&opened.document), &png).unwrap();
    assert_eq!(ImageCodec::load_image(png).unwrap(), expected);
}

#[test]
fn preview_scales_group_mask_and_effect_radius_once() {
    use oxylayer_core::{Layer, PixelBuffer, Rgba8};
    use oxylayer_filter::{Effect, Filter};
    use oxylayer_io::Project;
    let mut project = Project::from_image("preview", PixelBuffer::filled(16, 4, Rgba8::RED));
    let doc = &mut project.document;
    let a = doc.layers[0].id;
    let b = doc.add_layer(Layer::new_raster(
        "left",
        PixelBuffer::filled(6, 4, Rgba8::BLUE),
    ));
    doc.edit_layers(&[a, b], StackEdit::Group).unwrap();
    let group = doc.selected_layer_mut().unwrap();
    group
        .effects
        .push(Effect::new(Filter::Pixelate { size: 4 }));
    group.mask = Some(PixelBuffer::filled(8, 4, Rgba8::WHITE));
    group.transform.translation.x = 4.;
    let preview = project.effects.render_preview(doc, 8);
    let full = project.effects.render(doc);
    for x in 0..8 {
        assert_eq!(preview.get_pixel(x, 0), full.get_pixel(x * 2, 0));
    }
    assert_eq!(preview.get_pixel(1, 0), Some(Rgba8::TRANSPARENT));
    assert_eq!(preview.get_pixel(4, 0), Some(Rgba8::RED));
    assert_eq!(preview.get_pixel(6, 0), Some(Rgba8::TRANSPARENT));
}
