use glam::{vec2, Affine2};
use oxylayer_core::{PixelBuffer, Rgba8};
use oxylayer_io::{ImageCodec, Project, ProjectFile};

#[test]
fn detached_mask_keeps_placement_in_preview_project_and_export() {
    let mut project = Project::from_image("Masked", PixelBuffer::filled(32, 16, Rgba8::RED));
    let layer = project.document.selected_layer_mut().unwrap();
    layer.mask = Some(PixelBuffer::filled(32, 16, Rgba8::WHITE));
    layer.offset_mask(vec2(8., 0.));
    assert!(layer.set_mask_linked(false));
    layer.transform.translation.x = 2.;
    layer.mask_settings.feather = 2;
    layer.mask_settings.density = 50;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("example.oxy");
    ProjectFile::save_project(&project, &path).unwrap();
    let mut opened = ProjectFile::load_project(&path).unwrap();
    assert_eq!(opened, project);
    let preview = opened.effects.render_preview(&opened.document, 16);
    let result = opened.effects.render(&opened.document);
    for (x, a) in [(0, 0), (2, 128), (3, 128), (4, 255), (10, 255)] {
        assert_eq!(preview.get_pixel(x, 3).unwrap().a, a);
        assert_eq!(result.get_pixel(2 * x, 6).unwrap().a, a);
    }
    let png = dir.path().join("output.png");
    ImageCodec::save_png(&result, &png).unwrap();
    assert_eq!(ImageCodec::load_image(&png).unwrap(), result);
    opened
        .document
        .selected_layer_mut()
        .unwrap()
        .mask_settings
        .disabled = true;
    ProjectFile::save_project(&opened, &path).unwrap();
    let disabled = ProjectFile::load_project(&path).unwrap();
    assert_eq!(disabled, opened);
    assert_eq!(
        disabled.document.composite().get_pixel(4, 6).unwrap().a,
        255
    );
}

#[test]
fn rejects_invalid_mask_settings() {
    let mut project = Project::from_image("Invalid", PixelBuffer::new(2, 2));
    project.document.selected_layer_mut().unwrap().mask = Some(PixelBuffer::new(2, 2));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.oxy");
    for (density, feather, placement) in [
        (101, 0, Affine2::IDENTITY),
        (100, 101, Affine2::IDENTITY),
        (100, 0, Affine2::ZERO),
    ] {
        let s = &mut project.document.selected_layer_mut().unwrap().mask_settings;
        s.density = density;
        s.feather = feather;
        s.placement = placement;
        ProjectFile::save_project(&project, &path).unwrap();
        assert!(ProjectFile::load_project(&path).is_err());
    }
}
