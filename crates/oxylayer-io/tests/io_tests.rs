use oxylayer_core::{Document, Layer, PixelBuffer, Rgba8};
use oxylayer_io::{ImageCodec, ProjectFile};
use std::env::temp_dir;

#[test]
fn test_image_png_roundtrip() {
    let mut buf = PixelBuffer::new(32, 32);
    buf.set_pixel(10, 10, Rgba8::new(255, 128, 64, 255));

    let path = temp_dir().join("test_roundtrip.png");
    ImageCodec::save_png(&buf, &path).expect("Save PNG");

    let loaded = ImageCodec::load_image(&path).expect("Load PNG");
    assert_eq!(loaded.width(), 32);
    assert_eq!(loaded.height(), 32);
    assert_eq!(
        loaded.get_pixel(10, 10).unwrap(),
        Rgba8::new(255, 128, 64, 255)
    );

    let _ = std::fs::remove_file(path);
}

#[test]
fn test_project_file_roundtrip() {
    let mut doc = Document::new("My Project", 200, 150);
    let layer = Layer::new_raster("Extra Layer", PixelBuffer::filled(200, 150, Rgba8::BLUE));
    doc.add_layer(layer);

    let path = temp_dir().join("test_project.oxy");
    ProjectFile::save(&doc, &path).expect("Save Oxy Project");

    let loaded = ProjectFile::load(&path).expect("Load Oxy Project");
    assert_eq!(loaded.title, "My Project");
    assert_eq!(loaded.width, 200);
    assert_eq!(loaded.height, 150);
    assert_eq!(loaded.layer_count(), 2);

    let _ = std::fs::remove_file(path);
}

#[test]
fn project_preserves_effects_and_exports_the_rendered_pixels() {
    use oxylayer_io::Project;

    let dir = tempfile::tempdir().unwrap();
    let original = PixelBuffer::filled(12, 8, Rgba8::new(30, 60, 90, 128));
    let mut project = Project::from_image("Portrait", original.clone());
    project.effects.color_adjustments.invert = true;
    project.effects.vignette_enabled = true;

    let path = dir.path().join("portrait.oxy");
    ProjectFile::save_project(&project, &path).unwrap();
    let opened = ProjectFile::load_project(&path).unwrap();
    assert_eq!(opened, project);
    assert_eq!(ProjectFile::load(&path).unwrap(), project.document);
    assert_eq!(
        opened.document.selected_layer().unwrap().as_raster(),
        Some(&original)
    );

    let rendered = opened.effects.render(&opened.document);
    assert_ne!(rendered, opened.document.composite());
    assert_eq!(rendered.get_pixel(6, 4).unwrap().a, 128);
    let export = dir.path().join("portrait.png");
    ImageCodec::save_png(&rendered, &export).unwrap();
    assert_eq!(ImageCodec::load_image(&export).unwrap(), rendered);
}

#[test]
fn existing_oxy_documents_open_with_neutral_effects() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("previous.oxy");
    let document = Document::new("Previous project", 2, 2);
    ProjectFile::save(&document, &path).unwrap();

    let project = ProjectFile::load_project(&path).unwrap();
    assert_eq!(project.document, document);
    assert_eq!(
        project.effects.render(&project.document),
        document.composite()
    );
}

#[test]
fn invalid_raster_storage_is_rejected_before_the_editor_reads_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.oxy");
    let mut doc = serde_json::to_value(Document::new("Malformed", 2, 2)).unwrap();
    doc["layers"][0]["kind"]["Raster"]["data"] = serde_json::json!([0, 0, 0, 0]);
    let mut encoded = b"OXY1".to_vec();
    encoded.extend(zstd::encode_all(&serde_json::to_vec(&doc).unwrap()[..], 1).unwrap());
    std::fs::write(&path, encoded).unwrap();
    assert!(matches!(
        ProjectFile::load_project(&path),
        Err(oxylayer_io::IoError::InvalidFormat)
    ));
}

#[test]
fn preview_scales_around_canvas_origin_without_editing_layer_data() {
    let mut project = oxylayer_io::Project::from_image("Test", PixelBuffer::new(100, 80));
    let mut layer = Layer::new_raster("Mark", PixelBuffer::filled(20, 10, Rgba8::RED));
    layer.transform.translation.x = 20.;
    layer.transform.translation.y = 30.;
    project.document.add_layer(layer);
    let original = project.clone();
    let preview = project.effects.render_preview(&project.document, 50);
    assert_eq!((preview.width(), preview.height()), (50, 40));
    assert_eq!(preview.get_pixel(10, 15), Some(Rgba8::RED));
    assert_eq!(preview.get_pixel(19, 19), Some(Rgba8::RED));
    assert_eq!(preview.get_pixel(20, 20), Some(Rgba8::TRANSPARENT));
    assert_eq!(project, original);
}

#[test]
#[ignore = "manual release-mode timing on a 4K composition"]
fn time_arrange_preview() {
    let mut project = oxylayer_io::Project::from_image(
        "Background",
        PixelBuffer::filled(3840, 2160, Rgba8::WHITE),
    );
    project.document.add_layer(Layer::new_raster(
        "Photo",
        PixelBuffer::filled(2400, 1600, Rgba8::RED),
    ));
    for preview in [false, true] {
        let start = std::time::Instant::now();
        for frame in 0..10 {
            project
                .document
                .selected_layer_mut()
                .unwrap()
                .transform
                .rotation = frame as f32 * 0.03;
            std::hint::black_box(if preview {
                project.effects.render_preview(&project.document, 640)
            } else {
                project.effects.render(&project.document)
            });
        }
        println!("preview={preview}: {:?} per frame", start.elapsed() / 10);
    }
}

#[test]
fn masked_cropped_project_keeps_original_raster_and_matches_png() {
    let mut project =
        oxylayer_io::Project::from_image("Cutout", PixelBuffer::filled(8, 8, Rgba8::BLUE));
    let mut mask = PixelBuffer::new(8, 8);
    mask.set_pixel(2, 3, Rgba8::new(255, 255, 255, 125));
    project.document.layers[0].mask = Some(mask);
    assert!(project.document.crop(1, 1, 6, 6));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cutout.oxy");
    ProjectFile::save_project(&project, &path).unwrap();
    let opened = ProjectFile::load_project(&path).unwrap();
    assert_eq!(opened, project);
    let rendered = opened.effects.render(&opened.document);
    let export = dir.path().join("cutout.png");
    ImageCodec::save_png(&rendered, &export).unwrap();
    let image = ImageCodec::load_image(export).unwrap();
    assert_eq!(image, rendered);
    assert_eq!(image.get_pixel(1, 2), Some(Rgba8::new(0, 0, 255, 125)));
    assert_eq!(image.get_pixel(2, 2), Some(Rgba8::TRANSPARENT));
}
