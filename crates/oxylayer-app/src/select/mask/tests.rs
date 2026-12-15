use super::*;
use egui::{pos2, Context, Event, Modifiers, RawInput, Sense};
use glam::vec2;
use oxylayer_io::Project;

fn editor() -> OxyLayerApp {
    let mut app = OxyLayerApp::new(None);
    app.replace_project(
        Project::from_image("Paper", PixelBuffer::filled(32, 32, Rgba8::RED)),
        None,
    );
    let layer = app.document.selected_layer_mut().unwrap();
    layer.mask = Some(PixelBuffer::filled(32, 32, Rgba8::WHITE));
    let id = layer.id;
    app.zoom = 1.;
    app.open_mask(id);
    app
}

#[test]
fn viewing_is_transient_and_disabling_and_applying_are_undoable() {
    let mut app = editor();
    let layer = app.document.selected_layer_mut().unwrap();
    layer.mask_settings.density = 50;
    layer.offset_mask(vec2(4., 0.));
    let id = layer.id;
    let before = app.snapshot();
    app.toggle_mask_view(id);
    assert_eq!(app.snapshot(), before);
    assert!(!app.history.can_undo());
    app.toggle_mask(id);
    app.bake_mask();
    assert!(
        app.document
            .selected_layer()
            .unwrap()
            .mask_settings
            .disabled
    );
    app.travel_history(false);
    assert_eq!(app.snapshot(), before);
    app.bake_mask();
    assert_eq!(app.select.mask_view, None);
    assert!(app.document.selected_layer().unwrap().mask.is_none());
    assert_eq!(app.document.composite(), before.document.composite());
    app.travel_history(false);
    assert_eq!(app.snapshot(), before);
    app.travel_history(true);
    assert!(app.document.selected_layer().unwrap().mask.is_none());
}

#[test]
fn transfer_fits_target_and_respects_locks_and_existing_masks() {
    let mut app = editor();
    let layer = app.document.selected_layer_mut().unwrap();
    layer.mask_settings.feather = 2;
    let id = layer.id;
    let dest = app
        .document
        .add_layer(Layer::new_raster("Copy", PixelBuffer::new(8, 16)));
    app.open_mask(id);
    app.document.find_layer_mut(dest).unwrap().locked = true;
    app.transfer_mask(dest, true);
    assert!(!app.history.can_undo());
    app.document.find_layer_mut(dest).unwrap().locked = false;
    let before = app.snapshot();
    app.transfer_mask(dest, false);
    let copy = app.document.selected_layer().unwrap();
    assert_eq!(copy.id, dest);
    assert_eq!(copy.mask_settings.feather, 2);
    assert_eq!(copy.mask, Some(PixelBuffer::filled(8, 16, Rgba8::WHITE)));
    let duplicated = app.snapshot();
    app.transfer_mask(id, true);
    assert_eq!(app.snapshot(), duplicated);
    app.travel_history(false);
    assert_eq!(app.snapshot(), before);
    app.transfer_mask(dest, true);
    let src = app.document.find_layer(id).unwrap();
    assert!(src.mask.is_none());
    assert!(src.mask_settings.is_default());
    app.travel_history(false);
    assert_eq!(app.snapshot(), before);
}

#[test]
fn eraser_uses_detached_mask_coordinates() {
    let mut app = editor();
    let layer = app.document.selected_layer_mut().unwrap();
    layer.offset_mask(vec2(6., 0.));
    assert!(layer.set_mask_linked(false));
    layer.transform.translation.x = 10.;
    app.choose_tool(ActiveTool::Eraser);
    app.brush_settings.size = 4.;
    app.paint_at(vec2(14., 12.));
    let layer = app.document.selected_layer().unwrap();
    let mask = layer.mask.as_ref().unwrap();
    assert!(mask.get_pixel(8, 12).unwrap().a < 255);
    assert_eq!(mask.get_pixel(14, 12), Some(Rgba8::WHITE));
    assert_eq!(
        layer.as_raster().unwrap().get_pixel(4, 12),
        Some(Rgba8::RED)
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
            app.editor_shortcuts(ctx);
            let response = ui.allocate_rect(rect, Sense::click_and_drag());
            app.move_mask_canvas(&response, rect);
        },
    )
    .textures_delta
    .clear();
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn drag_previews_then_commits_once_or_cancels() {
    let mut app = editor();
    let ctx = Context::default();
    app.zoom = 2.;
    let before = app.snapshot();
    frame(&mut app, &ctx, vec![]);
    let start = pos2(16., 16.);
    let end = pos2(32., 24.);
    for cancel in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        frame(&mut app, &ctx, vec![Event::PointerMoved(end)]);
        let mut view = app.document.clone();
        assert!(app.preview_mask_drag(&mut view));
        assert_eq!(
            view.selected_layer()
                .unwrap()
                .mask_matrix()
                .unwrap()
                .translation,
            vec2(8., 4.)
        );
        assert_eq!(app.snapshot(), before);
        if cancel {
            frame(&mut app, &ctx, vec![key(Key::Escape)]);
        }
        frame(&mut app, &ctx, vec![button(end, false)]);
        if cancel {
            assert!(!app.history.can_undo());
        } else {
            assert_eq!(app.document, view);
            app.travel_history(false);
        }
        assert_eq!(app.snapshot(), before);
    }
    frame(&mut app, &ctx, vec![key(Key::ArrowLeft)]);
    assert_eq!(
        app.document
            .selected_layer()
            .unwrap()
            .mask_matrix()
            .unwrap()
            .translation,
        -Vec2::X
    );
}
