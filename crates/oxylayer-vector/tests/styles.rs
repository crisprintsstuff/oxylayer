use glam::vec2;
use oxylayer_pixels::Rgba8;
use oxylayer_vector::{
    ColorStop, Gradient, GradientKind, Outline, Pattern, PatternKind, Shadow, ShapeData, Spread,
    StrokePosition, Style, VectorShape,
};

fn tile(style: Style) -> ShapeData {
    ShapeData {
        shape: VectorShape::Rectangle {
            width: 64.,
            height: 64.,
            corner_radius: 0.,
        },
        color: Rgba8::RED,
        style,
    }
}

fn gradient(kind: GradientKind) -> Gradient {
    Gradient {
        kind,
        end: Rgba8::BLUE,
        angle: 0.,
        stops: vec![ColorStop {
            position: 0.25,
            color: Rgba8::WHITE,
        }],
        ..Default::default()
    }
}

#[test]
fn stop_positions_transparency_reversal_and_spread() {
    let mut g = gradient(GradientKind::Linear);
    let mut start = Rgba8::RED;
    g.stops[0].color.a = 0;
    let render = |g: &Gradient, fill| {
        let mut shape = tile(Style {
            gradient: Some(g.clone()),
            ..Default::default()
        });
        shape.color = fill;
        shape.drawing().render(1.)
    };
    let a = render(&g, start);
    assert!(a.get_pixel(16, 32).unwrap().a < 6);
    g.reverse(&mut start);
    assert_eq!(g.stops[0].position, 0.75);
    assert_eq!(start, Rgba8::BLUE);
    let b = render(&g, start);
    assert!(b.get_pixel(47, 32).unwrap().a < 6);
    g.handles = Some([vec2(0., 0.5), vec2(0.5, 0.5)]);
    g.spread = Spread::Repeat;
    let repeated = render(&g, start);
    assert_eq!(repeated.get_pixel(4, 32), repeated.get_pixel(36, 32));
    g.spread = Spread::Reflect;
    let mirror = render(&g, start);
    assert_eq!(mirror.get_pixel(4, 32), mirror.get_pixel(59, 32));
}

#[test]
fn gradient_and_pattern_coordinates_ignore_padding_and_follow_scale() {
    let render = |kind| {
        tile(Style {
            gradient: Some(gradient(kind)),
            ..Default::default()
        })
        .drawing()
        .render(1.)
    };
    let radial = render(GradientKind::Radial);
    assert!(radial.get_pixel(32, 32).unwrap().r > 235);
    assert!(radial.get_pixel(0, 32).unwrap().r < 12);
    let angular = render(GradientKind::Angular);
    assert!(angular.get_pixel(62, 32).unwrap().r > 245);
    assert!(angular.get_pixel(32, 2).unwrap().b > 245);
    assert!(angular.get_pixel(32, 62).unwrap().g > 245);
    for kind in [
        PatternKind::Stripes,
        PatternKind::Dots,
        PatternKind::Checker,
    ] {
        let mut shape = tile(Style {
            pattern: Some(Pattern {
                kind,
                spacing: 12.,
                angle: 0.,
                alternate: Rgba8::TRANSPARENT,
            }),
            ..Default::default()
        });
        let plain = shape.drawing().render(1.);
        assert!(plain.as_raw().iter().skip(3).step_by(4).any(|&a| a == 0));
        assert!(plain.as_raw().iter().skip(3).step_by(4).any(|&a| a == 255));
        shape.style.stroke = Some(Outline {
            color: Rgba8::WHITE,
            width: 4.,
        });
        shape.style.stroke_position = StrokePosition::Outside;
        let large = shape.drawing().render(2.);
        // Compare the same pixel footprint at both scales. Each 2x texel
        // covers only one quarter of the original antialiased edge.
        for x in [13, 18, 21, 22] {
            let mut coverage = 0;
            for dx in 0..2 {
                for dy in 0..2 {
                    coverage += u32::from(large.get_pixel(2 * (x + 4) + dx, 44 + dy).unwrap().a);
                }
            }
            assert_eq!(
                u32::from(plain.get_pixel(x, 18).unwrap().a),
                (coverage + 2) / 4
            );
        }
    }
}

#[test]
fn stroke_placement_inner_shadow_and_glow_use_alpha() {
    let mut shape = tile(Style {
        stroke: Some(Outline {
            color: Rgba8::WHITE,
            width: 4.,
        }),
        stroke_position: StrokePosition::Inside,
        ..Default::default()
    });
    let inside = shape.drawing().render(1.);
    assert_eq!(inside.width(), 64);
    assert_eq!(inside.get_pixel(3, 32), Some(Rgba8::WHITE));
    assert_eq!(inside.get_pixel(4, 32), Some(Rgba8::RED));
    shape.style.stroke_position = StrokePosition::Outside;
    let outside = shape.drawing().render(1.);
    assert_eq!(outside.width(), 72);
    assert_eq!(outside.get_pixel(3, 32), Some(Rgba8::WHITE));
    assert_eq!(outside.get_pixel(4, 32), Some(Rgba8::RED));
    shape.style = Style {
        inner_shadow: Some(Shadow {
            offset: vec2(5., 0.),
            color: Rgba8::BLACK,
            blur: 0.,
        }),
        glow: Some(Outline {
            color: Rgba8::BLUE,
            width: 8.,
        }),
        ..Default::default()
    };
    let lit = shape.drawing().render(1.);
    assert_eq!(lit.width(), 80);
    assert_eq!(lit.get_pixel(10, 40), Some(Rgba8::BLACK));
    assert_eq!(lit.get_pixel(15, 40), Some(Rgba8::RED));
    let halo = lit.get_pixel(7, 40).unwrap();
    assert!(halo.b > 240 && halo.a > 0 && halo.a < 255);
    assert_eq!(lit.get_pixel(0, 0), Some(Rgba8::TRANSPARENT));
}

#[test]
fn invalid_stops_and_degenerate_handles_are_rejected() {
    let mut g = gradient(GradientKind::Radial);
    g.handles = Some([vec2(1., 1.); 2]);
    assert!(!g.valid());
    g.handles = None;
    g.stops.push(ColorStop {
        position: 0.1,
        color: Rgba8::RED,
    });
    assert!(!g.valid());
    g.stops.resize(15, g.stops[0]);
    g.stops[1] = g.stops[0];
    assert!(!g.valid());
    g.stops.clear();
    g.aspect = f32::NAN;
    assert!(!g.valid());
}
