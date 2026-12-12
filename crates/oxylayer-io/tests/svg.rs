use oxylayer_core::{Layer, LayerKind, PixelBuffer, Rgba8, StackEdit};
use oxylayer_io::{ImageCodec, Project, ProjectFile};
use std::{fs, path::Path};

#[test]
fn svg_groups_strokes_and_gradients_survive_project_and_vector_round_trip() {
    let fixture = Path::new("tests/fixtures/Orchard.svg");
    let (project, source) = ImageCodec::open_image(fixture).unwrap();
    assert_eq!(source, Some("SVG artwork"));
    let doc = &project.document;
    assert!(doc
        .layers
        .iter()
        .any(|l| l.is_group() && l.name == "Citrus"));
    assert!(doc
        .layers
        .iter()
        .any(|l| matches!(&l.kind,LayerKind::Shape(s) if s.style.gradient.is_some())));
    assert!(doc
        .layers
        .iter()
        .any(|l| matches!(&l.kind,LayerKind::Shape(s) if s.style.stroke.is_some())));
    let expected = doc.composite();
    assert!(expected == ImageCodec::load_image(fixture).unwrap());
    let dir = tempfile::tempdir().unwrap();
    let native = dir.path().join("drawing.oxy");
    ProjectFile::save_project(&project, &native).unwrap();
    let saved = ProjectFile::load_project(native).unwrap();
    assert_eq!(project, saved);
    let file = dir.path().join("result.SVG");
    ImageCodec::save_svg(&saved, false, &file).unwrap();
    let (opened, _) = ImageCodec::open_image(&file).unwrap();
    assert_eq!(doc.layers.len(), opened.document.layers.len());
    assert!(opened.document.composite() == expected);
}

#[test]
fn viewbox_evenodd_and_group_opacity_apply_once() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("view.svg");
    fs::write(
        &file,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="10 0 20 20" width="40" height="40">
        <g opacity=".5" transform="translate(10 0)">
        <path d="M0 0H20V20H0Z M5 5H15V15H5Z" fill-rule="evenodd" fill="red"/>
        <rect width="4" height="4" fill="blue"/></g></svg>"#,
    )
    .unwrap();
    let image = ImageCodec::load_image(file).unwrap();
    assert_eq!(image.get_pixel(4, 4), Some(Rgba8::new(0, 0, 255, 128)));
    assert_eq!(image.get_pixel(20, 20), Some(Rgba8::TRANSPARENT));
    assert_eq!(image.get_pixel(34, 30), Some(Rgba8::new(255, 0, 0, 128)));
}

#[test]
fn selection_exports_text_outlines_in_place_and_keeps_ancestor_opacity() {
    let mut project = Project::from_image("mixed", PixelBuffer::new(160, 80));
    let doc = &mut project.document;
    let base = doc.layers[0].id;
    doc.layers[0]
        .as_raster_mut()
        .unwrap()
        .set_pixel(1, 1, Rgba8::BLUE);
    let id = doc.add_layer(Layer::new_text("untrusted <tag>", "Oxy", 32.));
    doc.layers[1].transform.translation = glam::vec2(21., 8.);
    doc.edit_layers(&[base, id], StackEdit::Group).unwrap();
    doc.selected_layer_mut().unwrap().opacity = 0.5;
    doc.select_only(Some(id));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.svg");
    fs::write(&path, "previous").unwrap();
    assert!(ImageCodec::save_svg(&project, false, &path).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "previous");
    ImageCodec::save_svg(&project, true, &path).unwrap();
    let xml = fs::read_to_string(&path).unwrap();
    assert!(xml.contains("<path ") && !xml.contains("<text") && !xml.contains("<tag>"));
    let image = ImageCodec::load_image(&path).unwrap();
    assert_eq!(image.get_pixel(1, 1), Some(Rgba8::TRANSPARENT));
    assert_eq!(image.as_raw().iter().skip(3).step_by(4).max(), Some(&128));
    project.document.layers.last_mut().unwrap().mask = Some(PixelBuffer::new(160, 80));
    assert!(ImageCodec::save_svg(&project, true, &path).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), xml);
}

#[test]
fn reject_unsupported_or_oversized_artwork_without_partial_import() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bad.svg");
    for item in [
        r#"<image href="outside.png"/>"#,
        "<script/>",
        "<text>Hello</text>",
        "<filter/>",
        "<use/>",
        "<path onclick='no'/>",
        "<g>",
    ] {
        fs::write(&file,format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><circle r="8"/>{item}</svg>"#)).unwrap();
        assert!(ImageCodec::open_image(&file).is_err());
    }
    fs::write(&file,r#"<svg xmlns="http://www.w3.org/2000/svg" width="60000" height="40"><circle r="20"/></svg>"#).unwrap();
    assert!(ImageCodec::open_image(&file).is_err());
}

#[test]
fn solstice_preserves_radial_linear_and_translucent_stops() {
    use oxylayer_vector::GradientKind;
    let (project, _) = ImageCodec::open_image(Path::new("tests/fixtures/Solstice.svg")).unwrap();
    let get = |name: &str| {
        let layer = project
            .document
            .layers
            .iter()
            .find(|l| l.name == name)
            .unwrap();
        let LayerKind::Shape(s) = &layer.kind else {
            panic!()
        };
        s.style.gradient.as_ref().unwrap()
    };
    let sky = get("Twilight");
    assert_eq!(sky.kind, GradientKind::Radial);
    assert_eq!(sky.stops.len(), 3);
    assert!((sky.handles.unwrap()[0].x - 0.49).abs() < 1e-5);
    assert_eq!(get("Lake").stops[0].position, 0.33);
    assert_eq!(get("Reflections").end.a, 46);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("solstice.svg");
    ImageCodec::save_svg(&project, false, &file).unwrap();
    let (round, _) = ImageCodec::open_image(&file).unwrap();
    let expected = project.document.composite();
    let actual = round.document.composite();
    let delta = expected
        .as_raw()
        .iter()
        .zip(actual.as_raw())
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap();
    assert!(delta <= 2, "maximum channel difference was {delta}");
}

#[test]
fn native_effects_round_trip_while_unsupported_svg_leaves_destination_intact() {
    use oxylayer_vector::{
        Gradient, GradientKind, Outline, Pattern, PatternKind, Shadow, StrokePosition,
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("styled.svg");
    let oxy = dir.path().join("styled.oxy");
    let mut project = Project::from_image("Styles", PixelBuffer::new(180, 100));
    let mut layer = Layer::new_text("Title", "Oxy", 28.);
    if let LayerKind::Text(t) = &mut layer.kind {
        t.style.gradient = Some(Gradient {
            kind: GradientKind::Angular,
            ..Default::default()
        });
    }
    project.document.add_layer(layer);
    fs::write(&file, "before").unwrap();
    assert!(ImageCodec::save_svg(&project, false, &file).is_err());
    if let LayerKind::Text(t) = &mut project.document.layers[1].kind {
        t.style.gradient = None;
        t.style.pattern = Some(Pattern {
            kind: PatternKind::Dots,
            spacing: 10.,
            angle: 30.,
            alternate: Rgba8::BLUE,
        });
        let ink = Outline {
            color: Rgba8::RED,
            width: 4.,
        };
        t.style.stroke = Some(ink);
        t.style.stroke_position = StrokePosition::Outside;
        t.style.glow = Some(ink);
        t.style.inner_shadow = Some(Shadow {
            color: Rgba8::BLACK,
            offset: glam::vec2(2., 1.),
            blur: 4.,
        });
    }
    ProjectFile::save_project(&project, &oxy).unwrap();
    let round = ProjectFile::load_project(&oxy).unwrap();
    assert_eq!(project, round);
    assert_eq!(project.document.composite(), round.document.composite());
    assert!(ImageCodec::save_svg(&project, false, &file).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), "before");
}

#[test]
fn legacy_gradient_and_invalid_native_stops() {
    use oxylayer_vector::{ColorStop, GradientKind, Style};
    let old:Style=serde_json::from_str(r#"{"gradient":{"end":{"r":0,"g":0,"b":255,"a":255},"angle":90.0},"stroke":null,"shadow":null}"#).unwrap();
    let g = old.gradient.as_ref().unwrap();
    assert!(old.valid() && g.handles.is_none() && g.stops.is_empty());
    assert_eq!(g.kind, GradientKind::Linear);
    let mut project = Project::from_image("Invalid", PixelBuffer::new(40, 40));
    let mut layer = Layer::new_text("Label", "A", 24.);
    if let LayerKind::Text(t) = &mut layer.kind {
        t.style = old;
        t.style.gradient.as_mut().unwrap().stops.push(ColorStop {
            color: Rgba8::RED,
            position: 1.2,
        });
    }
    project.document.add_layer(layer);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("invalid.oxy");
    ProjectFile::save_project(&project, &file).unwrap();
    assert!(ProjectFile::load_project(&file).is_err());
}
