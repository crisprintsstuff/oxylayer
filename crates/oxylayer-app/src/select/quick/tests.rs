use super::*;
use egui::{pos2, Context, Event, Modifiers, RawInput, Sense};
use oxylayer_io::Project;

fn editor() -> OxyLayerApp {
    let mut app = OxyLayerApp::new(None);
    app.replace_project(
        Project::from_image("Ink", PixelBuffer::filled(96, 96, Rgba8::RED)),
        None,
    );
    app.zoom = 1.;
    app.active_tool = ActiveTool::Brush;
    app.select.brush.size = 6.;
    app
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
            app.selection_canvas(&response, ui.painter(), rect);
        },
    )
    .textures_delta
    .clear();
}

fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers,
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

fn coverage(app: &OxyLayerApp) -> &Selection {
    &app.select.quick.as_ref().unwrap().coverage
}

#[test]
fn quick_mask_preserves_batched_turns_and_keeps_undo_local() {
    let mut app = editor();
    let ctx = Context::default();
    let before = app.snapshot();
    frame(&mut app, &ctx, vec![key(Key::Q)]);
    let start = pos2(10., 10.);
    let end = pos2(70., 70.);
    frame(
        &mut app,
        &ctx,
        vec![
            button(start, true, Modifiers::NONE),
            Event::PointerMoved(pos2(70., 10.)),
            button(end, false, Modifiers::NONE),
        ],
    );
    assert_eq!(coverage(&app).sample(Vec2::new(40., 10.)), 255);
    assert_eq!(coverage(&app).sample(Vec2::new(70., 40.)), 255);
    assert_eq!(coverage(&app).sample(Vec2::splat(40.)), 0);
    assert_eq!(app.quick_history(), Some((true, false)));
    let p = pos2(40., 10.);
    frame(
        &mut app,
        &ctx,
        vec![
            button(p, true, Modifiers::ALT),
            button(p, false, Modifiers::NONE),
        ],
    );
    assert_eq!(coverage(&app).sample(Vec2::new(40., 10.)), 0);
    assert!(!app.select.brush.subtract);
    app.run_edit(crate::edit::Command::Undo);
    assert_eq!(coverage(&app).sample(Vec2::new(40., 10.)), 255);
    app.travel_history(true);
    assert_eq!(coverage(&app).sample(Vec2::new(40., 10.)), 0);
    let edited = coverage(&app).clone();
    frame(&mut app, &ctx, vec![key(Key::Enter)]);
    assert!(!app.select.painting_selection());
    assert!(app.active_tool == ActiveTool::Brush);
    assert_eq!(app.select.pixels.as_ref().unwrap().alpha(), edited.alpha());
    assert_eq!(app.snapshot(), before);
    assert!(!app.history.can_undo());
}

#[test]
fn escape_discards_a_drag_then_restores_the_original_selection_and_mask() {
    let mut app = editor();
    let ctx = Context::default();
    let layer = app.document.selected_layer_mut().unwrap();
    layer.mask = Some(PixelBuffer::filled(96, 96, Rgba8::WHITE));
    app.select.editing = Some(layer.id);
    let before = app.snapshot();
    app.select.border = 5;
    app.select.feather = 2;
    app.select_all();
    let original = app.select.pixels.clone().unwrap();
    app.start_quick(false);
    let p = pos2(42., 42.);
    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, vec![button(p, true, Modifiers::NONE)]);
    assert_ne!(coverage(&app).alpha(), original.alpha());
    frame(&mut app, &ctx, vec![key(Key::Escape)]);
    assert_eq!(coverage(&app).alpha(), original.alpha());
    frame(&mut app, &ctx, vec![button(p, false, Modifiers::NONE)]);
    app.quick_key(Key::I, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_ne!(coverage(&app).alpha(), original.alpha());
    app.quick_key(Key::Escape, Modifiers::NONE);
    assert_eq!(
        app.select.pixels.as_ref().unwrap().alpha(),
        original.alpha()
    );
    assert_eq!((app.select.border, app.select.feather), (5, 2));
    assert_eq!(app.snapshot(), before);
    assert_eq!(app.select.editing, app.document.selected_layer_id);
    assert!(!app.history.can_undo());
}

#[test]
fn applying_brush_edits_bakes_the_visible_edge_once_and_ignores_panel_presses() {
    let mut app = editor();
    let ctx = Context::default();
    app.select.border = 6;
    app.select.feather = 3;
    app.load_transparency(app.document.selected_layer_id.unwrap());
    let original = app.select.pixels.clone().unwrap();
    app.start_quick(true);
    app.paint_exclusions[0] = Rect::from_min_max(Pos2::ZERO, pos2(30., 30.));
    let end = pos2(65., 65.);
    frame(
        &mut app,
        &ctx,
        vec![
            button(pos2(20., 20.), true, Modifiers::NONE),
            button(end, false, Modifiers::NONE),
        ],
    );
    assert_eq!(app.quick_history(), Some((false, false)));
    frame(
        &mut app,
        &ctx,
        vec![
            button(end, true, Modifiers::NONE),
            button(end, false, Modifiers::NONE),
        ],
    );
    let painted = coverage(&app).clone();
    assert_ne!(painted.alpha(), original.alpha());
    app.quick_key(Key::Q, Modifiers::NONE);
    assert_eq!((app.select.border, app.select.feather), (0, 0));
    app.select.refine();
    assert_eq!(app.select.pixels.unwrap().alpha(), painted.alpha());
}

#[test]
fn inverting_a_border_selects_both_sides_of_it() {
    let mut app = editor();
    app.select.border = 4;
    app.select.feather = 2;
    app.select_all();
    let mut inverse = app.select.pixels.clone().unwrap();
    inverse.invert();
    app.select.invert();
    assert_eq!(app.select.pixels.unwrap().alpha(), inverse.alpha());
}

#[test]
fn session_survives_switching_tabs_and_exhausting_local_history() {
    let mut app = editor();
    app.choose_tool(ActiveTool::Eraser);
    app.start_quick(true);
    app.select.quick.as_mut().unwrap().history = oxylayer_core::HistoryManager::new(1);
    app.quick_key(Key::A, Modifiers::COMMAND);
    app.quick_key(Key::D, Modifiers::COMMAND);
    app.open_tab(Project::from_image("Other", PixelBuffer::new(8, 8)), None);
    assert!(!app.select.painting_selection());
    app.close_tab();
    app.quick_undo(false);
    assert_eq!(app.quick_history(), Some((false, true)));
    app.finish_quick(true);
    assert!(app.active_tool == ActiveTool::Eraser);
    assert!(app.brush_settings.is_eraser);
    assert!(app.select.pixels.unwrap().alpha().iter().all(|&a| a == 255));
    assert!(!app.history.can_undo());
}
