use glam::{vec2, Affine2, Vec2};
use oxylayer_brush::{
    BrushSettings, BrushStroke, BrushTip, RetouchMode, RetouchStroke, StrokeInk, StrokeOptions,
    Symmetry, TipMask,
};
use oxylayer_core::{BlendMode, PixelBuffer, Rgba8};

fn both() -> Symmetry {
    Symmetry {
        vertical: true,
        horizontal: true,
    }
}

#[test]
fn reflected_image_tips_share_scatter_grain_and_angle() {
    let mut b = BrushSettings {
        size: 19.,
        ..Default::default()
    };
    b.texture.mask = TipMask::new(3, 2, vec![255, 100, 0, 50, 10, 0]);
    b.texture.angle_jitter = 54;
    b.texture.scatter = 20;
    b.texture.grain = 60;
    let mut pixels = PixelBuffer::new(80, 60);
    let mut ink = StrokeInk::new(&pixels, BrushTip::default()).with_symmetry(
        both(),
        vec2(80., 60.),
        Affine2::IDENTITY,
    );
    assert!(ink.stamp(&mut pixels, vec2(19.5, 12.5), &b, |_| 1.));
    for y in 0..30 {
        for x in 0..40 {
            let p = pixels.get_pixel(x, y);
            assert_eq!(p, pixels.get_pixel(79 - x, y));
            assert_eq!(p, pixels.get_pixel(x, 59 - y));
            assert_eq!(p, pixels.get_pixel(79 - x, 59 - y));
        }
    }
}

#[test]
fn symmetry_axes_do_not_multiply_flow() {
    let mut image = PixelBuffer::new(33, 33);
    let mut reference = image.clone();
    let b = BrushSettings {
        flow: 0.2,
        opacity: 0.8,
        ..Default::default()
    };
    let mut ink = StrokeInk::new(&image, BrushTip::default()).with_symmetry(
        both(),
        Vec2::splat(33.),
        Affine2::IDENTITY,
    );
    let mut normal = StrokeInk::new(&reference, BrushTip::default());
    for _ in 0..3 {
        assert!(ink.stamp(&mut image, Vec2::splat(16.5), &b, |_| 1.));
        normal.stamp(&mut reference, Vec2::splat(16.5), &b, |_| 1.);
        assert_eq!(image, reference);
    }
}

#[test]
fn mirrored_paint_uses_canvas_axes_and_destination_selection() {
    let mut image = PixelBuffer::new(40, 24);
    let forward = Affine2::from_cols(Vec2::Y, -Vec2::X, vec2(35., 0.));
    let mut ink = StrokeInk::new(&image, BrushTip::default()).with_symmetry(
        both(),
        Vec2::splat(40.),
        forward,
    );
    let b = BrushSettings {
        size: 3.,
        ..Default::default()
    };
    assert!(ink.stamp(&mut image, vec2(6.5, 6.5), &b, |p| {
        if forward.transform_point2(p).y < 20. {
            1.
        } else {
            0.
        }
    }));
    for x in [6, 33] {
        for y in [6, 23] {
            assert_eq!(
                image.get_pixel(x, y).unwrap().a,
                if x == 6 { 255 } else { 0 }
            );
        }
    }
}

#[test]
fn blend_uses_original_pixels_and_protects_partial_alpha() {
    let base = Rgba8::new(160, 100, 60, 77);
    let hidden = Rgba8::new(1, 2, 3, 0);
    let mut image = PixelBuffer::filled(2, 1, base);
    image.set_pixel(0, 0, hidden);
    let b = BrushSettings {
        color: Rgba8::rgb(128, 0, 255),
        ..Default::default()
    };
    let mut ink = StrokeInk::new(&image, BrushTip::default()).with_paint(BlendMode::Multiply, true);
    let p = vec2(1.5, 0.5);
    assert!(ink.stamp(&mut image, p, &b, |_| 1.));
    assert!(!ink.stamp(&mut image, p, &b, |_| 1.));
    assert_eq!(image.get_pixel(1, 0), Some(Rgba8::new(80, 0, 60, 77)));
    assert_eq!(image.get_pixel(0, 0), Some(hidden));
    let mut erase = StrokeInk::new(&image, BrushTip::default()).with_paint(BlendMode::Normal, true);
    assert!(!erase.stamp(
        &mut image,
        p,
        &BrushSettings {
            is_eraser: true,
            ..b
        },
        |_| 1.
    ));
}

#[test]
fn clone_respects_protected_edges() {
    let mut pixels = PixelBuffer::new(12, 3);
    pixels.set_pixel(1, 1, Rgba8::RED);
    pixels.set_pixel(2, 1, Rgba8::RED);
    pixels.set_pixel(8, 1, Rgba8::new(0, 0, 255, 99));
    let settings = BrushSettings {
        size: 5.,
        hardness: 1.,
        ..Default::default()
    };
    let mut clone = RetouchStroke::new(&pixels, None, RetouchMode::Clone(vec2(-7., 0.)), &settings)
        .with_alpha_lock(true);
    assert!(clone.paint(&mut pixels, vec2(8., 1.), |_| 1.));
    assert_eq!(pixels.get_pixel(8, 1), Some(Rgba8::new(255, 0, 0, 99)));
    assert_eq!(pixels.get_pixel(9, 1), Some(Rgba8::TRANSPARENT));
}

#[test]
fn pressure_response_scales_all_channels_and_preserves_mouse_input() {
    for mid in [10, 25, 50, 75, 90] {
        let opts = StrokeOptions {
            pressure_midpoint: mid,
            pressure_size: true,
            pressure_flow: true,
            pressure_opacity: true,
            pressure_grain: true,
            pressure_scatter: true,
            min_size: 20,
            ..Default::default()
        };
        assert_eq!(opts.pressure(None), 1.);
        assert_eq!(opts.pressure(Some(f32::NAN)), 1.);
        assert_eq!(opts.pressure(Some(0.)), 0.);
        assert_eq!(opts.pressure(Some(1.)), 1.);
        let mut b = BrushSettings {
            size: 100.,
            ..Default::default()
        };
        b.texture.scatter = 100;
        b.texture.grain = 100;
        let mut path = BrushStroke::new(b, opts);
        let mut called = false;
        path.sample(Vec2::ZERO, Some(0.5), &mut |_, dab| {
            called = true;
            let strength = mid as f32 / 100.;
            assert!((dab.size - (20. + 80. * strength)).abs() < 0.001);
            assert!((dab.flow - strength).abs() < 0.001);
            assert!((dab.opacity - strength).abs() < 0.001);
            assert_eq!(dab.texture.scatter, mid as u16);
            assert_eq!(dab.texture.grain, mid);
        });
        assert!(called);
    }
}
