use crate::{ActiveTool, OxyLayerApp};
use oxylayer_core::{Document, LayerId, LayerInfo, LayerKind, StackEdit};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Browser {
    pub alignment: crate::alignment::Panel,
    pub query: String,
    pub folded: HashSet<LayerId>,
    pub focus: bool,
}

impl Browser {
    pub fn rows(&self, doc: &Document, tree: &[LayerInfo]) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        let mut rows = Vec::new();
        let mut hidden = vec![false; tree.len()];
        for i in (0..tree.len()).rev() {
            let layer = &doc.layers[i];
            hidden[i] = tree[i]
                .parent
                .is_some_and(|p| hidden[p] || self.folded.contains(&doc.layers[p].id));
            let kind = match &layer.kind {
                LayerKind::Group(_) => "group",
                LayerKind::Adjustment => "adjustment",
                LayerKind::Fill(f) if f.tile.is_some() => "fill image pattern",
                LayerKind::Fill(f) if f.style.pattern.is_some() => "fill pattern",
                LayerKind::Fill(f) if f.style.gradient.is_some() => "fill gradient",
                LayerKind::Fill(_) => "fill solid",
                LayerKind::Text(_) => "text",
                LayerKind::Raster(_) => "image raster",
                LayerKind::Shape(s) if matches!(s.shape, oxylayer_vector::VectorShape::Path(_)) => {
                    "path shape"
                }
                LayerKind::Shape(_) => "shape",
            };
            let show = if q.is_empty() {
                !hidden[i]
            } else {
                layer.name.to_lowercase().contains(&q) || kind.contains(&q)
            };
            if show {
                rows.push(i);
            }
        }
        rows
    }
}

impl OxyLayerApp {
    pub(super) fn reveal_layer(&mut self, id: LayerId) {
        let Some(tree) = self.document.layer_tree() else {
            return;
        };
        let Some(mut index) = self.document.layers.iter().position(|l| l.id == id) else {
            return;
        };
        while let Some(p) = tree[index].parent {
            self.browser.folded.remove(&self.document.layers[p].id);
            index = p;
        }
    }

    pub(super) fn toggle_selection(&mut self, id: LayerId) {
        let Some(info) = self.document.state(id) else {
            return;
        };
        let mut selected: Vec<_> = self.document.selected_ids().collect();
        if let Some(i) = selected.iter().position(|x| *x == id) {
            selected.remove(i);
        } else {
            if selected
                .first()
                .and_then(|x| self.document.state(*x))
                .is_some_and(|s| s.parent != info.parent)
            {
                selected.clear();
            }
            selected.insert(0, id);
        }
        self.document.select_layers(selected);
        self.select.editing = None;
        if !self.document.additional_layers.is_empty() {
            self.choose_tool(ActiveTool::Arrange);
        }
    }

    pub(super) fn select_row(
        &mut self,
        id: LayerId,
        rows: &[usize],
        tree: &[LayerInfo],
        mods: eframe::egui::Modifiers,
    ) {
        if mods.shift {
            let start = rows
                .iter()
                .position(|&i| Some(self.document.layers[i].id) == self.document.selected_layer_id);
            let end = rows.iter().position(|&i| self.document.layers[i].id == id);
            if let (Some(a), Some(b)) = (start, end) {
                let parent = tree[rows[a]].parent;
                if tree[rows[b]].parent == parent {
                    let mut ids: Vec<_> = rows[a.min(b)..=a.max(b)]
                        .iter()
                        .filter(|&&i| tree[i].parent == parent)
                        .map(|&i| self.document.layers[i].id)
                        .collect();
                    if a > b {
                        ids.reverse();
                    }
                    self.document.select_layers(ids);
                    self.select.editing = None;
                    self.choose_tool(ActiveTool::Arrange);
                    return;
                }
            }
        }
        if mods.command {
            self.toggle_selection(id);
        } else {
            self.layer_action(id, crate::layer_ui::Action::Select);
        }
    }

    pub(super) fn stack_edit(&mut self, id: LayerId, edit: StackEdit) {
        let mut ids: Vec<_> = self.document.selected_ids().collect();
        if !ids.contains(&id) {
            ids = vec![id];
        }
        let before = self.snapshot();
        if let Err(message) = self.document.edit_layers(&ids, edit) {
            self.status_message = message.into();
            return;
        }
        let label = match edit {
            StackEdit::Group => "Group layers",
            StackEdit::Ungroup => "Ungroup layers",
            StackEdit::Duplicate => "Duplicate layers",
            StackEdit::Delete => "Delete layers",
            StackEdit::Reorder(_) => "Reorder layers",
            StackEdit::MoveInto(_) => "Move into group",
            StackEdit::MoveOut => "Move out of group",
        };
        self.history.push_named(&before, label);
        self.layer_rename = None;
        self.select.editing = None;
        if matches!(edit, StackEdit::Group | StackEdit::Ungroup) {
            self.browser.query.clear();
            self.choose_tool(ActiveTool::Arrange);
        }
        if matches!(edit, StackEdit::Delete) {
            self.thumbnails.clear();
            self.mask_previews.clear();
        }
        if let Some(id) = self.document.selected_layer_id {
            self.reveal_layer(id);
        }
        self.status_message = label.into();
        self.document_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{arrange, layer_ui::Action};
    use glam::Vec2;
    use oxylayer_core::{Layer, PixelBuffer, Rgba8};
    use oxylayer_io::Project;

    #[test]
    fn range_and_toggle_group_history_search_and_rename() {
        let mut app = OxyLayerApp::new(None);
        let tree = app.document.layer_tree().unwrap();
        let rows = app.browser.rows(&app.document, &tree);
        let ids: Vec<_> = app.document.layers.iter().map(|l| l.id).collect();
        app.document.select_only(Some(ids[0]));
        app.select_row(ids[2], &rows, &tree, eframe::egui::Modifiers::SHIFT);
        assert_eq!(app.document.selected_ids().count(), 3);
        app.toggle_selection(ids[1]);
        app.stack_edit(ids[2], StackEdit::Group);
        let group = app.document.selected_layer_id.unwrap();
        app.layer_action(group, Action::Fold);
        let tree = app.document.layer_tree().unwrap();
        assert_eq!(app.browser.rows(&app.document, &tree).len(), 3);
        app.browser.query = "RASTER".into();
        assert_eq!(app.browser.rows(&app.document, &tree).len(), 4);
        app.layer_action(ids[3], Action::Rename);
        assert!(app.browser.folded.contains(&group));
        app.travel_history(false);
        assert_eq!(app.document.selected_ids().count(), 2);
        assert!(!app.has_unsaved_changes());
        app.travel_history(true);
        assert_eq!(app.document.selected_layer_id, Some(ids[3]));
    }

    #[test]
    fn shared_transform_handles_flips_rotation_custom_pivots_and_locks() {
        let mut app = OxyLayerApp::new(None);
        let buf = PixelBuffer::filled(10, 12, Rgba8::BLUE);
        app.replace_project(Project::from_image("frame", buf.clone()), None);
        let a = app.document.selected_layer_id.unwrap();
        let b = app.document.add_layer(Layer::new_raster("Second", buf));
        let t = &mut app.document.layers[1].transform;
        t.translation = Vec2::new(12., 20.);
        t.rotation = 0.34;
        t.pivot = Vec2::new(0.2, 0.6);
        t.scale = Vec2::new(0.8, -1.2);
        app.document.select_layers([a, b]);
        app.stack_edit(a, StackEdit::Group);
        let before = app.document.clone();
        let initial = arrange::frame(&before).unwrap();
        let mut t = initial.0;
        t.translation += Vec2::new(7., 9.);
        t.scale = Vec2::new(-1.75, 1.75);
        t.rotation = 0.75;
        arrange::apply_frame(&mut app.document, &before, t, initial);
        for id in [a, b] {
            let old = before
                .find_layer(id)
                .unwrap()
                .transform
                .to_affine2(10., 12.);
            let new = app
                .document
                .find_layer(id)
                .unwrap()
                .transform
                .to_affine2(10., 12.);
            for p in [Vec2::ZERO, Vec2::new(3., 5.), Vec2::new(10., 12.)] {
                let expected = t
                    .to_affine2(initial.1.x, initial.1.y)
                    .transform_point2(old.transform_point2(p) - initial.0.translation);
                assert!(expected.abs_diff_eq(new.transform_point2(p), 0.0001));
            }
        }
        app.document = before;
        app.nudge(Vec2::X);
        assert_eq!(
            app.document.layers[1].transform.translation,
            Vec2::new(13., 20.)
        );
        app.travel_history(false);
        assert_eq!(
            app.document.layers[1].transform.translation,
            Vec2::new(12., 20.)
        );
        app.document.layers[0].locked = true;
        assert!(arrange::frame(&app.document).is_none());
        app.document.selected_layer_mut().unwrap().locked = true;
        assert!(arrange::hit(&app.document, Vec2::ONE).is_none());
    }
}
