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
