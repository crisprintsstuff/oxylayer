//! Independent placement of selected siblings. A selected group is one item
//! with a contiguous subtree, even when its children are folded or hidden.
mod panel;
#[cfg(test)]
mod tests;

use crate::{arrange::bounds, OxyLayerApp};
use oxylayer_core::{Document, LayerId, LayerInfo};
pub(super) use panel::{Panel, GOLD};
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Default, PartialEq)]
enum Reference {
    #[default]
    Selection,
    Canvas,
    Key(LayerId),
}

#[derive(Clone, Copy)]
enum Action {
    Align(usize),
    Centers,
    EqualGaps,
    Gap(f32),
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Align(_) => "Align layers",
            Self::Centers => "Distribute centers",
            Self::EqualGaps => "Distribute gaps",
            Self::Gap(_) => "Set layer spacing",
        }
    }
}

struct Item {
    id: LayerId,
    members: RangeInclusive<usize>,
    edges: [glam::Vec2; 3],
}

fn item(doc: &Document, tree: &[LayerInfo], index: usize) -> Option<Item> {
    let members = tree[index].first..=index;
    let mut min = glam::Vec2::splat(f32::INFINITY);
    let mut max = glam::Vec2::splat(f32::NEG_INFINITY);
    for layer in &doc.layers[members.clone()] {
        if let Some(size) = layer.size() {
            let [lo, _, hi] = bounds(layer.transform, size);
            if !lo.is_finite() || !hi.is_finite() {
                return None;
            }
            min = min.min(lo);
            max = max.max(hi);
        }
    }
    (min.cmplt(max).all()).then_some(Item {
        id: doc.layers[index].id,
        members,
        edges: [min, min * 0.5 + max * 0.5, max],
    })
}

fn items(doc: &Document, reference: Reference) -> Result<Vec<Item>, &'static str> {
    let tree = doc.layer_tree().ok_or("Invalid layer stack")?;
    let mut result = Vec::new();
    let mut parent = None;
    for (i, state) in tree.iter().enumerate().filter(|(_, s)| s.selected) {
        if *parent.get_or_insert(state.parent) != state.parent {
            return Err("Select layers at the same level");
        }
        let it = item(doc, &tree, i).ok_or("Select artwork or groups with measurable bounds")?;
        if reference != Reference::Key(it.id) && tree[it.members.clone()].iter().any(|s| s.locked) {
            return Err("Unlock the selection or use the locked layer as the key");
        }
        result.push(it);
    }
    if result.len() < 2 || result.len() != doc.selected_ids().count() {
        return Err("Select at least two layers");
    }
    if !tree.iter().any(|s| s.included && s.visible) {
        return Err("Show at least one selected layer");
    }
    Ok(result)
}

struct Placement {
    translations: Vec<(usize, f32)>,
    interval: Option<f64>,
}

// Work from the original bounds and accumulate in double precision. Calculate
// the full plan before changing any layer, so errors leave the document intact.
fn plan(
    doc: &Document,
    reference: Reference,
    axis: usize,
    action: Action,
) -> Result<Placement, &'static str> {
    let mut items = items(doc, reference)?;
    // Spatial order, with stable paint order for coincident centers.
    items.sort_by(|a, b| a.edges[1][axis].total_cmp(&b.edges[1][axis]));
    let key = match reference {
        Reference::Key(id) => Some(
            items
                .iter()
                .position(|it| it.id == id)
                .ok_or("Choose a selected key layer")?,
        ),
        _ => None,
    };
    let canvas = [doc.width, doc.height][axis] as f64;
    let edge = |i: usize, e: usize| items[i].edges[e][axis] as f64;
    let width = |i| edge(i, 2) - edge(i, 0);
    let last = items.len() - 1;
    let mut interval = None;
    let mut delta = vec![0.; items.len()];
    match action {
        Action::Align(e) => {
            let target = if let Some(k) = key {
                edge(k, e)
            } else if reference == Reference::Canvas {
                canvas * e as f64 * 0.5
            } else {
                let lo = items
                    .iter()
                    .map(|it| it.edges[0][axis])
                    .fold(f32::INFINITY, f32::min) as f64;
                let hi = items
                    .iter()
                    .map(|it| it.edges[2][axis])
                    .fold(f32::NEG_INFINITY, f32::max) as f64;
                [lo, (lo + hi) * 0.5, hi][e]
            };
            for (i, d) in delta.iter_mut().enumerate() {
                *d = target - edge(i, e);
            }
        }
        Action::Centers | Action::EqualGaps | Action::Gap(_) => {
            let canvas_span = reference == Reference::Canvas;
            let (start, end) = if canvas_span {
                (0., canvas)
            } else {
                (edge(0, 0), edge(last, 2))
            };
            if let Action::Centers = action {
                let first = start + width(0) * 0.5;
                let step = (end - width(last) * 0.5 - first) / last as f64;
                if step < 0. {
                    return Err("The outer layers do not fit on this axis");
                }
                interval = Some(step);
                for (i, d) in delta.iter_mut().enumerate() {
                    *d = first + step * i as f64 - edge(i, 1);
                }
            } else {
                let total = (0..=last).map(width).sum::<f64>();
                let gap = match action {
                    Action::Gap(px) if px.is_finite() && px >= 0. => px as f64,
                    Action::Gap(_) => return Err("Enter a nonnegative gap"),
                    _ => {
                        let available = end - start - total;
                        if available < -0.0001 {
                            return Err("Not enough room for equal gaps. Set an exact gap to spread the layers.");
                        }
                        available.max(0.) / last as f64
                    }
                };
                interval = Some(gap);
                let mut cursor = if canvas_span {
                    (canvas - total - gap * last as f64) * 0.5
                } else {
                    start
                };
                for (i, d) in delta.iter_mut().enumerate() {
                    *d = cursor - edge(i, 0);
                    cursor += width(i) + gap;
                }
            }
            // Translate the run as a whole to leave an interior key fixed.
            if let Some(k) = key {
                let offset = delta[k];
                for d in &mut delta {
                    *d -= offset;
                }
            }
        }
    }
    let mut translations = Vec::new();
    for (it, d) in items.into_iter().zip(delta) {
        if d.abs() <= 0.0001 {
            continue;
        }
        for index in it.members {
            let layer = &doc.layers[index];
            // A group transform positions its mask. Children are already in
            // canvas space. Unlinked mask placements stay in world space.
            if layer.is_group() && layer.mask.is_none() {
                continue;
            }
            let old = layer.transform.translation[axis];
            let new = (old as f64 + d) as f32;
            if !new.is_finite() {
                return Err("Invalid layer spacing");
            }
            if new != old {
                translations.push((index, new));
            }
        }
    }
    Ok(Placement {
        translations,
        interval,
    })
}

impl OxyLayerApp {
    fn place_selection(&mut self, reference: Reference, axis: usize, action: Action) {
        let placement = match plan(&self.document, reference, axis, action) {
            Err(message) => {
                self.status_message = message.into();
                return;
            }
            Ok(plan) if plan.translations.is_empty() => {
                self.status_message = "Layers already match this placement".into();
                return;
            }
            Ok(plan) => plan,
        };
        let label = action.label();
        self.checkpoint(label);
        for (i, position) in placement.translations {
            self.document.layers[i].transform.translation[axis] = position;
        }
        self.document_changed();
        self.status_message = if let Some(interval) = placement.interval {
            let direction = if axis == 0 { "Horizontal" } else { "Vertical" };
            let measure = if matches!(action, Action::Centers) {
                "center spacing"
            } else {
                "gap"
            };
            format!("{direction} {measure} · {interval:.2} px")
        } else {
            label.into()
        };
    }
}
