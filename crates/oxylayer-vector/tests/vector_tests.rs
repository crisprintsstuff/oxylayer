use oxylayer_pixels::PixelBuffer;
use oxylayer_vector::VectorElement;

#[test]
fn test_vector_rasterize_rectangle() {
    let mut buf = PixelBuffer::new(100, 100);
    let elem = VectorElement::new_rectangle(20.0, 20.0, 40.0, 40.0, 0.0);
    elem.rasterize(&mut buf);

    // Inside rectangle center (40, 40)
    let inside = buf.get_pixel(40, 40).unwrap();
    assert!(inside.a > 0);

    // Outside rectangle (10, 10)
    let outside = buf.get_pixel(10, 10).unwrap();
    assert_eq!(outside.a, 0);
}

#[test]
fn test_vector_rasterize_circle() {
    let mut buf = PixelBuffer::new(100, 100);
    let elem = VectorElement::new_circle(50.0, 50.0, 20.0);
    elem.rasterize(&mut buf);

    let center = buf.get_pixel(50, 50).unwrap();
    assert!(center.a > 0);

    let outside = buf.get_pixel(10, 10).unwrap();
    assert_eq!(outside.a, 0);
}

use oxylayer_pixels::Rgba8;
use oxylayer_vector::{
    Alignment, Font, Gradient, Outline, Shadow, ShapeData, Style, TextData, VectorShape,
};

fn rectangle() -> ShapeData {
    ShapeData {
        shape: VectorShape::Rectangle {
            width: 40.,
            height: 20.,
            corner_radius: 0.,
        },
        color: Rgba8::RED,
        style: Style::default(),
    }
}

#[test]
fn empty_fill_still_renders_a_stroke() {
    let mut element = VectorElement::new_rectangle(10., 10., 20., 20., 0.);
    element.fill_color = None;
    let mut b = PixelBuffer::new(40, 40);
    element.rasterize(&mut b);
    assert_eq!(b.get_pixel(20, 20), Some(Rgba8::TRANSPARENT));
    assert_eq!(b.get_pixel(10, 20), Some(Rgba8::WHITE));
}

#[test]
fn gradient_stroke_and_shadow_are_local_and_not_clipped() {
    let mut shape = rectangle();
    shape.style.gradient = Some(Gradient {
        end: Rgba8::BLUE,
        angle: 0.,
        ..Default::default()
    });
    shape.style.stroke = Some(Outline {
        color: Rgba8::WHITE,
        width: 4.,
    });
    shape.style.shadow = Some(Shadow {
        offset: glam::vec2(8., 0.),
        blur: 0.,
        color: Rgba8::new(0, 0, 0, 120),
    });
    let drawing = shape.drawing();
    assert_eq!(drawing.size, glam::vec2(60., 24.));
    let buf = drawing.render(1.);
    assert_eq!(buf.get_pixel(9, 12), Some(Rgba8::WHITE));
    assert!(buf.get_pixel(15, 12).unwrap().r > 200);
    assert!(buf.get_pixel(45, 12).unwrap().b > 200);
    assert_eq!(buf.get_pixel(58, 12), Some(Rgba8::new(0, 0, 0, 120)));
    assert_eq!(buf.get_pixel(4, 12), Some(Rgba8::TRANSPARENT));
    assert_eq!(drawing.render(2.).width(), 120);
}

#[test]
fn type_uses_real_glyphs_alignment_and_line_metrics() {
    let mut text = TextData {
        text: "OXYLAYER\nI".into(),
        font_size: 32.,
        ..Default::default()
    };
    let left = text.drawing();
    let b = left.render(1.);
    assert!(b
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[3] > 0 && p[3] < 255));
    text.alignment = Alignment::Right;
    let right = text.drawing().render(1.);
    let half = b.width() as usize * b.height() as usize / 2 * 4;
    assert_eq!(&b.as_raw()[..half], &right.as_raw()[..half]);
    assert_ne!(b, right);
    text.font = Font::Hack;
    assert_ne!(right, text.drawing().render(1.));
    text.font = Font::Ubuntu;
    text.line_height = 1.6;
    text.letter_spacing = 3.;
    assert!(text.drawing().size.cmpgt(left.size).all());
    text.text.clear();
    assert!(text.drawing().render(1.).as_raw().iter().all(|v| *v == 0));
}
