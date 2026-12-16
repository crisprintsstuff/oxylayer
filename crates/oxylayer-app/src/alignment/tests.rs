use super::*;
use glam::{vec2, Vec2};
use oxylayer_core::{Layer, LayerKind, PixelBuffer, Rgba8};
use oxylayer_io::Project;

fn tile(x: f32, y: f32, w: u32, h: u32) -> Layer {
    let mut layer = Layer::new_raster("Tile", PixelBuffer::filled(w, h, Rgba8::BLUE));
    layer.transform.translation = vec2(x, y);
    layer
}

fn editor(layers: Vec<Layer>) -> OxyLayerApp {
    let mut document = Document::empty("Layout", 300, 240);
    document.select_layers(layers.iter().map(|l| l.id).rev());
    document.layers = layers;
    let mut app = OxyLayerApp::new(None);
    app.replace_project(
        Project {
            document,
            effects: Default::default(),
        },
        None,
    );
    app
}

fn row() -> OxyLayerApp {
    // Neither paint order nor selection order matches spatial order.
    editor(vec![
        tile(75., 90., 30, 10),
        tile(190., 115., 40, 20),
        tile(20., 10., 20, 40),
    ])
}

fn edges(app: &OxyLayerApp, index: usize) -> [Vec2; 3] {
    let layer = &app.document.layers[index];
    bounds(layer.transform, layer.size().unwrap())
}

#[test]
fn equal_gaps_and_centers_have_distinct_results_and_one_undo_step() {
    let mut app = row();
    let original = app.snapshot();
    app.place_selection(Reference::Selection, 0, Action::EqualGaps);
    assert_eq!(edges(&app, 0)[0], vec2(100., 90.));
    assert_eq!(app.document.layers[1..], original.document.layers[1..]);
    assert_eq!(app.history.position(), 1);
    let spaced = app.snapshot();
    app.place_selection(Reference::Selection, 0, Action::EqualGaps);
    assert_eq!(app.history.position(), 1);
    app.travel_history(false);
    assert_eq!(app.snapshot(), original);
    assert!(!app.has_unsaved_changes());
    app.travel_history(true);
    assert_eq!(app.snapshot(), spaced);
    app.place_selection(Reference::Selection, 0, Action::Centers);
    assert_eq!(edges(&app, 0)[1].x, 120.);
    assert_eq!(app.document.layers[1..], original.document.layers[1..]);
}

#[test]
fn fixed_middle_layer_stays_put_across_alignment_distribution_and_exact_spacing() {
    let mut app = row();
    app.document.layers[0].locked = true;
    let fixed = app.document.layers[0].clone();
    let key = Reference::Key(fixed.id);
    app.place_selection(key, 1, Action::Align(1));
    for i in 0..3 {
        assert_eq!(edges(&app, i)[1].y, 95.);
    }
    for action in [
        Action::EqualGaps,
        Action::Centers,
        Action::Gap(12.75),
        Action::Gap(0.),
    ] {
        app.place_selection(key, 0, action);
        let [a, b, c] = [2, 0, 1].map(|i| edges(&app, i));
        let left = b[0].x - a[2].x;
        let right = c[0].x - b[2].x;
        match action {
            Action::EqualGaps => assert_eq!(left, right),
            Action::Centers => assert_eq!(b[1].x - a[1].x, c[1].x - b[1].x),
            Action::Gap(px) => assert_eq!((left, right), (px, px)),
            _ => unreachable!(),
        }
        assert_eq!(app.document.layers[0], fixed);
    }
}

#[test]
fn two_layers_can_use_exact_gaps_and_canvas_distribution() {
    let mut app = editor(vec![tile(10., 80., 20, 40), tile(20., 15., 30, 10)]);
    app.place_selection(Reference::Selection, 1, Action::Gap(6.25));
    assert_eq!(edges(&app, 0)[0], vec2(10., 31.25));
    assert_eq!(edges(&app, 1)[0].y, 15.);
    app.place_selection(Reference::Canvas, 1, Action::Gap(10.));
    assert_eq!(edges(&app, 1)[0].y, 90.);
    assert_eq!(edges(&app, 0)[2].y, 150.);
    app.place_selection(Reference::Canvas, 1, Action::EqualGaps);
    assert_eq!(edges(&app, 1)[0].y, 0.);
    assert_eq!(edges(&app, 0)[2].y, 240.);
    app.place_selection(Reference::Canvas, 0, Action::Align(2));
    assert_eq!(edges(&app, 0)[2].x, 300.);
    assert_eq!(edges(&app, 1)[2].x, 300.);
}

#[test]
fn align_transformed_bounds_without_changing_the_local_basis_or_pivot() {
    let mut app = row();
    let t = &mut app.document.layers[0].transform;
    t.rotation = 0.7;
    t.scale = vec2(-2., 1.5);
    t.shear = 0.45;
    t.pivot = vec2(0., 0.2);
    let old = *t;
    for (axis, edge) in [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)] {
        let reference = Reference::Key(app.document.layers[1].id);
        app.place_selection(reference, axis, Action::Align(edge));
        let target = edges(&app, 1)[edge][axis];
        assert!((edges(&app, 0)[edge][axis] - target).abs() < 0.0001);
        assert!((edges(&app, 2)[edge][axis] - target).abs() < 0.0001);
        let mut updated = app.document.layers[0].transform;
        updated.translation = old.translation;
        assert_eq!(updated, old);
    }
}

#[test]
fn group_moves_as_one_including_hidden_members_and_linked_masks() {
    let mut a = tile(10., 30., 20, 20);
    a.mask = Some(PixelBuffer::new(20, 20));
    a.set_mask_linked(false);
    let mut b = tile(45., 10., 10, 30);
    b.visible = false;
    let mut group = Layer::new_group("Pair");
    group.kind = LayerKind::Group(vec![a.id, b.id]);
    group.mask = Some(PixelBuffer::new(300, 240));
    let key = tile(100., 90., 10, 10);
    let ids = [key.id, group.id];
    let mut app = editor(vec![a, b, group, key]);
    app.document.select_layers(ids);
    let before = app.snapshot();
    app.place_selection(Reference::Key(ids[0]), 0, Action::Gap(5.));
    for i in 0..3 {
        let old = &before.document.layers[i];
        let new = &app.document.layers[i];
        assert_eq!(
            old.transform.translation + vec2(40., 0.),
            new.transform.translation
        );
        assert_eq!(old.kind, new.kind);
        assert_eq!(old.visible, new.visible);
    }
    assert_eq!(
        app.document.layers[0].mask_matrix(),
        before.document.layers[0].mask_matrix()
    );
    assert_eq!(
        app.document.layers[2].mask_matrix().unwrap().translation,
        vec2(40., 0.)
    );
    app.travel_history(false);
    assert_eq!(app.snapshot(), before);
    app.document.layers[1].locked = true;
    let blocked = app.snapshot();
    app.place_selection(Reference::Key(ids[0]), 0, Action::Gap(5.));
    assert_eq!(app.snapshot(), blocked);
    assert!(!app.history.can_undo());
}

#[test]
fn reject_invalid_references_unmeasurable_artwork_and_impossible_gaps_atomically() {
    let mut app = editor(vec![
        tile(12., 0., 50, 20),
        tile(15., 0., 50, 20),
        tile(23., 0., 50, 20),
    ]);
    let before = app.snapshot();
    app.place_selection(Reference::Selection, 0, Action::EqualGaps);
    assert!(app.status_message.contains("Not enough room"));
    app.place_selection(Reference::Key(LayerId::new()), 0, Action::Align(0));
    app.place_selection(Reference::Canvas, 1, Action::Gap(f32::NAN));
    assert_eq!(app.snapshot(), before);
    assert!(!app.history.can_undo() && !app.has_unsaved_changes());
    let mut app = editor(vec![
        tile(0., 0., 50, 20),
        Layer::new_adjustment("Exposure"),
    ]);
    app.place_selection(Reference::Canvas, 1, Action::Align(2));
    assert!(!app.history.can_undo() && !app.has_unsaved_changes());
}
