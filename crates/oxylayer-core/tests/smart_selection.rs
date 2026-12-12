use glam::{vec2, Affine2};
use oxylayer_core::{selection::Combine, PixelBuffer, Rgba8, Selection};

fn frame() -> PixelBuffer {
    let mut b = PixelBuffer::filled(9, 9, Rgba8::WHITE);
    for x in 2..7 {
        for y in 2..7 {
            if x == 2 || x == 6 || y == 2 || y == 6 {
                b.set_pixel(x, y, Rgba8::BLUE);
            }
        }
    }
    b
}

#[test]
fn wand_separates_islands_and_ignores_invisible_rgb() {
    let mut image = frame();
    let local = Selection::wand(&image, 0, 0, 0, true).unwrap();
    assert_eq!(local.sample(vec2(4., 4.)), 0);
    assert_eq!(local.sample(vec2(8., 8.)), 255);
    let all = Selection::wand(&image, 0, 0, 0, false).unwrap();
    assert_eq!(all.sample(vec2(4., 4.)), 255);
    assert_eq!(all.sample(vec2(6., 4.)), 0);
    image.set_pixel(0, 0, Rgba8::new(255, 0, 0, 0));
    image.set_pixel(1, 0, Rgba8::new(0, 255, 0, 0));
    image.set_pixel(2, 1, Rgba8::TRANSPARENT);
    let alpha = Selection::wand(&image, 0, 0, 0, true).unwrap();
    assert_eq!(alpha.sample(vec2(1., 0.)), 255);
    assert_eq!(alpha.sample(vec2(2., 1.)), 0);
    assert!(Selection::wand(&image, 9, 1, 10, false).is_none());
    assert!(Selection::wand(&image, 0, 0, 100, true)
        .unwrap()
        .alpha()
        .iter()
        .all(|&a| a == 255));
}

#[test]
fn fixed_seed_does_not_drift_across_a_ramp() {
    let mut b = PixelBuffer::new(16, 1);
    for x in 0..16 {
        b.set_pixel(x, 0, Rgba8::new((x * 5) as u8, 0, 0, 255));
    }
    let s = Selection::wand(&b, 0, 0, 10, true).unwrap();
    assert_eq!(s.alpha()[1], 255);
    assert!((1..255).contains(&s.alpha()[5]));
    assert_eq!(s.alpha()[6], 0);
}

#[test]
fn subject_preserves_enclosed_areas_unless_requested_and_skips_ambiguous_input() {
    let b = frame();
    for enclosed in [true, false] {
        let p = Selection::subject(&b, 12, enclosed).unwrap();
        assert_eq!(p.sample(vec2(4., 4.)), if enclosed { 0 } else { 255 });
        assert_eq!(p.sample(vec2(2., 3.)), 255);
        assert_eq!(p.sample(vec2(0., 8.)), 0);
    }
    for mut image in [
        PixelBuffer::new(8, 8),
        PixelBuffer::filled(8, 8, Rgba8::WHITE),
    ] {
        assert!(Selection::subject(&image, 12, false).is_none());
        for y in 0..8 {
            for x in 0..8 {
                image.set_pixel(x, y, Rgba8::new(x as u8 * 30, y as u8 * 30, 0, 255));
            }
        }
        assert!(Selection::subject(&image, 0, false).is_none());
    }
}

#[test]
fn cutout_protects_prior_coverage_and_transformed_canvas_sampling() {
    let b = frame();
    let s = Selection::subject(&b, 0, true).unwrap();
    let mut prior = PixelBuffer::filled(9, 9, Rgba8::WHITE);
    prior.set_pixel(2, 4, Rgba8::new(255, 255, 255, 70));
    prior.set_pixel(2, 5, Rgba8::TRANSPARENT);
    let mask = s.cutout_mask(&b, Some(&prior)).unwrap();
    assert_eq!(mask.get_pixel(2, 4).unwrap().a, 70);
    assert_eq!(mask.get_pixel(2, 5).unwrap().a, 0);
    assert_eq!(mask.get_pixel(8, 0).unwrap().a, 0);
    assert!(s.cutout_mask(&b, Some(&mask)).is_none());
    let trans = Affine2::from_scale_angle_translation(vec2(-2., 1.), 0., vec2(20., 3.));
    let canvas = s.to_canvas(22, 16, trans.inverse()).unwrap();
    assert_eq!(canvas.sample(vec2(15., 7.)), 255);
    assert_eq!(canvas.sample(vec2(12., 7.)), 0);
    assert_eq!(canvas.sample(vec2(0., 0.)), 0);
}

#[test]
fn modes_and_edge_refinement_leave_original_selection_unchanged() {
    let mut b = PixelBuffer::new(9, 9);
    b.set_pixel(4, 4, Rgba8::RED);
    let center = Selection::wand(&b, 4, 4, 0, true).unwrap();
    let mut square = center.clone();
    square.shift_edge(2);
    assert_eq!(square.alpha().iter().filter(|&&v| v > 0).count(), 25);
    let mut ring = square.clone();
    ring.combine(&center, Combine::Subtract);
    assert_eq!(ring.sample(vec2(4., 4.)), 0);
    ring.combine(&center, Combine::Add);
    assert_eq!(ring.alpha(), square.alpha());
    ring.combine(&center, Combine::Intersect);
    assert_eq!(ring.alpha(), center.alpha());
    square.shift_edge(-2);
    assert_eq!(square.alpha(), center.alpha());
    ring.feather(2);
    assert!((1..255).contains(&ring.sample(vec2(4., 4.))));
    assert_eq!(center.sample(vec2(4., 4.)), 255);
    square.shift_edge(32);
    square.shift_edge(-32);
    assert!(square.alpha().iter().all(|&a| a == 255));
}
