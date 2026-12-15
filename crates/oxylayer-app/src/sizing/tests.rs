use super::*;
use oxylayer_core::{PixelBuffer, Rgba8};
use oxylayer_io::{ImageCodec, Project, ProjectFile};

fn editor() -> OxyLayerApp {
    let mut app = OxyLayerApp::new(None);
    app.replace_project(
        Project::from_image("Card", PixelBuffer::filled(32, 20, Rgba8::BLUE)),
        None,
    );
    app
}

#[test]
fn linked_inputs_recompute_from_the_original_without_rounding_drift() {
    let app = editor();
    let mut s = Settings::new(SizeCommand::Image, &app.document);
    let original = s.pixels;
    s.set_axis(0, 7, original);
    assert_eq!(s.pixels, [7, 4]);
    s.set_axis(1, 10, original);
    assert_eq!(s.pixels, [16, 10]);
    s.linked = false;
    s.set_axis(1, 200, original);
    assert_eq!(s.pixels, [16, 200]);
}

#[test]
fn dpi_and_sampling_edits_track_history_even_without_layer_changes() {
    let mut app = editor();
    let old = app.snapshot();
    app.select_all();
    let mut s = Settings::new(SizeCommand::Image, &app.document);
    app.apply_size(&s).unwrap();
    assert!(!app.history.can_undo());
    s.dpi = 300.;
    app.apply_size(&s).unwrap();
    assert_eq!(app.document.layers, old.document.layers);
    assert!(app.has_unsaved_changes());
    assert!(app.select.pixels.is_some());
    app.travel_history(false);
    assert_eq!(app.snapshot(), old);
    assert!(!app.has_unsaved_changes());
    app.travel_history(true);
    assert!(app.has_unsaved_changes());
    assert_eq!(app.document.dpi, 300.);
    s.sampling = Sampling::Nearest;
    app.apply_size(&s).unwrap();
    app.travel_history(false);
    assert_eq!(app.document.sampling, Sampling::Bilinear);
    app.travel_history(true);
    assert_eq!(app.document.sampling, Sampling::Nearest);
}

#[test]
fn resize_and_reframe_are_separate_undo_steps_and_reopen_with_editable_sources() {
    let mut app = editor();
    app.document.layers[0].transform.rotation = 0.43;
    app.select_all();
    let original = app.snapshot();
    let mut image = Settings::new(SizeCommand::Image, &app.document);
    image.pixels = [80, 30];
    image.dpi = 240.;
    image.sampling = Sampling::Nearest;
    app.apply_size(&image).unwrap();
    assert!(app.select.pixels.is_none());
    let resized = app.snapshot();
    assert_ne!(resized.document.layers[0].transform.shear, 0.);
    let mut canvas = Settings::new(SizeCommand::Canvas, &app.document);
    canvas.pixels = [100, 60];
    canvas.anchor = [Anchor::End, Anchor::Center];
    app.apply_size(&canvas).unwrap();
    let framed = app.snapshot();
    assert_eq!(app.history.position(), 2);
    app.travel_history(false);
    assert_eq!(app.snapshot(), resized);
    app.travel_history(false);
    assert_eq!(app.snapshot(), original);
    app.travel_history(true);
    app.travel_history(true);
    assert_eq!(app.snapshot(), framed);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Card.oxy");
    ProjectFile::save_project(&app.snapshot(), &path).unwrap();
    let opened = ProjectFile::load_project(path).unwrap();
    assert_eq!(opened, framed);
    assert_eq!(
        opened.document.layers[0].kind,
        original.document.layers[0].kind
    );
    let export = dir.path().join("Card.png");
    app.export_image(&Default::default(), &export);
    let (png, _) = ImageCodec::open_image(&export).unwrap();
    assert_eq!(png.document.dpi, 240.);
    assert_eq!(
        png.document.layers[0].as_raster().unwrap(),
        &opened.effects.render(&opened.document)
    );
}

#[test]
fn quick_mask_is_protected_and_escape_dismisses_without_history() {
    let mut app = editor();
    app.start_quick(true);
    app.open_size(SizeCommand::Image);
    assert!(app.sizing.is_none());
    app.finish_quick(false);
    let ctx = egui::Context::default();
    let before = app.snapshot();
    app.open_size(SizeCommand::Canvas);
    app.sizing.as_mut().unwrap().pixels = [85, 71];
    ctx.run_ui(egui::RawInput::default(), |ui| app.size_dialog(ui.ctx()))
        .textures_delta
        .clear();
    let mut input = egui::RawInput::default();
    input.events.push(egui::Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    ctx.run_ui(input, |ui| app.size_dialog(ui.ctx()))
        .textures_delta
        .clear();
    assert!(app.sizing.is_none());
    assert_eq!(app.snapshot(), before);
    assert!(!app.history.can_undo());
}
