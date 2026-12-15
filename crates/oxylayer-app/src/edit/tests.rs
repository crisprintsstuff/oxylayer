use super::*;
use egui::{pos2, Context, Event, Pos2, RawInput, Rect, Sense};
use glam::vec2;
use oxylayer_core::Rgba8;
use oxylayer_io::{ImageCodec, Project, ProjectFile};

fn editor() -> OxyLayerApp {
    let mut app = OxyLayerApp::new(None);
    app.replace_project(
        Project::from_image("Paper", PixelBuffer::filled(96, 96, Rgba8::RED)),
        None,
    );
    app.zoom = 1.;
    app.select.pixels = Selection::from_outline(
        96,
        96,
        &[
            vec2(12., 20.),
            vec2(36., 20.),
            vec2(36., 32.),
            vec2(12., 32.),
        ],
    );
    app
}

#[test]
fn copy_merged_includes_the_stack_and_canvas_effects_without_touching_history() {
    let mut app = editor();
    let id = app.document.selected_layer_id;
    app.document.add_layer(Layer::new_raster(
        "Blue",
        PixelBuffer::filled(96, 96, Rgba8::BLUE),
    ));
    app.document.select_only(id);
    app.effects.color_adjustments.invert = true;
    let before = app.snapshot();
    let (clip, _) = app.prepare_copy(Copy).unwrap();
    assert_eq!(clip.origin, vec2(12., 20.));
    assert_eq!(clip.image, PixelBuffer::filled(24, 12, Rgba8::RED));
    let (merged, _) = app.prepare_copy(Merged).unwrap();
    assert_eq!(
        merged.image,
        PixelBuffer::filled(24, 12, Rgba8::rgb(255, 255, 0))
    );
    assert_eq!(app.snapshot(), before);
    assert!(!app.history.can_undo());
}

#[test]
fn cutting_is_atomic_and_locks_protect_the_source() {
    let mut app = editor();
    let before = app.snapshot();
    assert!(app
        .copy_pixels(Cut, |_, _| Err("Clipboard unavailable"))
        .is_err());
    assert_eq!(app.snapshot(), before);
    assert!(!app.history.can_undo());
    assert!(app.select.pixels.is_some());
    app.document.selected_layer_mut().unwrap().locked = true;
    assert!(app.prepare_copy(Cut).is_err());
    assert!(app.prepare_copy(Copy).is_ok());
    app.document.selected_layer_mut().unwrap().locked = false;
    app.document.selected_layer_mut().unwrap().lock_alpha = true;
    assert!(app.prepare_copy(Cut).is_err());
    assert!(app.prepare_copy(Copy).is_ok());
    app.document.selected_layer_mut().unwrap().lock_alpha = false;
    app.copy_pixels(Cut, |e, clip| {
        e.last = Some(clip);
        Ok(())
    })
    .unwrap();
    let pixels = app.document.composite();
    assert_eq!(pixels.get_pixel(12, 20).unwrap().a, 0);
    assert_eq!(pixels.get_pixel(11, 20), Some(Rgba8::RED));
    assert!(app.select.pixels.is_none());
    let image = app.edit.last.as_ref().unwrap().image.clone();
    app.paste_pixels(image, true);
    assert_eq!(app.document.composite(), before.document.composite());
    assert_eq!(
        app.document.selected_layer().unwrap().transform.translation,
        vec2(12., 20.)
    );
    assert_eq!(app.history.position(), 2);
    app.travel_history(false);
    app.travel_history(false);
    assert_eq!(app.snapshot(), before);
}

#[test]
fn paste_keeps_original_soft_colors_and_ignores_stale_clipboard_placement() {
    let mut app = editor();
    let image = PixelBuffer::filled(4, 2, Rgba8::new(123, 57, 22, 5));
    app.edit.last = Some(Clip {
        image: image.clone(),
        origin: vec2(4., 8.),
    });
    let event = egui::ColorImage::from_rgba_unmultiplied([4, 2], image.as_raw());
    app.paste_event(&event);
    let pasted = app.document.selected_layer().unwrap();
    assert_eq!(pasted.as_raster(), Some(&image));
    assert_eq!(pasted.transform.translation, vec2(46., 47.));
    app.paste_pixels(PixelBuffer::filled(4, 2, Rgba8::BLACK), true);
    let external = app.document.selected_layer().unwrap();
    assert_eq!(external.transform.translation, vec2(46., 47.));
    assert_eq!(
        external.as_raster().unwrap().get_pixel(0, 0),
        Some(Rgba8::BLACK)
    );
}

#[test]
fn duplicate_shortcut_lifts_selected_pixels_then_duplicates_the_layer() {
    let mut app = editor();
    let original = app.document.selected_layer().unwrap().clone();
    app.run_edit(Duplicate);
    let part = app.document.selected_layer().unwrap();
    assert_eq!(part.size(), Some(vec2(24., 12.)));
    assert_eq!(part.transform.translation, vec2(12., 20.));
    assert_eq!(app.document.layers[0], original);
    assert!(app.select.pixels.is_none());
    app.run_edit(Duplicate);
    assert_eq!(app.document.layer_count(), 3);
    assert_eq!(
        app.document.layers[1].as_raster(),
        app.document.layers[2].as_raster()
    );
}

fn frame(app: &mut OxyLayerApp, ctx: &Context, events: Vec<Event>) {
    let rect = Rect::from_min_size(Pos2::ZERO, egui::Vec2::splat(96.));
    ctx.run_ui(
        RawInput {
            screen_rect: Some(rect),
            events,
            ..Default::default()
        },
        |ui| {
            let response = ui.allocate_rect(rect, Sense::click_and_drag());
            app.move_pixels(&response, rect);
        },
    )
    .textures_delta
    .clear();
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    }
}

#[test]
fn move_preview_cancels_and_batched_release_round_trips_with_one_undo() {
    let mut app = editor();
    let ctx = Context::default();
    frame(&mut app, &ctx, vec![]);
    let before = app.snapshot();
    let a = pos2(21., 25.);
    let b = pos2(60., 74.);
    frame(
        &mut app,
        &ctx,
        vec![Event::PointerMoved(a), button(a, true)],
    );
    frame(&mut app, &ctx, vec![Event::PointerMoved(b)]);
    let mut preview = app.document.clone();
    assert!(app.preview_move(&mut preview));
    assert_eq!(preview.layer_count(), 2);
    assert_eq!(app.snapshot(), before);
    frame(
        &mut app,
        &ctx,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    frame(&mut app, &ctx, vec![button(b, false)]);
    assert!(!app.moving_pixels());
    assert!(app.select.pixels.is_some());
    assert!(!app.history.can_undo());
    frame(
        &mut app,
        &ctx,
        vec![
            Event::PointerMoved(a),
            button(a, true),
            Event::PointerMoved(b),
            button(b, false),
        ],
    );
    assert_eq!(app.history.position(), 1);
    assert_eq!(app.document.layer_count(), 2);
    assert_eq!(
        app.document.selected_layer().unwrap().transform.translation,
        vec2(51., 69.)
    );
    let expected = app.snapshot();
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("Moved.oxy");
    ProjectFile::save_project(&expected, &project).unwrap();
    let loaded = ProjectFile::load_project(project).unwrap();
    assert_eq!(expected, loaded);
    let png = dir.path().join("Moved.png");
    ImageCodec::save_png(&loaded.effects.render(&loaded.document), &png).unwrap();
    assert_eq!(ImageCodec::load_image(png).unwrap(), preview.composite());
    app.travel_history(false);
    assert_eq!(app.snapshot(), before);
    app.travel_history(true);
    assert_eq!(app.snapshot(), expected);
}
