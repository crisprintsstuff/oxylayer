use oxylayer_core::{Layer, PixelBuffer, Rgba8};
use oxylayer_filter::{Effect, Filter};
use oxylayer_io::{ImageCodec, Project, ProjectFile};

#[test]
fn editable_adjustment_round_trip_preview_and_flattened_export() {
    let mut project = Project::from_image("Original", PixelBuffer::filled(16, 4, Rgba8::RED));
    let original = project.document.layers[0].clone();
    let mut adjustment = Layer::new_adjustment("Tint");
    adjustment.opacity = 0.75;
    adjustment.adjustments.invert = true;
    adjustment
        .effects
        .push(Effect::new(Filter::Pixelate { size: 4 }));
    adjustment.mask = Some(PixelBuffer::filled(8, 4, Rgba8::WHITE));
    adjustment.transform.translation.x = 4.;
    project.document.add_layer(adjustment);
    project.effects.color_adjustments.invert = true;
    let expected = project.effects.render(&project.document);
    assert_eq!(expected.get_pixel(2, 0), Some(Rgba8::rgb(0, 255, 255)));
    assert_eq!(expected.get_pixel(6, 0), Some(Rgba8::rgb(191, 64, 64)));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("adjusted.oxy");
    ProjectFile::save_project(&project, &path).unwrap();
    let mut opened = ProjectFile::load_project(path).unwrap();
    assert_eq!(opened, project);
    let preview = opened.effects.render_preview(&opened.document, 8);
    for x in 0..8 {
        assert_eq!(preview.get_pixel(x, 0), expected.get_pixel(2 * x, 0));
    }
    let png = dir.path().join("result.png");
    ImageCodec::save_png(&opened.effects.render(&opened.document), &png).unwrap();
    assert_eq!(ImageCodec::load_image(png).unwrap(), expected);
    opened.document.selected_layer_mut().unwrap().visible = false;
    assert_eq!(opened.document.layers[0], original);
    assert_eq!(opened.document.composite(), *original.as_raster().unwrap());
}

#[test]
fn svg_does_not_silently_discard_an_active_adjustment() {
    let mut project = Project::from_image("Vector", PixelBuffer::filled(4, 4, Rgba8::BLUE));
    project.document.add_layer(Layer::new_adjustment("Color"));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("adjusted.svg");
    ImageCodec::save_svg(&project, false, &path).unwrap();
    let saved = std::fs::read(&path).unwrap();
    project
        .document
        .selected_layer_mut()
        .unwrap()
        .adjustments
        .invert = true;
    assert!(ImageCodec::save_svg(&project, false, &path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    project.document.selected_layer_mut().unwrap().visible = false;
    ImageCodec::save_svg(&project, false, &path).unwrap();
}
