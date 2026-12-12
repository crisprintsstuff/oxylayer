use glam::Vec2;
use oxylayer_vector::{system_fonts, Alignment, Command, Font, PathData, TextData};

#[test]
fn kerning_tracking_and_shift_affect_the_shared_layout() {
    let mut text = TextData {
        text: "AVATAR To".into(),
        font_size: 60.,
        ..Default::default()
    };
    let advance = |t: &TextData| t.layout().carets.last().unwrap().top.x;
    let natural = advance(&text);
    text.kerning = false;
    let unkerned = advance(&text);
    assert!(unkerned > natural);
    text.letter_spacing = 3.;
    assert!((advance(&text) - unkerned - 24.).abs() < 0.01);
    let original = text.drawing().outline().unwrap().bounds().top();
    text.baseline_shift = 12.;
    let layout = text.layout();
    assert!((layout.carets[0].top.y + 12.).abs() < 0.01);
    assert!((layout.drawing.outline().unwrap().bounds().top() + 12. - original).abs() < 0.01);
}

#[test]
fn word_wrap_keeps_character_indices_and_paragraph_gaps() {
    let mut t = TextData {
        text: "café tea\n\nÅ".into(),
        font: Font::Hack,
        box_width: Some(80.),
        paragraph_spacing: 8.,
        ..Default::default()
    };
    let layout = t.layout();
    let by_line = |line| layout.carets.iter().find(|c| c.line == line).unwrap();
    assert_eq!(by_line(1).index, 5);
    assert_eq!(by_line(2).index, 9);
    assert_eq!(by_line(3).index, 10);
    assert!((by_line(2).top.y - by_line(1).top.y - 36.8).abs() < 0.01);
    assert_eq!(layout.nearest(by_line(3).bottom).index, 10);
    t.text = "e\u{301}d".into();
    t.box_width = Some(2.);
    let layout = t.layout();
    assert_eq!(layout.carets.last().unwrap().line, 1);
    assert_eq!(layout.carets.last().unwrap().index, 3);
    t.text.clear();
    assert_eq!(t.layout().carets.len(), 1);
}

#[test]
fn curve_tangents_and_reversal_drive_carets_and_outlines() {
    let mut t = TextData {
        alignment: Alignment::Center,
        baseline: Some(PathData {
            size: Vec2::new(180., 80.),
            commands: vec![
                Command::Move(Vec2::new(0., 80.)),
                Command::Cubic(
                    Vec2::new(60., 0.),
                    Vec2::new(120., 0.),
                    Vec2::new(180., 80.),
                ),
                Command::Move(Vec2::ZERO),
                Command::Line(Vec2::splat(1000.)),
            ]
            .into(),
            even_odd: false,
        }),
        ..Default::default()
    };
    let normal = t.layout();
    assert!(normal.carets[0].top.x < normal.carets[0].bottom.x);
    let last = normal.carets.last().unwrap();
    assert!((last.top.x + normal.carets[0].top.x - 180.).abs() < 0.1);
    assert!(normal.drawing.editable_path().is_some());
    t.reverse_path = true;
    let flipped = t.layout();
    assert!(flipped.carets[0].top.y > flipped.carets[0].bottom.y);
    assert_ne!(normal.drawing.render(1.), flipped.drawing.render(1.));
    t.path_offset = 200.;
    assert!(t.layout().carets[0].top.x < 0.);
}

#[test]
fn missing_fonts_keep_the_requested_name_and_bundled_fallback() {
    let mut t = TextData {
        font: Font::Hack,
        ..Default::default()
    };
    let fallback = t.drawing().render(1.);
    t.system_font = Some("OxyLayer-Test-NonexistentFace-000000".into());
    assert!(t.missing_font());
    assert_eq!(t.drawing().render(1.), fallback);
    assert!(t.system_font.is_some());
    // CI may have no system outline fonts.
    for f in system_fonts() {
        t.system_font = Some(f.name.clone());
        if !t.missing_font() {
            assert!(!t.layout().carets.is_empty());
            break;
        }
    }
}
