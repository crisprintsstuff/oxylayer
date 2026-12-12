use glam::vec2;
use oxylayer_vector::{Command::*, NodeEdit, PathData};

#[test]
fn split_cubic_exactly_and_do_not_mutate_shared_history() {
    let (mut path, offset) = PathData::from_commands(vec![
        Move(vec2(2., 2.)),
        Cubic(vec2(2., 10.), vec2(10., 10.), vec2(10., 2.)),
    ])
    .unwrap();
    let old = path.clone();
    assert_eq!(offset, vec2(2., 2.));
    assert_eq!(path.edit_node(0, NodeEdit::Split), Some(1));
    assert_eq!(
        path.commands[1],
        Cubic(vec2(0., 4.), vec2(2., 6.), vec2(4., 6.))
    );
    assert_eq!(
        path.commands[2],
        Cubic(vec2(6., 6.), vec2(8., 4.), vec2(8., 0.))
    );
    assert_eq!(old.commands.len(), 2);
    assert_eq!(path.edit_node(2, NodeEdit::Split), None);
    path.edit_node(0, NodeEdit::ToggleCurve).unwrap();
    assert!(matches!(path.commands[1], Line(_)));
    path.edit_node(0, NodeEdit::ToggleCurve).unwrap();
    assert!(matches!(path.commands[1], Cubic(..)));
}

#[test]
fn edits_stay_in_their_contour_and_keep_minimum_anchor_count() {
    let (mut path, _) = PathData::from_commands(vec![
        Move(vec2(0., 0.)),
        Line(vec2(10., 0.)),
        Line(vec2(10., 10.)),
        Close,
        Move(vec2(1., 1.)),
        Line(vec2(2., 2.)),
    ])
    .unwrap();
    assert_eq!(path.edit_node(0, NodeEdit::Delete), None);
    assert_eq!(path.edit_node(2, NodeEdit::Split), Some(3));
    assert_eq!(path.commands[3], Line(vec2(5., 5.)));
    assert_eq!(path.edit_node(0, NodeEdit::Delete), Some(0));
    assert_eq!(path.commands[0], Move(vec2(10., 0.)));
    assert_eq!(path.edit_node(4, NodeEdit::Delete), None);
    assert_eq!(path.edit_node(5, NodeEdit::ToggleCurve), None);
    assert!(path.valid());
}
