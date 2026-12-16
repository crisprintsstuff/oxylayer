use super::*;
use crate::layout::Options;
use glam::vec2;
use oxylayer_core::{Guide, Layer, LayerKind, PixelBuffer, Rgba8};

fn tile(x: f32, y: f32, w: u32, h: u32) -> Layer {
    let mut l = Layer::new_raster("Tile", PixelBuffer::filled(w, h, Rgba8::BLUE));
    l.transform = Transform2D::new(x, y);
    l
}

fn scene(layers: impl IntoIterator<Item = Layer>) -> Document {
    let mut doc = Document::empty("Align", 700, 490);
    doc.layers.extend(layers);
    doc
}

fn snapped(doc: &Document, x: f32, y: f32, zoom: f32, smart: bool) -> Vec2 {
    let mut t = Transform2D::new(x, y);
    let mut targets = Options::default().targets(zoom);
    targets.smart = smart;
    References::new(doc).snap(doc, &mut t, Vec2::splat(20.), 5. / zoom, targets);
    t.translation
}

#[test]
fn center_with_unequal_widths_and_compete_with_closer_guide() {
    let mut doc = scene([tile(30., 20., 40, 20), tile(170., 20., 30, 20)]);
    assert_eq!(snapped(&doc, 113., 21., 1., true), vec2(110., 20.));
    assert_eq!(snapped(&doc, 113., 21., 2., true), vec2(113., 20.));
    assert_eq!(snapped(&doc, 113., 21., 1., false), vec2(113., 20.));
    let moving = bounds(Transform2D::new(110., 20.), Vec2::splat(20.));
    let pair = References::new(&doc).spacing(moving, 0).pair.unwrap();
    assert_eq!(pair.gaps.map(Gap::width), [40., 40.]);
    doc.guides.push(Guide {
        vertical: true,
        position: 114.,
    });
    assert_eq!(snapped(&doc, 113., 21., 1., true), vec2(114., 20.));
}

#[test]
fn continue_vertical_rhythm_above_or_below_locked_references() {
    let mut doc = scene([tile(30., 90., 20, 10), tile(30., 127., 20, 30)]);
    doc.layers[1].locked = true;
    assert_eq!(snapped(&doc, 31., 46., 1., true), vec2(30., 43.));
    assert_eq!(snapped(&doc, 31., 181., 1., true), vec2(30., 184.));
    let moving = bounds(Transform2D::new(30., 184.), Vec2::splat(20.));
    let pair = References::new(&doc).spacing(moving, 1).pair.unwrap();
    assert_eq!(pair.gaps.map(Gap::width), [27., 27.]);
}

#[test]
fn ignore_diagonal_neighbors_and_disjoint_bands() {
    let doc = scene([
        tile(30., 10., 40, 18),
        tile(170., 32., 30, 20),
        tile(76., 100., 20, 20),
    ]);
    let refs = References::new(&doc);
    let moving = bounds(Transform2D::new(113., 20.), Vec2::splat(20.));
    let spacing = refs.spacing(moving, 0);
    assert_eq!(spacing.gaps.map(|g| g.unwrap().width()), [43., 37.]);
    assert!(spacing.pair.is_none());
    assert_eq!(snapped(&doc, 113., 20., 1., true).x, 113.);
}

#[test]
fn selected_descendants_and_invisible_groups_are_excluded() {
    let mut doc = scene([tile(30., 20., 40, 20), tile(170., 20., 30, 20)]);
    let mut group = Layer::new_group("Stack");
    group.kind = LayerKind::Group(doc.layers.iter().map(|l| l.id).collect());
    let id = doc.add_layer(group);
    doc.select_only(Some(id));
    assert!(References::new(&doc).layers.is_empty());
    doc.select_only(None);
    assert_eq!(References::new(&doc).layers.len(), 2);
    doc.layers[2].visible = false;
    assert!(References::new(&doc).layers.is_empty());
    doc.layers[2].visible = true;
    doc.layers[2].opacity = 0.;
    assert!(References::new(&doc).layers.is_empty());
}

#[test]
fn measure_transformed_bounds_and_repeat_a_fractional_gap() {
    let mut rotated = tile(50., 40., 20, 40);
    rotated.transform.rotation = std::f32::consts::FRAC_PI_2;
    let doc = scene([rotated, tile(160.5, 50., 20, 20)]);
    // Rotated first layer spans X 40..80. The available space is 80.5 pixels.
    assert!(snapped(&doc, 112., 50., 1., true).abs_diff_eq(vec2(110.25, 50.), 0.001));
}
