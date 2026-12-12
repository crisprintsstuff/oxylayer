use super::*;
use oxylayer_core::{StackEdit, Transform2D};
use oxylayer_vector::Boolean;

impl OxyLayerApp {
    pub(crate) fn boolean_controls(&mut self, ui: &mut egui::Ui) {
        if self.document.selected_ids().count() != 2
            || !self.document.selected_ids().all(|id| {
                self.document
                    .find_layer(id)
                    .is_some_and(|l| matches!(l.kind, LayerKind::Shape(_)))
            })
        {
            return;
        }
        ui.strong("Combine shapes");
        ui.horizontal_wrapped(|ui| {
            for (label, op) in [
                ("Union", Boolean::Union),
                ("Subtract", Boolean::Subtract),
                ("Intersect", Boolean::Intersect),
                ("Exclude", Boolean::Exclude),
            ] {
                if ui.button(label).clicked() {
                    if let Err(reason) = self.combine(op) {
                        self.status_message = reason.into();
                    }
                }
            }
        });
        ui.weak("Keeps the lower layer’s style. Subtract cuts the upper shape out of it.");
        ui.separator();
    }

    fn combine(&mut self, op: Boolean) -> Result<(), &'static str> {
        let doc = &self.document;
        let tree = doc.layer_tree().ok_or("Invalid layer stack")?;
        let mut layers = doc.layers.iter().zip(tree).filter(|(_, s)| s.selected);
        let invalid = "Select two visible, unlocked shapes at the same level";
        let (lower, a) = layers.next().ok_or(invalid)?;
        let (upper, b) = layers.next().ok_or(invalid)?;
        if layers.next().is_some()
            || a.parent != b.parent
            || a.locked
            || b.locked
            || !a.visible
            || !b.visible
        {
            return Err(invalid);
        }
        let shape = |l: &Layer| {
            if !matches!(l.kind, LayerKind::Shape(_)) || l.is_clipping_mask || l.mask.is_some() {
                return Err("Choose two shape layers without masks or clipping");
            }
            let d = l.drawing().ok_or(invalid)?;
            let matrix = l.transform.to_affine2(d.size.x, d.size.y);
            Ok((d, matrix))
        };
        let (first, m1) = shape(lower)?;
        let (second, m2) = shape(upper)?;
        let (path, origin) = op.combine((&first, m1), (&second, m2))?;
        let mut result = lower.clone();
        let LayerKind::Shape(s) = &mut result.kind else {
            return Err(invalid);
        };
        s.shape = VectorShape::Path(path);
        result.name = format!("{op:?}");
        result.transform = Transform2D {
            translation: origin - s.drawing().offset,
            ..Default::default()
        };
        let (id, remove) = (lower.id, upper.id);
        let before = self.snapshot();
        self.document.edit_layers(&[remove], StackEdit::Delete)?;
        *self.document.find_layer_mut(id).unwrap() = result;
        self.history.push_named(&before, "Combine shapes");
        self.thumbnails.remove(&id);
        self.thumbnails.remove(&remove);
        self.edit_design(id);
        self.document_changed();
        Ok(())
    }

    pub(super) fn convert_path(&mut self) {
        let Some(layer) = self
            .document
            .selected_layer()
            .filter(|l| self.document.unlocked(l.id))
        else {
            return;
        };
        let (color, style) = match &layer.kind {
            LayerKind::Shape(s) => (s.color, s.style.clone()),
            LayerKind::Text(t) => (t.color, t.style.clone()),
            _ => return,
        };
        let Some(path) = layer.drawing().and_then(|d| d.editable_path()) else {
            self.status_message = "No outlines or path limits exceeded".into();
            return;
        };
        let id = layer.id;
        self.checkpoint("Convert to path");
        self.document.selected_layer_mut().unwrap().kind = LayerKind::Shape(ShapeData {
            shape: VectorShape::Path(path),
            color,
            style,
        });
        self.thumbnails.remove(&id);
        self.edit_design(id);
        self.document_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    use oxylayer_core::Document;

    fn editor() -> OxyLayerApp {
        let mut app = OxyLayerApp::new(None);
        let mut doc = Document::empty("boolean", 40, 24);
        let a = doc.add_layer(Primitive::Rectangle.layer(vec2(24., 20.)));
        let b = doc.add_layer(Primitive::Ellipse.layer(vec2(20., 20.)));
        doc.layers[1].transform.translation = vec2(14., 0.);
        doc.layers[1].transform.scale.x = -1.;
        doc.select_layers([b, a]);
        app.document = doc;
        app
    }

    #[test]
    fn booleans_use_paint_order_and_keep_curves() {
        for (op, expected) in [
            (Boolean::Union, [true, true, true]),
            (Boolean::Intersect, [false, true, false]),
            (Boolean::Subtract, [true, false, false]),
            (Boolean::Exclude, [true, false, true]),
        ] {
            let mut app = editor();
            let original = app.document.clone();
            app.combine(op).unwrap();
            assert_eq!(app.document.layers.len(), 1);
            let img = app.document.composite();
            assert_eq!(
                [6, 20, 28].map(|x| img.get_pixel(x, 10).unwrap().a > 128),
                expected
            );
            let LayerKind::Shape(ShapeData {
                shape: VectorShape::Path(ref path),
                ..
            }) = app.document.layers[0].kind
            else {
                panic!()
            };
            assert!(path
                .commands
                .iter()
                .any(|c| matches!(c, oxylayer_vector::Command::Cubic(..))));
            app.travel_history(false);
            assert_eq!(app.document, original);
        }
    }

    #[test]
    fn empty_or_locked_operations_leave_layers_and_undo_untouched() {
        let mut app = editor();
        app.document.layers[1].transform.translation.x = 28.;
        let before = app.document.clone();
        assert!(app.combine(Boolean::Intersect).is_err());
        assert_eq!(app.document, before);
        app.document.layers[1].locked = true;
        assert!(app.combine(Boolean::Union).is_err());
        assert!(!app.history.can_undo());
    }

    #[test]
    fn convert_primitive_preserves_placement_and_group_membership() {
        let mut app = editor();
        let ids: Vec<_> = app.document.selected_ids().collect();
        app.document.edit_layers(&ids, StackEdit::Group).unwrap();
        app.document.select_only(Some(ids[0]));
        let before = app.document.composite();
        app.convert_path();
        assert_eq!(app.document.composite(), before);
        app.document.select_layers(ids);
        app.combine(Boolean::Subtract).unwrap();
        assert_eq!(app.document.layer_tree().unwrap()[0].parent, Some(1));
    }
}
