use super::*;
use crate::ActiveTool;
use egui::{vec2, Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Sense};
use oxylayer_core::{PixelBuffer, Rgba8};
use oxylayer_io::Project;

fn viewport() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1100., 600.))
}
fn editor() -> (Context, OxyLayerApp) {
    let mut app = OxyLayerApp::new(None);
    app.replace_project(
        Project::from_image("Rotated", PixelBuffer::new(96, 64)),
        None,
    );
    app.choose_tool(ActiveTool::Brush);
    app.brush_settings.size = 3.;
    app.brush_settings.color = Rgba8::BLUE;
    app.apply_canvas_view(viewport(), 1.);
    app.canvas_zoom = CanvasZoom::Manual;
    app.zoom = 3.;
    let ctx = Context::default();
    frame(&ctx, &mut app, vec![]);
    (ctx, app)
}

fn view(app: &OxyLayerApp) -> Projection {
    app.projection(Rect::from_center_size(
        app.layout.viewport(viewport()).center() + app.pan,
        vec2(96., 64.) * app.zoom,
    ))
}

fn frame(ctx: &Context, app: &mut OxyLayerApp, events: Vec<Event>) {
    ctx.run_ui(
        RawInput {
            screen_rect: Some(viewport()),
            events,
            ..Default::default()
        },
        |ui| {
            if !app.layout.busy() {
                app.editor_shortcuts(ctx);
            }
            let response = ui.allocate_rect(viewport(), Sense::click_and_drag());
            let area = app.layout.viewport(viewport());
            app.apply_canvas_view(area, 1.);
            if !app.layout.busy() && app.navigate(&response, area) {
                return;
            }
            let projection = view(app);
            if app.layout_input(&response, area, projection) {
                return;
            }
            let canvas = projection.rect;
            app.move_mask_canvas(&response, canvas);
            app.paint_canvas(&response, canvas);
            app.fill_canvas(&response, canvas);
            app.selection_canvas(&response, ui.painter(), canvas);
            if app.active_tool == ActiveTool::Crop {
                app.crop_canvas(&response, ui.painter(), canvas);
            }
            app.arrange_canvas(&response, ui.painter(), canvas);
            app.paint_cursor(&response, ui.painter(), canvas);
        },
    )
    .textures_delta
    .clear();
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}
fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}
fn drag(ctx: &Context, app: &mut OxyLayerApp, a: Pos2, b: Pos2) {
    frame(ctx, app, vec![Event::PointerMoved(a), button(a, true)]);
    frame(ctx, app, vec![Event::PointerMoved(b)]);
    frame(ctx, app, vec![button(b, false)]);
}

#[test]
fn fit_includes_all_rotated_corners_and_preserves_round_trips() {
    let (_, mut app) = editor();
    app.replace_project(
        Project::from_image("Wide", PixelBuffer::new(720, 390)),
        None,
    );
    for angle in [0., 28., -47., 90., -180.] {
        app.navigation.angle = angle;
        app.apply_canvas_view(viewport(), 1.5);
        let proj = app.projection(Rect::from_center_size(
            viewport().center() + app.pan,
            vec2(720., 390.) * app.zoom,
        ));
        for p in proj.corners(proj.rect) {
            assert!(app.canvas_area(viewport()).expand(0.001).contains(p));
        }
        let p = glam::vec2(21.3, 70.4);
        assert!(proj.world(proj.screen(p)).distance(p) < 0.001);
        let delta = glam::vec2(125., -5.);
        assert!(
            proj.delta(proj.screen(p + delta) - proj.screen(p))
                .distance(delta)
                < 0.001
        );
    }
}

#[test]
fn navigation_captures_even_batched_drags_and_does_not_touch_history() {
    let (ctx, mut app) = editor();
    let before = app.snapshot();
    let center = view(&app).rect.center();
    let a = center + vec2(60., 0.);
    let b = center + vec2(0., 60.);
    frame(
        &ctx,
        &mut app,
        vec![
            key(Key::R, true),
            Event::PointerMoved(a),
            button(a, true),
            Event::PointerMoved(b),
            button(b, false),
            key(Key::R, false),
        ],
    );
    assert_eq!(app.navigation.angle, 90.);
    let pan = app.pan;
    frame(
        &ctx,
        &mut app,
        vec![
            key(Key::Space, true),
            Event::PointerMoved(a),
            button(a, true),
        ],
    );
    frame(
        &ctx,
        &mut app,
        vec![key(Key::Space, false), Event::PointerMoved(b)],
    );
    frame(&ctx, &mut app, vec![button(b, false)]);
    assert_eq!(app.pan, pan + (b - a));
    let pivot = view(&app).world(center);
    app.run_view_command(ViewCommand::ResetRotation);
    assert!(view(&app).world(center).distance(pivot) < 0.001);
    assert_eq!(app.navigation.angle, 0.);
    assert_eq!(app.active_tool, ActiveTool::Brush);
    assert_eq!(app.snapshot(), before);
    assert!(!app.has_unsaved_changes() && !app.history.can_undo());
}

#[test]
fn escape_restores_the_view_and_swallows_the_release() {
    let (ctx, mut app) = editor();
    let center = view(&app).rect.center();
    let a = center + vec2(60., 0.);
    let b = center + vec2(0., 60.);
    frame(
        &ctx,
        &mut app,
        vec![key(Key::R, true), Event::PointerMoved(a), button(a, true)],
    );
    frame(&ctx, &mut app, vec![Event::PointerMoved(b)]);
    assert_eq!(app.navigation.angle, 90.);
    frame(
        &ctx,
        &mut app,
        vec![key(Key::Escape, true), key(Key::R, false)],
    );
    frame(&ctx, &mut app, vec![button(b, false)]);
    assert_eq!(app.navigation.angle, 0.);
    assert!(!app.navigating());
    assert!(!app.history.can_undo());
}

#[test]
fn wheel_preserves_the_pixel_under_the_pointer_and_ignores_panels() {
    let (ctx, mut app) = editor();
    app.navigation.angle = 32.;
    let p = view(&app).rect.center() + vec2(40., 25.);
    let before = view(&app).world(p);
    let wheel = Event::MouseWheel {
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0., 3.),
        modifiers: Modifiers::NONE,
    };
    frame(&ctx, &mut app, vec![Event::PointerMoved(p), wheel.clone()]);
    let zoom = app.zoom;
    assert!(zoom > 3.);
    assert!(view(&app).world(p).distance(before) < 0.001);
    app.paint_exclusions[1] = Rect::from_center_size(p, Vec2::splat(32.));
    frame(&ctx, &mut app, vec![wheel]);
    assert_eq!(app.zoom, zoom);
    assert!(!app.history.can_undo());
}

#[test]
fn rotated_paint_ignores_empty_corners_and_samples_the_same_pixel() {
    let (ctx, mut app) = editor();
    app.navigation.angle = 41.;
    let v = view(&app);
    let outside = v.rect.min + vec2(1., 1.);
    assert!(!v.contains(outside));
    frame(
        &ctx,
        &mut app,
        vec![
            Event::PointerMoved(outside),
            button(outside, true),
            button(outside, false),
        ],
    );
    assert!(!app.history.can_undo());
    let p = v.screen(glam::vec2(12.5, 18.5));
    frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(p), button(p, true), button(p, false)],
    );
    let image = app.document.composite();
    assert_eq!(image.get_pixel(12, 18), Some(Rgba8::BLUE));
    app.rendered = Some(image);
    app.choose_tool(ActiveTool::Eyedropper);
    app.brush_settings.color = Rgba8::RED;
    frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(p), button(p, true), button(p, false)],
    );
    assert_eq!(app.brush_settings.color, Rgba8::BLUE);
    assert_eq!(app.history.position(), 1);
}

#[test]
fn mask_drag_and_gradient_stay_in_document_coordinates() {
    let (ctx, mut app) = editor();
    app.navigation.angle = 90.;
    let layer = app.document.selected_layer_mut().unwrap();
    layer.mask = Some(PixelBuffer::filled(96, 64, Rgba8::WHITE));
    let id = layer.id;
    app.open_mask(id);
    let v = view(&app);
    let p = v.screen(glam::vec2(20.5, 12.5));
    drag(&ctx, &mut app, p, p + vec2(0., 24.));
    assert_eq!(
        app.document.layers[0].mask_matrix().unwrap().translation,
        glam::vec2(8., 0.)
    );
    app.choose_tool(ActiveTool::Gradient);
    drag(&ctx, &mut app, p, p + vec2(0., 60.));
    let mask = app.document.layers[0].mask.as_ref().unwrap();
    assert_eq!(mask.get_pixel(12, 12).unwrap().a, 255);
    assert!(mask.get_pixel(22, 12).unwrap().a.abs_diff(128) <= 1);
    assert_eq!(mask.get_pixel(32, 12).unwrap().a, 0);
}

#[test]
fn rotated_crop_changes_only_the_requested_document_bounds() {
    let (ctx, mut app) = editor();
    app.navigation.angle = -32.;
    app.choose_tool(ActiveTool::Crop);
    let v = view(&app);
    let before = app.snapshot();
    drag(
        &ctx,
        &mut app,
        v.screen(glam::vec2(10., 12.)),
        v.screen(glam::vec2(65., 36.)),
    );
    assert!(!app.history.can_undo());
    app.apply_crop();
    assert_eq!((app.document.width, app.document.height), (55, 24));
    assert_eq!(
        app.document.layers[0].transform.translation,
        glam::vec2(-10., -12.)
    );
    app.travel_history(false);
    assert_eq!(app.snapshot(), before);
    assert_eq!(app.navigation.angle, -32.);
}

#[test]
fn fit_canvas_respects_side_panels_and_actual_size_respects_dpi() {
    let mut app = OxyLayerApp::new(None);
    let workspace = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(940.0, 600.0));
    app.run_view_command(ViewCommand::FitCanvas);
    app.apply_canvas_view(workspace, 2.0);
    let canvas =
        Rect::from_center_size(workspace.center() + app.pan, Vec2::splat(900.0 * app.zoom));
    assert!(canvas.left() >= 316.0);
    assert!(canvas.right() <= 548.0);

    app.run_view_command(ViewCommand::ActualSize);
    app.apply_canvas_view(workspace, 2.0);
    assert_eq!(app.zoom, 0.5);
}

#[test]
fn trackpad_pans_pinches_and_rotates_without_changing_exports() {
    let (ctx, mut app) = editor();
    let mut original = PixelBuffer::filled(96, 64, Rgba8::RED);
    original.set_pixel(8, 6, Rgba8::BLUE);
    app.replace_project(Project::from_image("Orientation", original.clone()), None);
    let p = app.canvas_area(viewport()).center();
    let start = app.canvas_area(viewport()).center() - viewport().center();
    let pan = vec2(21., -11.);
    frame(
        &ctx,
        &mut app,
        vec![
            Event::PointerMoved(p),
            Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Trackpad,
                unit: egui::MouseWheelUnit::Point,
                delta: pan,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert_eq!(app.pan, start + pan);
    assert_eq!(app.zoom, 1.);
    frame(
        &ctx,
        &mut app,
        vec![Event::Zoom(2.), Event::Rotate(std::f32::consts::FRAC_PI_2)],
    );
    assert_eq!(app.zoom, 2.);
    assert_eq!(app.navigation.angle, 90.);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("upright.png");
    app.export_image(&Default::default(), &path);
    assert_eq!(oxylayer_io::ImageCodec::load_image(path).unwrap(), original);
    assert!(!app.has_unsaved_changes() && !app.history.can_undo());
}

#[test]
fn quick_mask_paints_at_the_rotated_cursor() {
    let (ctx, mut app) = editor();
    app.navigation.angle = -68.;
    app.start_quick(true);
    let p = view(&app).screen(glam::vec2(11.5, 10.5));
    frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(p), button(p, true), button(p, false)],
    );
    app.finish_quick(true);
    let s = app.select.pixels.as_ref().unwrap();
    assert_eq!(s.sample(glam::vec2(11.5, 10.5)), 255);
    assert_eq!(s.sample(glam::vec2(80., 52.)), 0);
    assert!(!app.history.can_undo());
}

#[test]
fn ruler_drags_capture_brush_input_and_respect_rotation() {
    use oxylayer_core::Guide;
    let (ctx, mut app) = editor();
    let old = app.snapshot();
    app.run_view_command(ViewCommand::Rulers);
    app.run_view_command(ViewCommand::Guides);
    assert!(!app.has_unsaved_changes());
    let p = view(&app).screen(glam::vec2(16., 25.));
    drag(&ctx, &mut app, egui::pos2(p.x, 10.), p);
    assert_eq!(
        app.document.guides,
        vec![Guide {
            vertical: false,
            position: 25.
        }]
    );
    assert!(app.layout.options.guides);
    app.navigation.angle = 90.;
    let p = view(&app).screen(glam::vec2(20., 25.));
    let start = egui::pos2(p.x, 10.);
    frame(
        &ctx,
        &mut app,
        vec![
            Event::PointerMoved(start),
            button(start, true),
            Event::PointerMoved(p),
            button(p, false),
        ],
    );
    assert_eq!(
        app.document.guides[1],
        Guide {
            vertical: true,
            position: 20.
        }
    );
    assert_eq!(app.document.layers, old.document.layers);
    assert_eq!(app.history.position(), 2);
    app.travel_history(false);
    app.travel_history(false);
    assert_eq!(app.snapshot(), old);
    assert!(!app.has_unsaved_changes());
    app.travel_history(true);
    assert!(app.has_unsaved_changes());
    assert_eq!(app.navigation.angle, 90.);
}

#[test]
fn arrange_moves_cancels_and_removes_guides_without_transforming_layers() {
    let (ctx, mut app) = editor();
    app.run_view_command(ViewCommand::Rulers);
    app.choose_tool(ActiveTool::Arrange);
    app.navigation.angle = -31.;
    let v = view(&app);
    let a = v.screen(glam::vec2(18., 21.));
    let b = v.screen(glam::vec2(48., 21.));
    let ruler = egui::pos2(12., a.y);
    drag(&ctx, &mut app, ruler, a);
    let before = app.snapshot();
    assert_eq!(app.document.guides[0].position, 18.);
    frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(a), button(a, true)],
    );
    frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(b), key(Key::Escape, true)],
    );
    frame(
        &ctx,
        &mut app,
        vec![key(Key::Escape, false), button(b, false)],
    );
    assert_eq!(app.snapshot(), before);
    assert_eq!(app.history.position(), 1);
    drag(&ctx, &mut app, a, b);
    assert_eq!(app.document.guides[0].position, 48.);
    assert_eq!(app.document.layers, before.document.layers);
    drag(&ctx, &mut app, b, ruler);
    assert!(app.document.guides.is_empty());
    assert_eq!(app.history.position(), 3);
    app.travel_history(false);
    assert_eq!(app.document.guides[0].position, 48.);
}

#[test]
fn locked_rulers_cannot_paint_and_brush_strokes_can_cross_guides() {
    let (ctx, mut app) = editor();
    app.run_view_command(ViewCommand::Rulers);
    app.layout.options.locked = true;
    let p = view(&app).screen(glam::vec2(24., 16.));
    let a = egui::pos2(10., p.y);
    drag(&ctx, &mut app, a, p);
    assert!(!app.history.can_undo());
    app.layout.options.locked = false;
    drag(&ctx, &mut app, a, p);
    drag(&ctx, &mut app, p, p + vec2(15., 0.));
    assert_eq!(app.document.guides[0].position, 24.);
    assert_eq!(
        app.document.composite().get_pixel(25, 16),
        Some(Rgba8::BLUE)
    );
    assert_eq!(app.history.position(), 2);
}

#[test]
fn layout_shortcuts_toggle_once_and_overlays_stay_out_of_exports() {
    let (ctx, mut app) = editor();
    for k in [Key::R, Key::Quote, Key::Semicolon] {
        let event = |pressed| Event::Key {
            key: k,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        frame(&ctx, &mut app, vec![event(true), event(true), event(false)]);
    }
    let options = app.layout.options;
    assert!(options.rulers && options.grid && !options.guides);
    assert!(!app.has_unsaved_changes());
    let p = view(&app).screen(glam::vec2(24., 16.));
    drag(&ctx, &mut app, p, p + vec2(28., 0.));
    let artwork = app.document.composite();
    drag(&ctx, &mut app, egui::pos2(10., p.y), p);
    assert_eq!(app.document.guides[0].position, 25.);
    assert!(app.layout.options.guides);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.png");
    app.export_image(&Default::default(), &path);
    assert_eq!(oxylayer_io::ImageCodec::load_image(&path).unwrap(), artwork);
    app.open_tab(Project::from_image("New", PixelBuffer::new(96, 64)), None);
    assert!(app.document.guides.is_empty());
    assert!(app.layout.options.grid);
    assert!(!app.has_unsaved_changes());
}

#[test]
fn rotated_arrange_spaces_a_selection_as_one_frame_and_undoes_once() {
    use oxylayer_core::Layer;
    let (ctx, mut app) = editor();
    let mut project = app.snapshot();
    let mut add = |x, y| {
        let mut layer = Layer::new_raster("Tile", PixelBuffer::filled(10, 12, Rgba8::BLUE));
        layer.transform.translation = glam::vec2(x, y);
        project.document.add_layer(layer)
    };
    add(4., 24.);
    add(72., 24.);
    let pair = [add(22., 15.), add(32., 15.)];
    project.document.select_layers(pair);
    app.replace_project(project.clone(), None);
    app.canvas_zoom = CanvasZoom::Manual;
    app.zoom = 3.;
    app.navigation.angle = 30.;
    let projection = view(&app);
    let start = projection.screen(glam::vec2(26., 21.));
    let end = projection.screen(glam::vec2(38., 30.25));
    drag(&ctx, &mut app, start, end);
    // The two selected tiles fill X 33..53, with 19 px on each side.
    for (id, x) in pair.into_iter().zip([33., 43.]) {
        let t = app.document.find_layer(id).unwrap().transform;
        assert!(t.translation.abs_diff_eq(glam::vec2(x, 24.), 0.001));
    }
    assert!(app.gesture.is_none());
    assert_eq!(app.history.position(), 1);
    app.travel_history(false);
    assert_eq!(app.snapshot(), project);

    // With snapping off the same drag keeps its fractional displacement.
    app.snapping = false;
    drag(&ctx, &mut app, start, end);
    let t = app.document.find_layer(pair[0]).unwrap().transform;
    assert!(t.translation.abs_diff_eq(glam::vec2(34., 24.25), 0.001));
}

#[test]
fn rotated_view_pivot_drag_is_undoable_and_does_not_move_pixels() {
    let (ctx, mut app) = editor();
    let original = PixelBuffer::filled(96, 64, Rgba8::RED);
    let before = Project::from_image("Pivot", original.clone());
    app.replace_project(before.clone(), None);
    app.navigation.angle = 33.;
    app.canvas_zoom = CanvasZoom::Manual;
    app.zoom = 3.;
    frame(&ctx, &mut app, vec![]);
    app.transforms.edit_pivot = true;
    let v = view(&app);
    let center = v.screen(glam::vec2(48., 32.));
    let end = v.screen(glam::vec2(24., 48.));
    drag(&ctx, &mut app, center, end);
    let layer = app.document.selected_layer().unwrap();
    assert!(layer
        .transform
        .pivot
        .abs_diff_eq(glam::vec2(0.25, 0.75), 0.0001));
    assert_eq!(app.history.position(), 1);
    assert_eq!(app.document.composite(), original);
    let changed = app.snapshot();
    frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(end), button(end, true)],
    );
    frame(&ctx, &mut app, vec![Event::PointerMoved(center)]);
    frame(&ctx, &mut app, vec![key(Key::Escape, true)]);
    frame(
        &ctx,
        &mut app,
        vec![button(center, false), key(Key::Escape, false)],
    );
    assert_eq!(app.snapshot(), changed);
    assert_eq!(app.history.position(), 1);
    app.travel_history(false);
    assert_eq!(app.snapshot(), before);
    app.travel_history(true);
    assert_eq!(app.snapshot(), changed);
}
