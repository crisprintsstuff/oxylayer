use oxylayer_core::{LayerKind, StackEdit};
use oxylayer_io::{ImageCodec, ProjectFile};
use std::path::Path;

#[test]
fn grouped_paths_reopen_and_export_with_inherited_visibility() {
    let (mut project, _) = ImageCodec::open_image(Path::new("tests/fixtures/Tide.eps")).unwrap();
    let doc = &mut project.document;
    let before = doc.composite();
    let ids: Vec<_> = doc.layers[1..4].iter().map(|l| l.id).collect();
    doc.edit_layers(&ids, StackEdit::Group).unwrap();
    assert_eq!(doc.composite(), before);
    doc.selected_layer_mut().unwrap().visible = false;
    let expected = doc.composite();
    assert_ne!(expected.get_pixel(400, 200), before.get_pixel(400, 200));
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("project.oxy");
    ProjectFile::save_project(&project, &file).unwrap();
    let reopened = ProjectFile::load_project(&file).unwrap();
    assert_eq!(project, reopened);
    assert_eq!(reopened.effects.render(&reopened.document), expected);
    let group = project.document.selected_layer_mut().unwrap();
    group.kind = LayerKind::Group(vec![group.id]);
    ProjectFile::save_project(&project, &file).unwrap();
    assert!(ProjectFile::load_project(file).is_err());
}
