//! The flat stack is in paint order. A group follows its contiguous children,
//! listing only its direct children, also in paint order. This keeps existing
//! layer IDs and canvas-space transforms stable when grouping and ungrouping.
use crate::{Document, Layer, LayerId, LayerKind};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
pub struct LayerInfo {
    pub first: usize,
    pub parent: Option<usize>,
    /// Closest unclipped sibling below, even when this layer is not clipped.
    pub clip_base: Option<usize>,
    pub depth: usize,
    pub visible: bool,
    pub locked: bool,
    pub selected: bool,
    pub included: bool,
}

impl Layer {
    pub fn is_group(&self) -> bool {
        matches!(self.kind, LayerKind::Group(_))
    }
}

impl Document {
    /// Resolve inheritance and clipping in linear time, rejecting missing, repeated,
    /// cyclic or out-of-order references before any edits or rendering.
    pub fn layer_tree(&self) -> Option<Vec<LayerInfo>> {
        let mut ids = HashSet::new();
        let selection: HashSet<_> = self.selected_ids().collect();
        let mut info: Vec<LayerInfo> = Vec::with_capacity(self.layers.len());
        for (i, l) in self.layers.iter().enumerate() {
            if !ids.insert(l.id) {
                return None;
            }
            let mut first = i;
            if let LayerKind::Group(children) = &l.kind {
                for child in children.iter().rev() {
                    let j = first.checked_sub(1)?;
                    if self.layers[j].id != *child {
                        return None;
                    }
                    info[j].parent = Some(i);
                    first = info[j].first;
                }
            }
            let selected = selection.contains(&l.id);
            info.push(LayerInfo {
                first,
                parent: None,
                clip_base: None,
                depth: 0,
                visible: l.visible,
                locked: l.locked,
                selected,
                included: selected,
            });
        }
        for i in (0..info.len()).rev() {
            if let Some(p) = info[i].parent {
                let parent = info[p];
                let item = &mut info[i];
                item.visible &= parent.visible;
                item.locked |= parent.locked;
                item.included |= parent.included;
                item.depth = parent.depth + 1;
                if item.depth > 32 {
                    return None;
                }
            }
        }
        for i in 0..info.len() {
            // The preceding sibling ends immediately before this subtree.
            if let Some(j) = info[i]
                .first
                .checked_sub(1)
                .filter(|&j| info[j].parent == info[i].parent)
            {
                info[i].clip_base = if self.layers[j].is_clipping_mask {
                    info[j].clip_base
                } else if self.layers[j].is_adjustment() {
                    // An adjustment has no silhouette of its own.
                    None
                } else {
                    Some(j)
                };
            }
        }
        Some(info)
    }

    pub fn selected_ids(&self) -> impl Iterator<Item = LayerId> + '_ {
        self.selected_layer_id
            .into_iter()
            .chain(self.additional_layers.iter().copied())
    }

    pub fn select_only(&mut self, id: Option<LayerId>) {
        self.selected_layer_id = id;
        self.additional_layers.clear();
    }

    pub fn select_layers(&mut self, ids: impl IntoIterator<Item = LayerId>) {
        let mut ids = ids.into_iter();
        self.select_only(ids.next());
        self.additional_layers.extend(ids);
    }

    pub fn state(&self, id: LayerId) -> Option<LayerInfo> {
        let i = self.layers.iter().position(|l| l.id == id)?;
        self.layer_tree().map(|tree| tree[i])
    }

    pub fn unlocked(&self, id: LayerId) -> bool {
        self.state(id).is_some_and(|info| !info.locked)
    }

    /// Insert above the active sibling. Place a new adjustment above the
    /// whole clipping chain so it cannot detach overlays from their base.
    /// Locked groups are never modified by pasting or drawing a new object.
    pub fn insert_above_selection(&mut self, layer: Layer) {
        let Some(mut i) = self
            .layers
            .iter()
            .position(|l| Some(l.id) == self.selected_layer_id)
        else {
            self.add_layer(layer);
            return;
        };
        let Some(tree) = self.layer_tree() else {
            return;
        };
        if layer.is_adjustment() && !layer.is_clipping_mask {
            let base = if self.layers[i].is_clipping_mask {
                tree[i].clip_base
            } else {
                Some(i)
            };
            if let Some(base) = base {
                if let Some(top) = (i + 1..tree.len())
                    .rev()
                    .find(|&j| tree[j].clip_base == Some(base) && self.layers[j].is_clipping_mask)
                {
                    i = top;
                }
            }
        }
        if let Some(p) = tree[i].parent {
            if tree[p].locked {
                self.add_layer(layer);
                return;
            }
            let sibling = self.layers[i].id;
            if let LayerKind::Group(ids) = &mut self.layers[p].kind {
                let pos = ids.iter().position(|id| *id == sibling).unwrap();
                ids.insert(pos + 1, layer.id);
            }
        }
        self.select_only(Some(layer.id));
        self.layers.insert(i + 1, layer);
    }

    // Perform structural edits on whole subtrees. Only direct siblings of
    // the affected parent need to be spliced and have their IDs rebuilt.
    pub fn edit_layers(&mut self, ids: &[LayerId], edit: StackEdit) -> Result<(), &'static str> {
        let tree = self.layer_tree().ok_or("Invalid layer stack")?;
        let set: HashSet<_> = ids.iter().copied().collect();
        let selected: Vec<_> = self
            .layers
            .iter()
            .enumerate()
            .filter_map(|(i, l)| set.contains(&l.id).then_some(i))
            .collect();
        let &top = selected.last().ok_or("Select layers first")?;
        let parent = tree[top].parent;
        if selected.len() != set.len() || selected.iter().any(|&i| tree[i].parent != parent) {
            return Err("Select layers at the same level");
        }
        if parent.is_some_and(|p| tree[p].locked) {
            return Err("Unlock the parent group first");
        }
        if !matches!(edit, StackEdit::Duplicate)
            && selected
                .iter()
                .any(|&i| tree[tree[i].first..=i].iter().any(|l| l.locked))
        {
            return Err("Unlock the selected layers and their members first");
        }
        if matches!(edit, StackEdit::MoveInto(_) | StackEdit::MoveOut) {
            return self.reparent(&tree, &selected, parent, edit);
        }
        let start = parent.map_or(0, |p| tree[p].first);
        let end = parent.unwrap_or(self.layers.len());
        let siblings: Vec<_> = (start..end).filter(|&i| tree[i].parent == parent).collect();
        let mut focus = Vec::new();
        let mut result = Vec::new();
        let block = |i: usize| &self.layers[tree[i].first..=i];
        let mut roots = Vec::new();
        let mut append = |layers: &[Layer]| {
            roots.push(layers.last().unwrap().id);
            result.extend_from_slice(layers);
        };
        match edit {
            StackEdit::MoveInto(_) | StackEdit::MoveOut => unreachable!(),
            StackEdit::Group => {
                if selected.len() < 2 {
                    return Err("Select at least two layers");
                }
                if selected
                    .iter()
                    .any(|&i| tree[tree[i].first..=i].iter().any(|t| t.depth >= 32))
                {
                    return Err("Group nesting limit reached");
                }
                let mut group = Layer::new_group("Group");
                group.kind =
                    LayerKind::Group(selected.iter().map(|&i| self.layers[i].id).collect());
                focus.push(group.id);
                for i in siblings {
                    if i == top {
                        let mut members: Vec<_> = selected
                            .iter()
                            .flat_map(|&j| block(j).iter().cloned())
                            .collect();
                        members.push(group.clone());
                        append(&members);
                    } else if !set.contains(&self.layers[i].id) {
                        append(block(i));
                    }
                }
            }
            StackEdit::Ungroup => {
                let LayerKind::Group(members) = &self.layers[top].kind else {
                    return Err("Select one group");
                };
                if selected.len() != 1 {
                    return Err("Select one group");
                }
                focus.extend(members.iter().rev().copied());
                for i in siblings {
                    if i == top {
                        for (j, info) in tree.iter().enumerate().take(i).skip(tree[i].first) {
                            if info.parent == Some(i) {
                                let mut child = block(j).to_vec();
                                child.last_mut().unwrap().visible &= self.layers[i].visible;
                                append(&child);
                            }
                        }
                    } else {
                        append(block(i));
                    }
                }
            }
            StackEdit::Duplicate => {
                for i in siblings {
                    append(block(i));
                    if i == top {
                        for &j in &selected {
                            let mut copies = block(j).to_vec();
                            let mut remap = HashMap::new();
                            for layer in &mut copies {
                                let id = LayerId::new();
                                remap.insert(layer.id, id);
                                layer.id = id;
                                if let LayerKind::Group(children) = &mut layer.kind {
                                    for child in children {
                                        *child = remap[child];
                                    }
                                }
                            }
                            let root = copies.last_mut().unwrap();
                            root.name.push_str(" copy");
                            focus.push(root.id);
                            append(&copies);
                        }
                    }
                }
                focus.reverse();
            }
            StackEdit::Delete => {
                for i in siblings {
                    if !set.contains(&self.layers[i].id) {
                        append(block(i));
                    }
                }
            }
            StackEdit::Reorder(target) => {
                let dest = siblings
                    .iter()
                    .copied()
                    .find(|&i| self.layers[i].id == target)
                    .ok_or("Drag within the same group")?;
                if set.contains(&target) {
                    return Err("Choose a different drop target");
                }
                for i in siblings {
                    if i == dest && top < dest {
                        append(block(i));
                    }
                    if i == dest {
                        for &j in &selected {
                            append(block(j));
                        }
                    }
                    if !set.contains(&self.layers[i].id) && (i != dest || top > dest) {
                        append(block(i));
                    }
                }
                focus.extend_from_slice(ids);
            }
        }
        if focus.is_empty() {
            focus.extend(
                roots
                    .last()
                    .copied()
                    .or_else(|| parent.map(|p| self.layers[p].id)),
            );
        }
        if let Some(p) = parent {
            self.layers[p].kind = LayerKind::Group(roots);
        }
        self.layers.splice(start..end, result);
        self.select_layers(focus);
        Ok(())
    }

    /// Validate the entire destination before detaching any subtree. The
    /// destination header may move as we detach, so retain its ID.
    fn reparent(
        &mut self,
        tree: &[LayerInfo],
        selected: &[usize],
        parent: Option<usize>,
        edit: StackEdit,
    ) -> Result<(), &'static str> {
        let moving_in = matches!(edit, StackEdit::MoveInto(_));
        let target = match edit {
            StackEdit::MoveInto(id) => self
                .layers
                .iter()
                .position(|l| l.id == id && l.is_group())
                .ok_or("Choose a group")?,
            StackEdit::MoveOut => parent.ok_or("Already at the top level")?,
            _ => unreachable!(),
        };
        if tree[target].locked {
            return Err("Unlock the destination first");
        }
        let new_depth = tree[target].depth + usize::from(moving_in);
        for &i in selected {
            if (tree[i].first..=i).contains(&target) {
                return Err("A group cannot contain itself");
            }
            if tree[tree[i].first..=i]
                .iter()
                .any(|n| n.depth - tree[i].depth + new_depth > 32)
            {
                return Err("Group nesting limit reached");
            }
        }
        let target_id = self.layers[target].id;
        let members: Vec<_> = selected.iter().map(|&i| self.layers[i].id).collect();
        if let Some(p) = parent {
            let ids: HashSet<_> = members.iter().copied().collect();
            if let LayerKind::Group(children) = &mut self.layers[p].kind {
                children.retain(|id| !ids.contains(id));
            }
        }
        if moving_in {
            if let LayerKind::Group(children) = &mut self.layers[target].kind {
                children.extend_from_slice(&members);
            }
        } else if let Some(grandparent) = tree[target].parent {
            if let LayerKind::Group(children) = &mut self.layers[grandparent].kind {
                let pos = children.iter().position(|id| *id == target_id).unwrap() + 1;
                children.splice(pos..pos, members.iter().copied());
            }
        }
        let mut moving = Vec::new();
        let mut ranges = selected.iter().map(|&i| tree[i].first..=i).peekable();
        let mut kept = Vec::with_capacity(self.layers.len());
        for (i, layer) in self.layers.drain(..).enumerate() {
            if ranges.peek().is_some_and(|range| range.contains(&i)) {
                moving.push(layer);
                if ranges.peek().is_some_and(|range| *range.end() == i) {
                    ranges.next();
                }
            } else {
                kept.push(layer);
            }
        }
        let at = kept.iter().position(|l| l.id == target_id).unwrap() + usize::from(!moving_in);
        kept.splice(at..at, moving);
        self.layers = kept;
        self.select_layers(members.into_iter().rev());
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub enum StackEdit {
    Group,
    Ungroup,
    Duplicate,
    Delete,
    Reorder(LayerId),
    MoveInto(LayerId),
    MoveOut,
}
