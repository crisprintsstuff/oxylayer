use oxylayer_core::{Document, Layer, LayerId, LayerKind, PixelBuffer, Rgba8, StackEdit::*};

fn layers() -> (Document, [LayerId; 4]) {
    let mut doc = Document::empty("Tree", 4, 4);
    let ids = ["A", "B", "C", "D"].map(|name| {
        doc.add_layer(Layer::new_raster(
            name,
            PixelBuffer::filled(4, 4, Rgba8::RED),
        ))
    });
    (doc, ids)
}

#[test]
fn nested_groups_reorder_duplicate_and_detach_with_stable_membership() {
    let (mut doc, [a, b, c, d]) = layers();
    doc.edit_layers(&[a, c], Group).unwrap();
    let inner = doc.selected_layer_id.unwrap();
    assert_eq!(
        doc.layers.iter().map(|l| l.id).collect::<Vec<_>>(),
        [b, a, c, inner, d]
    );
    doc.edit_layers(&[inner, d], Group).unwrap();
    let outer = doc.selected_layer_id.unwrap();
    doc.edit_layers(&[outer], Reorder(b)).unwrap();
    assert_eq!(doc.state(c).unwrap().depth, 2);
    assert_eq!(doc.layers.last().unwrap().id, b);
    doc.edit_layers(&[outer], Duplicate).unwrap();
    let copy = doc.selected_layer_id.unwrap();
    assert_ne!(copy, outer);
    let tree = doc.layer_tree().unwrap();
    assert_eq!(tree.iter().filter(|i| i.included).count(), 5);
    doc.edit_layers(&[outer], Delete).unwrap();
    assert!(doc.find_layer(a).is_none());
    assert_eq!(doc.layer_count(), 6);
    doc.edit_layers(&[copy], Ungroup).unwrap();
    assert_eq!(doc.selected_ids().count(), 2);
    assert!(doc.layer_tree().is_some());
}

#[test]
fn move_members_between_groups_and_prevent_cycles_or_locked_edits() {
    let (mut doc, [a, b, c, d]) = layers();
    doc.edit_layers(&[a, b], Group).unwrap();
    let left = doc.selected_layer_id.unwrap();
    doc.edit_layers(&[c, d], Group).unwrap();
    let right = doc.selected_layer_id.unwrap();
    doc.edit_layers(&[a], MoveInto(right)).unwrap();
    assert_eq!(
        doc.find_layer(right).unwrap().kind,
        LayerKind::Group(vec![c, d, a])
    );
    doc.edit_layers(&[right], MoveInto(left)).unwrap();
    let before = doc.clone();
    assert!(doc.edit_layers(&[left], MoveInto(right)).is_err());
    assert_eq!(doc, before);
    doc.find_layer_mut(left).unwrap().locked = true;
    assert!(!doc.unlocked(c));
    assert!(doc.edit_layers(&[c], MoveOut).is_err());
    doc.find_layer_mut(left).unwrap().locked = false;
    doc.edit_layers(&[a, c], MoveOut).unwrap();
    assert_eq!(
        doc.find_layer(left).unwrap().kind,
        LayerKind::Group(vec![b, right, c, a])
    );
    doc.edit_layers(&[right], MoveOut).unwrap();
    assert_eq!(doc.state(right).unwrap().depth, 0);
    assert_eq!(doc.state(d).unwrap().depth, 1);
}

#[test]
fn parent_visibility_preserves_child_flags_and_ungrouped_appearance() {
    let (mut doc, ids) = layers();
    doc.layers[0].visible = false;
    doc.edit_layers(&ids, Group).unwrap();
    let group = doc.selected_layer_id.unwrap();
    doc.selected_layer_mut().unwrap().visible = false;
    assert_eq!(doc.composite(), PixelBuffer::new(4, 4));
    assert!(doc.layers[1].visible);
    doc.selected_layer_mut().unwrap().visible = true;
    assert!(!doc.layers[0].visible);
    assert_eq!(doc.composite().get_pixel(1, 1), Some(Rgba8::RED));
    doc.selected_layer_mut().unwrap().visible = false;
    doc.edit_layers(&[group], Ungroup).unwrap();
    assert!(doc.layers.iter().all(|l| !l.visible));
}

#[test]
fn inserting_and_deleting_children_updates_only_their_parent() {
    let (mut doc, [a, b, c, d]) = layers();
    doc.edit_layers(&[a, b], Group).unwrap();
    let parent = doc.selected_layer_id.unwrap();
    doc.select_only(Some(a));
    doc.insert_above_selection(Layer::new_text("Title", "Demo", 14.));
    let title = doc.selected_layer_id.unwrap();
    assert_eq!(
        doc.find_layer(parent).unwrap().kind,
        LayerKind::Group(vec![a, title, b])
    );
    doc.edit_layers(&[a, b], Delete).unwrap();
    assert_eq!(
        doc.find_layer(parent).unwrap().kind,
        LayerKind::Group(vec![title])
    );
    assert!(doc.edit_layers(&[title, d], Group).is_err());
    assert!(doc.edit_layers(&[c], Reorder(title)).is_err());
    assert!(doc.layer_tree().is_some());
}

#[test]
fn pasting_above_a_clipped_sibling_preserves_the_whole_stack() {
    let (mut doc, [base, a, b, _]) = layers();
    doc.edit_layers(&[base, a, b], Group).unwrap();
    doc.find_layer_mut(a).unwrap().is_clipping_mask = true;
    doc.find_layer_mut(b).unwrap().is_clipping_mask = true;
    doc.select_only(Some(a));
    doc.insert_above_selection(Layer::new_raster("Clipboard", PixelBuffer::new(1, 1)));
    let pasted = doc.selected_layer_id.unwrap();
    let tree = doc.layer_tree().unwrap();
    let parent = doc.state(base).unwrap().parent;
    assert!(parent.is_some());
    assert_eq!(doc.state(pasted).unwrap().parent, parent);
    for sibling in [a, b] {
        let i = doc.state(sibling).unwrap().clip_base.unwrap();
        assert_eq!(doc.layers[i].id, base);
    }
    assert_eq!(tree.iter().filter(|s| s.selected).count(), 1);
}
