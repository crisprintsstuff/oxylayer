use super::*;
use crate::arrange::{apply_frame, Gesture, Mode, HANDLES};
use oxylayer_core::{Layer, LayerKind, PixelBuffer, Rgba8};
use oxylayer_io::{Project, ProjectFile};

fn example() -> Transform2D {
    Transform2D {
        translation: vec2(7., 12.),
        rotation: 0.38,
        scale: vec2(-1.1, 0.85),
        shear: 0.32,
        pivot: vec2(0.24, 0.63),
    }
}

#[test]
fn pivot_drag_preserves_every_corner_then_rotation_fixes_the_chosen_point() {
    let mut project = Project::from_image("Pivot", PixelBuffer::filled(80, 60, Rgba8::RED));
    let size = vec2(80., 60.);
    let t = example();
    project.document.layers[0].transform = t;
    let old = t.to_affine2(80., 60.);
    let start = old.transform_point2(size * t.pivot);
    let gesture = Gesture {
        before: project,
        initial: (t, size),
        start,
        mode: Mode::Pivot,
        references: Default::default(),
    };
    let destination = old.transform_point2(vec2(60., 15.));
    let changed = gesture.transform(destination, None);
    assert!(changed.pivot.abs_diff_eq(vec2(0.75, 0.25), 1e-5));
    let moved = changed.to_affine2(80., 60.);
    for point in HANDLES.map(|p| p * size) {
        assert!(old
            .transform_point2(point)
            .abs_diff_eq(moved.transform_point2(point), 0.0001));
    }
    let rotation = Gesture {
        initial: (changed, size),
        start: destination + Vec2::X * 10.,
        mode: Mode::Rotate,
        ..gesture
    };
    let rotated = rotation.transform(destination + Vec2::Y * 10., None);
    assert!((rotated.rotation - t.rotation - std::f32::consts::FRAC_PI_2).abs() < 0.0001);
    assert!(rotated
        .to_affine2(80., 60.)
        .transform_point2(size * rotated.pivot)
        .abs_diff_eq(destination, 0.0001));
}

#[test]
fn free_resize_handles_follow_local_axes_after_skew_flip_and_rotation() {
    let project = Project::from_image("Edges", PixelBuffer::new(80, 60));
    let t = example();
    let size = vec2(80., 60.);
    let m = t.to_affine2(80., 60.);
    for (index, h) in HANDLES.into_iter().enumerate() {
        let opposite = (Vec2::ONE - h) * size;
        let start = m.transform_point2(h * size);
        let g = Gesture {
            before: project.clone(),
            initial: (t, size),
            start,
            mode: Mode::Resize {
                index,
                linked: false,
            },
            references: Default::default(),
        };
        let stretch = vec2(0.4, -0.3);
        let direction = 2. * h - Vec2::ONE;
        let pointer = start + m.transform_vector2(size * stretch * direction);
        let result = g.transform(pointer, None);
        let expected = t.scale * (Vec2::ONE + stretch * direction.abs());
        assert!(result.scale.abs_diff_eq(expected, 0.0001));
        let r = result.to_affine2(80., 60.);
        assert!(r
            .transform_point2(opposite)
            .abs_diff_eq(m.transform_point2(opposite), 0.0001));
        assert!(r.transform_point2(h * size).abs_diff_eq(pointer, 0.0001));
        let collapsed = g.transform(start - m.transform_vector2(size * direction * 2.), None);
        assert!((collapsed.scale.abs() * size).min_element() >= 0.9999);
        assert_eq!(collapsed.scale.signum(), t.scale.signum());
    }
}

#[test]
fn group_stretch_and_skew_compose_with_hidden_members_and_masks() {
    let mut doc = Document::empty("Group", 400, 300);
    let buf = PixelBuffer::filled(80, 60, Rgba8::RED);
    let mut first = Layer::new_raster("First", buf.clone());
    first.transform = example();
    first.mask = Some(buf.clone());
    assert!(first.set_mask_linked(false));
    let mut second = Layer::new_raster("Second", buf.clone());
    second.transform.translation = vec2(84., 140.);
    second.visible = false;
    let mut group = Layer::new_group("Stack");
    group.kind = LayerKind::Group(vec![first.id, second.id]);
    group.mask = Some(buf);
    doc.add_layer(first);
    doc.add_layer(second);
    doc.add_layer(group);
    let initial = frame(&doc).unwrap();
    for scale in [
        vec2(0.5, 1.7),
        vec2(-0.7, 1.3),
        vec2(1.4, -1.8),
        vec2(-1.7, -0.9),
    ] {
        let target = Transform2D {
            scale,
            translation: initial.0.translation,
            ..example()
        };
        let mut after = doc.clone();
        assert!(apply_frame(&mut after, &doc, target, initial));
        let matrix = target.to_affine2(initial.1.x, initial.1.y);
        for (old, new) in doc.layers.iter().zip(&after.layers) {
            assert_eq!(old.transform.pivot, new.transform.pivot);
            assert_eq!(old.kind, new.kind);
            let a = old.transform.to_affine2(80., 60.);
            let b = new.transform.to_affine2(80., 60.);
            for p in HANDLES.map(|h| h * vec2(80., 60.)) {
                let expected =
                    matrix.transform_point2(a.transform_point2(p) - initial.0.translation);
                assert!(b.transform_point2(p).abs_diff_eq(expected, 0.0002));
            }
        }
        assert_eq!(after.layers[0].mask_matrix(), doc.layers[0].mask_matrix());
        assert_ne!(after.layers[2].mask_matrix(), doc.layers[2].mask_matrix());
    }
    doc.layers[1].transform.scale = Vec2::splat(0.00001);
    let mut after = doc.clone();
    let target = Transform2D {
        scale: Vec2::splat(0.05),
        ..initial.0
    };
    assert!(!apply_frame(&mut after, &doc, target, initial));
    assert_eq!(after, doc);
}

#[derive(Default)]
struct Store(String);
impl eframe::Storage for Store {
    fn get_string(&self, _: &str) -> Option<String> {
        Some(self.0.clone())
    }
    fn set_string(&mut self, _: &str, value: String) {
        self.0 = value;
    }
    fn remove_string(&mut self, _: &str) {
        self.0.clear();
    }
    fn flush(&mut self) {}
}

#[test]
fn preset_survives_restart_and_uses_the_destination_pivot_location() {
    let mut settings = Transforms::load(None);
    assert!(settings.linked);
    settings.linked = false;
    settings.edit_pivot = true;
    let source = example();
    settings.presets.push(Preset::capture("  Ridge ", source));
    settings.presets.push(Preset::capture(
        "Invalid",
        Transform2D {
            scale: Vec2::ZERO,
            ..source
        },
    ));
    let mut store = Store::default();
    settings.save(&mut store);
    let restored = Transforms::load(Some(&store));
    assert!(!restored.linked && !restored.edit_pivot);
    assert_eq!(restored.presets.len(), 1);
    assert_eq!(restored.presets[0].name, "Ridge");
    let mut t = Transform2D {
        rotation: -0.4,
        ..Transform2D::new(135., 109.)
    };
    let size = vec2(150., 100.);
    let pivot = source.pivot * size;
    let point = t.to_affine2(size.x, size.y).transform_point2(pivot);
    restored.presets[0].apply(&mut t, size);
    assert_eq!(
        t,
        Transform2D {
            translation: t.translation,
            ..source
        }
    );
    assert!(t
        .to_affine2(size.x, size.y)
        .transform_point2(pivot)
        .abs_diff_eq(point, 0.0001));
}

#[test]
fn custom_pivot_and_skew_round_trip_as_editable_layer_data() {
    let mut p = Project::from_image("Poster", PixelBuffer::filled(80, 60, Rgba8::BLUE));
    p.document.layers[0].transform = example();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("turn.oxy");
    ProjectFile::save_project(&p, &path).unwrap();
    let loaded = ProjectFile::load_project(&path).unwrap();
    assert_eq!(p, loaded);
    assert_eq!(
        p.document.composite(),
        loaded.effects.render(&loaded.document)
    );
}
