use oxylayer_core::{LayerKind, Rgba8};
use oxylayer_io::{ImageCodec, ProjectFile};
use oxylayer_vector::{Command, VectorShape};
use std::{path::Path, sync::Arc};

#[test]
fn edit_curve_and_reopen_project_independent_of_eps() {
    let (mut p, kind) = ImageCodec::open_image(Path::new("tests/fixtures/Tide.eps")).unwrap();
    assert_eq!(kind, Some("EPS artwork"));
    assert_eq!(p.document.layers.len(), 12);
    let before = p.clone();
    let LayerKind::Shape(shape) = &mut p.document.selected_layer_mut().unwrap().kind else {
        panic!()
    };
    let VectorShape::Path(data) = &mut shape.shape else {
        panic!()
    };
    let Command::Cubic(_, handle, _) = &mut Arc::make_mut(&mut data.commands)[1] else {
        panic!()
    };
    handle.y -= 60.;
    shape.color = Rgba8::RED;
    assert_ne!(p, before);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("edited.oxy");
    ProjectFile::save_project(&p, &file).unwrap();
    let loaded = ProjectFile::load_project(&file).unwrap();
    assert_eq!(p, loaded);
    assert_eq!(
        loaded.document.composite().get_pixel(400, 798),
        Some(Rgba8::RED)
    );
}

#[test]
fn compound_path_and_outlined_stroke_keep_paint_order() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("test.EPS");
    std::fs::write(
        &file,
        b"%!PS-Adobe-3.0 EPSF-3.0
%%BoundingBox: 5 10 25 30
5 10 translate
0 0 moveto 20 0 lineto 20 20 lineto 0 20 lineto closepath
5 5 moveto 15 5 lineto 15 15 lineto 5 15 lineto closepath
eofill
1 0 0 setrgbcolor 2 setlinewidth 2 1 moveto 2 19 lineto stroke",
    )
    .unwrap();
    let (p, _) = ImageCodec::open_image(&file).unwrap();
    assert_eq!(p.document.layers.len(), 2);
    let b = p.document.composite();
    assert_eq!(b.get_pixel(10, 10), Some(Rgba8::TRANSPARENT));
    assert_eq!(b.get_pixel(2, 10), Some(Rgba8::RED));
    assert_eq!(b.get_pixel(18, 10), Some(Rgba8::BLACK));
}

#[test]
fn unsupported_program_uses_complete_preview_instead_of_partial_paths() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("fallback.epsi");
    std::fs::write(
        &file,
        b"%!PS-Adobe-3.0 EPSF-3.0
%%BoundingBox: 0 0 16 16
%%BeginPreview: 1 1 1 1
% 00
%%EndPreview
0 0 10 10 rectfill (external) run",
    )
    .unwrap();
    let (p, kind) = ImageCodec::open_image(&file).unwrap();
    assert_eq!(kind, Some("EPSI preview"));
    assert_eq!(p.document.width, 1);
    assert_eq!(p.document.composite().get_pixel(0, 0), Some(Rgba8::WHITE));
}
