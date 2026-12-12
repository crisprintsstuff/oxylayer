use oxylayer_filter::{
    apply_stack, gaussian_blur, pixelate, sharpen, ColorAdjustments, Curves, Effect, Filter, Levels,
};
use oxylayer_pixels::{PixelBuffer, Rgba32F, Rgba8};

#[test]
fn test_color_adjustments_invert() {
    let adj = ColorAdjustments {
        invert: true,
        ..Default::default()
    };

    let col = Rgba32F::new(0.2, 0.4, 0.6, 1.0);
    let res = adj.apply_pixel(col);

    assert!((res.r - 0.8).abs() < 1e-4);
    assert!((res.g - 0.6).abs() < 1e-4);
    assert!((res.b - 0.4).abs() < 1e-4);
}

#[test]
fn test_color_adjustments_black_and_white() {
    let adj = ColorAdjustments {
        black_and_white: true,
        ..Default::default()
    };

    let col = Rgba32F::new(0.5, 0.2, 0.8, 1.0);
    let res = adj.apply_pixel(col);

    assert_eq!(res.r, res.g);
    assert_eq!(res.g, res.b);
}

#[test]
fn test_gaussian_blur_and_sharpen() {
    let mut buf = PixelBuffer::new(20, 20);
    buf.set_pixel(10, 10, Rgba8::WHITE);

    let blurred = gaussian_blur(&buf, 2.0);
    let center = blurred.get_pixel(10, 10).unwrap();
    let neighbor = blurred.get_pixel(11, 10).unwrap();

    // Center brightness spreads to neighbors
    assert!(neighbor.r > 0);
    assert!(center.r > neighbor.r);

    let sharpened = sharpen(&blurred, 1.0);
    assert_eq!(sharpened.width(), 20);
}

#[test]
fn test_pixelate() {
    let mut buf = PixelBuffer::filled(16, 16, Rgba8::BLACK);
    buf.set_pixel(0, 0, Rgba8::WHITE);

    let pix = pixelate(&buf, 4);
    // Block 0..4 should have uniform average
    let p0 = pix.get_pixel(0, 0).unwrap();
    let p1 = pix.get_pixel(1, 1).unwrap();
    assert_eq!(p0, p1);
}

#[test]
fn levels_clip_and_remap_midtones_and_output() {
    let linear = std::array::from_fn(|x| x as u8);
    assert_eq!(Levels::default().table(), linear);
    let lut = Levels {
        black: 20,
        white: 220,
        gamma: 2.,
        output_black: 10,
        output_white: 210,
    }
    .table();
    assert_eq!(
        [lut[0], lut[20], lut[70], lut[220], lut[255]],
        [10, 10, 110, 210, 210]
    );
}

#[test]
fn curves_interpolate_without_overshoot_and_combine_master_with_channels() {
    let mut curves = Curves::default();
    assert_eq!(curves.tables(), [std::array::from_fn(|x| x as u8); 3]);
    curves.channels[0].points = vec![[0, 10], [40, 170], [200, 90], [255, 170]];
    curves.channels[1].points = vec![[0, 255], [255, 0]];
    let [red, green, blue] = curves.tables();
    assert_eq!(green, blue);
    assert_eq!((red[40], green[40], blue[200]), (85, 170, 90));
    assert!(green[..=40].is_sorted());
    assert!(green[40..=200].windows(2).all(|v| v[0] >= v[1]));
    assert!(green[200..].is_sorted());
    curves.channels[0].points.insert(1, [40, 50]);
    assert!(!curves.channels[0].valid());
    assert_eq!(curves.channels[0].table(), std::array::from_fn(|x| x as u8));
}

#[test]
fn stack_order_bypass_and_mix_preserve_alpha() {
    let mut stack = [
        Effect::new(Filter::Levels(Levels {
            output_black: 255,
            output_white: 0,
            ..Default::default()
        })),
        Effect::new(Filter::Levels(Levels {
            black: 80,
            ..Default::default()
        })),
    ];
    let render = |effects: &[Effect]| {
        let mut b = PixelBuffer::filled(1, 1, Rgba8::new(40, 40, 40, 91));
        apply_stack(&mut b, effects, 1.);
        b.get_pixel(0, 0).unwrap()
    };
    assert_eq!(render(&stack).r, 197);
    stack.swap(0, 1);
    assert_eq!(render(&stack).r, 255);
    stack[0].enabled = false;
    stack[1].mix = 0.5;
    assert_eq!(render(&stack), Rgba8::new(128, 128, 128, 91));
    stack[1].mix = 0.;
    assert_eq!(render(&stack).r, 40);
}

#[test]
fn invisible_colors_do_not_bleed_into_spatial_averages() {
    for filter in [Filter::Pixelate { size: 2 }, Filter::Blur { radius: 2. }] {
        let mut image = PixelBuffer::filled(2, 1, Rgba8::new(0, 255, 0, 0));
        image.set_pixel(0, 0, Rgba8::RED);
        apply_stack(&mut image, &[Effect::new(filter)], 1.);
        let result = image.get_pixel(1, 0).unwrap();
        assert!(result.a > 0 && result.a < 255);
        assert_eq!((result.r, result.g, result.b), (255, 0, 0));
    }
}

#[test]
fn vibrance_preserves_neutrals() {
    let color = Rgba32F::new(0.5, 0.5, 0.5, 0.4);
    let settings = ColorAdjustments {
        vibrance: 1.,
        ..Default::default()
    };
    assert_eq!(settings.apply_pixel(color), color);
}

#[test]
fn spatial_filters_preserve_faint_uniform_colors() {
    for filter in [
        Filter::Pixelate { size: 2 },
        Filter::Blur { radius: 2. },
        Filter::Sharpen { amount: 1. },
    ] {
        let source = PixelBuffer::filled(4, 4, Rgba8::new(112, 83, 240, 1));
        let mut result = source.clone();
        apply_stack(&mut result, &[Effect::new(filter)], 1.);
        assert_eq!(result, source);
    }
}
