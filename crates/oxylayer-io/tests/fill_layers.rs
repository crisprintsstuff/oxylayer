use glam::vec2;
use oxylayer_core::{Layer, LayerKind, PixelBuffer, Rgba8};
use oxylayer_io::{ImageCodec, Project, ProjectFile};
use oxylayer_vector::{FillLayer, Gradient, ImageTile, Pattern, PatternKind};

#[test]
fn fill_uses_local_mask_at_preview_scale_and_after_a_move() {
    let mut project = Project::from_image("Ink", PixelBuffer::new(16, 8));
    let mut layer = Layer::new_fill("Solid", FillLayer::solid(16, 8, Rgba8::RED));
    let mut mask = PixelBuffer::new(16, 8);
    for y in 0..8 {
        for x in 0..8 {
            mask.set_pixel(x, y, Rgba8::new(255, 255, 255, 128));
        }
    }
    layer.mask = Some(mask.clone());
    project.document.add_layer(layer);
    let preview = project.effects.render_preview(&project.document, 8);
    for y in 0..4 {
        for x in 0..8 {
            assert_eq!(
                preview.get_pixel(x, y).unwrap().a,
                if x < 4 { 128 } else { 0 }
            );
        }
    }
    let fill = project.document.selected_layer_mut().unwrap();
    fill.transform.translation = vec2(4., 0.);
    fill.opacity = 0.5;
    fill.adjustments.invert = true;
    let moved = project.document.composite();
    assert_eq!(moved.get_pixel(1, 3).unwrap().a, 0);
    assert_eq!(moved.get_pixel(6, 3), Some(Rgba8::new(0, 255, 255, 64)));
    assert_eq!(moved.get_pixel(12, 3).unwrap().a, 0);
    assert_eq!(project.document.selected_layer().unwrap().mask, Some(mask));
}

#[test]
fn embedded_tile_survives_round_trip_and_edits_without_the_source_file() {
    let mut project = Project::from_image("Repeat", PixelBuffer::new(12, 6));
    let dir = tempfile::tempdir().unwrap();
    let tile_path = dir.path().join("tile.png");
    let mut tile = PixelBuffer::filled(2, 1, Rgba8::RED);
    tile.set_pixel(1, 0, Rgba8::new(0, 0, 255, 128));
    ImageCodec::save_png(&tile, &tile_path).unwrap();
    let mut fill = FillLayer::solid(12, 6, Rgba8::BLACK);
    fill.tile = Some(ImageTile::new(ImageCodec::load_image(&tile_path).unwrap()));
    std::fs::remove_file(tile_path).unwrap();
    project.document.add_layer(Layer::new_fill("Tile", fill));
    let path = dir.path().join("repeat.oxy");
    ProjectFile::save_project(&project, &path).unwrap();
    let mut opened = ProjectFile::load_project(&path).unwrap();
    assert_eq!(opened, project);
    let result = opened.document.composite();
    for x in 0..12 {
        assert_eq!(result.get_pixel(x, 5), tile.get_pixel(x % 2, 0));
    }
    let LayerKind::Fill(fill) = &mut opened.document.selected_layer_mut().unwrap().kind else {
        panic!()
    };
    let tile = fill.tile.as_mut().unwrap();
    tile.offset.x = 1.;
    let shifted = opened.document.composite();
    assert_eq!(shifted.get_pixel(1, 3), Some(Rgba8::RED));
    assert_eq!(shifted.get_pixel(0, 3), result.get_pixel(1, 3));
    ProjectFile::save_project(&opened, &path).unwrap();
    let reopened = ProjectFile::load_project(&path).unwrap();
    let png = dir.path().join("render.png");
    ImageCodec::save_png(&reopened.effects.render(&reopened.document), &png).unwrap();
    assert_eq!(ImageCodec::load_image(&png).unwrap(), shifted);
    assert!(ImageCodec::save_svg(&reopened, false, &dir.path().join("tile.svg")).is_err());
}

#[test]
fn gradient_and_pattern_keep_parameters_and_svg_rejects_unsupported_styles() {
    let mut project = Project::from_image("Gradient", PixelBuffer::new(30, 10));
    let mut fill = FillLayer::solid(30, 10, Rgba8::RED);
    fill.style.gradient = Some(Gradient {
        end: Rgba8::BLUE,
        handles: Some([vec2(0.25, 0.5), vec2(0.75, 0.5)]),
        ..Default::default()
    });
    project
        .document
        .add_layer(Layer::new_fill("Gradient", fill));
    let picture = project.document.composite();
    assert_eq!(picture.get_pixel(0, 3), Some(Rgba8::RED));
    assert_eq!(picture.get_pixel(29, 3), Some(Rgba8::BLUE));
    let dir = tempfile::tempdir().unwrap();
    let svg = dir.path().join("gradient.svg");
    ImageCodec::save_svg(&project, false, &svg).unwrap();
    let saved = std::fs::read_to_string(&svg).unwrap();
    assert!(saved.contains("<linearGradient"));
    let mut pattern = FillLayer::solid(30, 10, Rgba8::BLACK);
    pattern.style.pattern = Some(Pattern {
        kind: PatternKind::Checker,
        alternate: Rgba8::WHITE,
        spacing: 5.,
        angle: 0.,
    });
    project
        .document
        .add_layer(Layer::new_fill("Checker", pattern));
    let path = dir.path().join("styles.oxy");
    ProjectFile::save_project(&project, &path).unwrap();
    let opened = ProjectFile::load_project(path).unwrap();
    assert_eq!(opened, project);
    let pixels = opened.document.composite();
    assert_eq!(pixels.get_pixel(1, 2), Some(Rgba8::BLACK));
    assert_eq!(pixels.get_pixel(6, 2), Some(Rgba8::WHITE));
    assert!(ImageCodec::save_svg(&opened, false, &svg).is_err());
    assert_eq!(std::fs::read_to_string(&svg).unwrap(), saved);
}

#[test]
fn reject_invalid_fill_geometry_conflicting_styles_and_mismatched_masks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.oxy");
    let invalid = |fill, mask| {
        let mut p = Project::from_image("Test", PixelBuffer::new(3, 3));
        let mut l = Layer::new_fill("Fill", fill);
        l.mask = mask;
        p.document.add_layer(l);
        ProjectFile::save_project(&p, &path).unwrap();
        assert!(ProjectFile::load_project(&path).is_err());
    };
    invalid(FillLayer::solid(0, 3, Rgba8::RED), None);
    invalid(FillLayer::solid(u32::MAX, 1, Rgba8::RED), None);
    let mut fill = FillLayer::solid(3, 3, Rgba8::WHITE);
    invalid(fill.clone(), Some(PixelBuffer::new(1, 2)));
    let mut tile = ImageTile::new(PixelBuffer::new(3, 2));
    tile.scale = 0.;
    fill.tile = Some(tile);
    invalid(fill.clone(), None);
    fill.tile.as_mut().unwrap().scale = 1.;
    fill.style.gradient = Some(Gradient::default());
    invalid(fill, None);
}
