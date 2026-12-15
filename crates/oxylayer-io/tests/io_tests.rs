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
    let mut cache = oxylayer_io::PreviewCache::default();
    for preview in ["full", "preview", "cached"] {
        let start = std::time::Instant::now();
        for frame in 0..10 {
            project
                .document
                .selected_layer_mut()
                .unwrap()
                .transform
                .rotation = frame as f32 * 0.03;
            std::hint::black_box(match preview {
                "cached" => cache.render(&project, 640),
                "preview" => project.effects.render_preview(&project.document, 640),
                _ => project.effects.render(&project.document),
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

#[test]
fn layered_effects_round_trip_without_baking_and_export_in_order() {
    use oxylayer_filter::{Curves, Effect, Filter, Levels};
    let dir = tempfile::tempdir().unwrap();
    let source = PixelBuffer::filled(4, 4, Rgba8::new(80, 100, 120, 170));
    let mut project = oxylayer_io::Project::from_image("Photo", source.clone());
    let layer = &mut project.document.layers[0];
    layer.adjustments.invert = true;
    let mut curves = Curves::default();
    curves.channels[1].points.insert(1, [175, 100]);
    layer.effects.push(Effect::new(Filter::Curves(curves)));
    layer.effects.push(Effect {
        enabled: false,
        mix: 0.6,
        filter: Filter::Pixelate { size: 8 },
    });
    project
        .effects
        .stack
        .push(Effect::new(Filter::Levels(Levels {
            output_white: 204,
            ..Default::default()
        })));
    let expected = project.effects.render(&project.document);
    assert_eq!(
        expected.get_pixel(0, 0),
        Some(Rgba8::new(80, 124, 108, 170))
    );
    let path = dir.path().join("adjusted.oxy");
    ProjectFile::save_project(&project, &path).unwrap();
    let opened = ProjectFile::load_project(&path).unwrap();
    assert_eq!(project, opened);
    assert_eq!(opened.document.layers[0].as_raster(), Some(&source));
    let png = dir.path().join("adjusted.png");
    ImageCodec::save_png(&opened.effects.render(&opened.document), &png).unwrap();
    assert_eq!(ImageCodec::load_image(&png).unwrap(), expected);
}

#[test]
fn filtered_preview_preserves_transformed_mask_and_source() {
    let mut project = oxylayer_io::Project::from_image("Preview", PixelBuffer::new(20, 20));
    let mut layer = Layer::new_raster("Large", PixelBuffer::filled(80, 40, Rgba8::RED));
    layer.adjustments.invert = true;
    let mut mask = PixelBuffer::new(80, 40);
    for y in 0..40 {
        for x in 0..40 {
            mask.set_pixel(x, y, Rgba8::WHITE);
        }
    }
    layer.mask = Some(mask);
    layer.transform.scale *= 0.2;
    layer.transform.translation.x = -30.;
    layer.transform.translation.y = -10.;
    project.document.add_layer(layer);
    let original = project.clone();
    let small = project.effects.render_preview(&project.document, 10);
    assert_eq!(small.get_pixel(2, 4), Some(Rgba8::new(0, 255, 255, 255)));
    assert_eq!(small.get_pixel(7, 4), Some(Rgba8::TRANSPARENT));
    assert_eq!(small.get_pixel(2, 1), Some(Rgba8::TRANSPARENT));
    assert_eq!(project, original);
}

#[test]
fn legacy_canvas_vignette_retains_its_strength_until_edited() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.oxy");
    let original = PixelBuffer::filled(8, 8, Rgba8::WHITE);
    let mut legacy =
        serde_json::to_value(oxylayer_io::Project::from_image("Old", original)).unwrap();
    legacy["effects"] = serde_json::json!({"vignette_enabled":true, "vignette_intensity":0.25});
    assert!(legacy["layers"][0].get("adjustments").is_none());
    assert!(legacy["layers"][0].get("effects").is_none());
    let mut encoded = b"OXY1".to_vec();
    encoded.extend(zstd::encode_all(&serde_json::to_vec(&legacy).unwrap()[..], 1).unwrap());
    std::fs::write(&path, encoded).unwrap();
    let mut project = ProjectFile::load_project(&path).unwrap();
    let corner =
        |p: &oxylayer_io::Project| p.effects.render(&p.document).get_pixel(0, 0).unwrap().r;
    assert_eq!(corner(&project), 0);
    project.effects.vignette_intensity = 0.;
    assert_eq!(corner(&project), 255);
    project.effects.vignette_mix = Some(0.5);
    ProjectFile::save_project(&project, &path).unwrap();
    assert_eq!(corner(&ProjectFile::load_project(&path).unwrap()), 128);
}

#[test]
fn invalid_curves_and_effect_values_are_rejected_on_open() {
    use oxylayer_filter::{Curves, Effect, Filter};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.oxy");
    let mut project = oxylayer_io::Project::from_image("Invalid", PixelBuffer::new(4, 4));
    let mut curves = Curves::default();
    curves.channels[0].points.clear();
    project.document.layers[0]
        .effects
        .push(Effect::new(Filter::Curves(curves)));
    ProjectFile::save_project(&project, &path).unwrap();
    assert!(matches!(
        ProjectFile::load_project(&path),
        Err(oxylayer_io::IoError::InvalidFormat)
    ));
    project.document.layers[0].effects.clear();
    project
        .effects
        .stack
        .push(Effect::new(Filter::Blur { radius: -1. }));
    ProjectFile::save_project(&project, &path).unwrap();
    assert!(matches!(
        ProjectFile::load_project(&path),
        Err(oxylayer_io::IoError::InvalidFormat)
    ));
}

#[test]
fn legacy_text_fields_load_and_bad_design_settings_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy-text.oxy");
    let mut doc = Document::new("Legacy", 120, 64);
    let mut layer = Layer::new_text("Caption", "Title", 32.);
    layer.adjustments.invert = true;
    doc.add_layer(layer);
    let mut value = serde_json::to_value(&doc).unwrap();
    let fields = value["layers"][1]["kind"]["Text"].as_object_mut().unwrap();
    for key in ["font", "alignment", "style"] {
        fields.remove(key);
    }
    let mut bytes = b"OXY1".to_vec();
    bytes.extend(zstd::encode_all(&serde_json::to_vec(&value).unwrap()[..], 1).unwrap());
    std::fs::write(&path, bytes).unwrap();
    let mut opened = ProjectFile::load_project(&path).unwrap();
    assert_eq!(opened.document, doc);
    assert_ne!(
        opened.document.composite(),
        PixelBuffer::filled(120, 64, Rgba8::WHITE)
    );
    if let oxylayer_core::LayerKind::Text(t) = &mut opened.document.layers[1].kind {
        t.font_size = -1.;
    }
    ProjectFile::save_project(&opened, &path).unwrap();
    assert!(matches!(
        ProjectFile::load_project(&path),
        Err(oxylayer_io::IoError::InvalidFormat)
    ));
}

#[test]
fn legacy_text_defaults_and_portable_path_type_round_trip() {
    use glam::Vec2;
    use oxylayer_core::LayerKind;
    use oxylayer_vector::{Command, Font, PathData, TextData};
    let legacy: TextData = serde_json::from_str(
        r#"{"text":"Old title","font":"Hack","font_size":36.0,"alignment":"Center"}"#,
    )
    .unwrap();
    assert!(legacy.kerning && legacy.system_font.is_none() && legacy.box_width.is_none());
    assert_eq!(legacy.font, Font::Hack);
    let mut doc = Document::empty("Type", 300, 150);
    let mut layer = Layer::new_text("Title", "", 24.);
    let data = TextData {
        system_font: Some("OxyLayer-Missing-Face-000000".into()),
        kerning: false,
        baseline_shift: 4.,
        paragraph_spacing: 8.,
        box_width: Some(170.),
        path_offset: 15.,
        reverse_path: true,
        baseline: Some(PathData {
            size: Vec2::new(200., 80.),
            commands: vec![
                Command::Move(Vec2::ZERO),
                Command::Quad(Vec2::new(80., 60.), Vec2::new(200., 0.)),
            ]
            .into(),
            even_odd: false,
        }),
        ..legacy
    };
    assert!(data.missing_font());
    layer.kind = LayerKind::Text(data);
    doc.add_layer(layer);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("type.oxy");
    ProjectFile::save(&doc, &path).unwrap();
    let saved = ProjectFile::load_project(&path).unwrap();
    assert_eq!(saved.document, doc);
    assert_eq!(saved.document.composite(), doc.composite());
    if let LayerKind::Text(t) = &mut doc.layers[0].kind {
        t.box_width = Some(-1.);
    }
    ProjectFile::save(&doc, &path).unwrap();
    assert!(ProjectFile::load_project(&path).is_err());
}

#[test]
fn masked_toucan_round_trips_with_the_original_image_and_transparent_png() {
    use oxylayer_core::Selection;
    use oxylayer_io::Project;
    let source = ImageCodec::load_image("tests/fixtures/Toucan.png").unwrap();
    let mut selection = Selection::subject(&source, 7, true).unwrap();
    selection.shift_edge(-1);
    selection.feather(1);
    let mut project = Project::from_image("Toucan", source.clone());
    project.document.layers[0].mask = selection.cutout_mask(&source, None);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cutout.oxy");
    ProjectFile::save_project(&project, &path).unwrap();
    let loaded = ProjectFile::load_project(&path).unwrap();
    assert_eq!(loaded.document.layers[0].as_raster(), Some(&source));
    let pixels = loaded.effects.render(&loaded.document);
    assert_eq!(pixels.get_pixel(0, 0).unwrap().a, 0);
    assert_eq!(pixels.get_pixel(380, 222).unwrap().a, 255);
    assert_eq!(pixels.get_pixel(375, 570).unwrap().a, 0);
    assert!(pixels
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| (1..255).contains(&p[3])));
    let png = dir.path().join("cutout.png");
    ImageCodec::save_png(&pixels, &png).unwrap();
    assert_eq!(pixels, ImageCodec::load_image(&png).unwrap());
}

#[test]
fn cached_preview_preserves_groups_clipping_and_invalidates_lower_edits() {
    use oxylayer_core::StackEdit;
    use oxylayer_io::{PreviewCache, Project};
    let mut project = Project::from_image("Base", PixelBuffer::filled(20, 12, Rgba8::RED));
    let doc = &mut project.document;
    let a = doc.add_layer(Layer::new_raster(
        "Base",
        PixelBuffer::filled(6, 12, Rgba8::WHITE),
    ));
    let mut clipped = Layer::new_adjustment("Negative");
    clipped.is_clipping_mask = true;
    clipped.adjustments.invert = true;
    let b = doc.add_layer(clipped);
    let mut cache = PreviewCache::default();
    for grouped in [false, true] {
        if grouped {
            project
                .document
                .edit_layers(&[a, b], StackEdit::Group)
                .unwrap();
        }
        project.document.select_only(Some(b));
        for size in [10, 10, 16, 20] {
            assert_eq!(
                cache.render(&project, size),
                project.effects.render_preview(&project.document, size)
            );
            project.document.find_layer_mut(b).unwrap().opacity *= 0.5;
            project.document.layers[0].transform.translation.x += 1.;
        }
    }
    project.document.layers[0]
        .as_raster_mut()
        .unwrap()
        .fill(Rgba8::GREEN);
    assert_eq!(
        cache.render(&project, 20),
        project.effects.render_preview(&project.document, 20)
    );
}

#[test]
fn many_layer_cached_preview_matches_a_fresh_render() {
    let mut project =
        oxylayer_io::Project::from_image("Stack", PixelBuffer::filled(256, 128, Rgba8::GREEN));
    for i in 0..256 {
        let mut tile = Layer::new_raster(
            "Tile",
            PixelBuffer::filled(16, 16, Rgba8::new(120, 60, 200, 150)),
        );
        tile.transform.translation.x = (i % 32 * 8) as f32;
        tile.transform.translation.y = (i / 32 * 16) as f32;
        project.document.add_layer(tile);
    }
    let mut cache = oxylayer_io::PreviewCache::default();
    for x in [0., 10., 30.] {
        project
            .document
            .selected_layer_mut()
            .unwrap()
            .transform
            .translation
            .x = x;
        assert_eq!(
            cache.render(&project, 128),
            project.effects.render_preview(&project.document, 128)
        );
    }
}

#[test]
fn project_guides_follow_artwork_without_changing_the_render() {
    use oxylayer_core::{Anchor, Guide, Sampling};
    use oxylayer_io::Project;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.oxy");
    let mut project = Project::from_image("Artwork", PixelBuffer::filled(80, 60, Rgba8::BLUE));
    let before = project.effects.render(&project.document);
    ProjectFile::save_project(&project, &path).unwrap();
    assert!(ProjectFile::load_project(&path)
        .unwrap()
        .document
        .guides
        .is_empty());

    let guides = |x, y| {
        vec![
            Guide {
                vertical: true,
                position: x,
            },
            Guide {
                vertical: false,
                position: y,
            },
        ]
    };
    project.document.guides = guides(10., 22.5);
    ProjectFile::save_project(&project, &path).unwrap();
    let loaded = ProjectFile::load_project(&path).unwrap();
    assert_eq!(loaded, project);
    assert_eq!(loaded.effects.render(&loaded.document), before);

    let mut doc = loaded.document;
    assert!(doc.resize_image(160, 120, 72., Sampling::Bilinear).unwrap());
    assert_eq!(doc.guides, guides(20., 45.));
    assert!(doc.resize_canvas(200, 140, [Anchor::Center, Anchor::End]));
    assert_eq!(doc.guides, guides(40., 65.));
    assert!(doc.crop(50, 10, 100, 100));
    assert_eq!(doc.guides, guides(-10., 55.));
    assert!(doc.resize_canvas(150, 100, [Anchor::End, Anchor::Start]));
    assert_eq!(doc.guides, guides(40., 55.));
}

#[test]
fn reject_excessive_project_guides() {
    use oxylayer_core::Guide;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("too_many.oxy");
    let mut doc = Document::new("Layout", 32, 32);
    doc.guides = vec![
        Guide {
            vertical: true,
            position: 12.
        };
        Guide::LIMIT + 1
    ];
    ProjectFile::save(&doc, &path).unwrap();
    assert!(ProjectFile::load_project(&path).is_err());
}
