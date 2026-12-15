//! All comparisons are in document pixels. Project the final guides only at paint time.
use super::{bounds, canvas_size};
use crate::layout::Targets;
use glam::Vec2;
use oxylayer_core::{Document, Transform2D};

mod paint;
#[cfg(test)]
mod tests;

// Minimum, center and maximum of a layer's transformed corners.
type Bounds = [Vec2; 3];

#[derive(Default)]
pub(super) struct References {
    layers: Vec<Bounds>,
}

impl References {
    // Text layout and the layer tree can be expensive. Stationary bounds
    // remain fixed for the full gesture, including when Alt is held.
    pub fn new(doc: &Document) -> Self {
        let mut tree = doc.layer_tree().unwrap_or_default();
        let mut layers = Vec::new();
        for i in (0..tree.len()).rev() {
            let layer = &doc.layers[i];
            tree[i].visible &= layer.opacity > 0. && tree[i].parent.is_none_or(|p| tree[p].visible);
            if tree[i].visible && !tree[i].included {
                if let Some(size) = layer.size() {
                    layers.push(bounds(layer.transform, size));
                }
            }
        }
        layers.reverse();
        Self { layers }
    }

    // Visit the same targets for magnetic movement and for the final readout.
    // Each candidate includes its extent along the opposite axis.
    fn alignments(
        &self,
        doc: &Document,
        moving: Bounds,
        targets: Targets,
        mut visit: impl FnMut(usize, f32, f32, Bounds),
    ) {
        let size = canvas_size(doc);
        let canvas = [Vec2::ZERO, size * 0.5, size];
        for other in std::iter::once(&canvas).chain(&self.layers) {
            for edge in moving {
                for &target in other {
                    for axis in 0..2 {
                        visit(axis, edge[axis], target[axis], *other);
                    }
                }
            }
        }
        for edge in moving {
            if targets.guides {
                for &guide in &doc.guides {
                    let axis = guide.axis();
                    if (0.0..=size[axis]).contains(&guide.position) {
                        visit(axis, edge[axis], guide.position, canvas);
                    }
                }
            }
            if let Some(step) = targets.grid {
                for axis in 0..2 {
                    let target = (edge[axis] / step).round() * step;
                    if (0.0..=size[axis]).contains(&target) {
                        visit(axis, edge[axis], target, canvas);
                    }
                }
            }
        }
    }

    pub fn snap(
        &self,
        doc: &Document,
        t: &mut Transform2D,
        size: Vec2,
        threshold: f32,
        targets: Targets,
    ) {
        let moving = bounds(*t, size);
        let mut best = Vec2::splat(threshold);
        self.alignments(doc, moving, targets, |axis, edge, target, _| {
            let delta = target - edge;
            if delta.abs() < best[axis].abs() {
                best[axis] = delta;
            }
        });
        if targets.smart {
            for axis in 0..2 {
                let spacing = self.spacing(moving, axis);
                if let Some(pair) = spacing.pair {
                    if pair.delta.abs() < best[axis].abs() {
                        best[axis] = pair.delta;
                    }
                }
            }
        }
        t.translation += Vec2::select(best.abs().cmplt(Vec2::splat(threshold)), best, Vec2::ZERO);
    }

    // Find the closest non-overlapping box on each side that shares a row
    // or column with this one. Do not compare unrelated diagonal objects.
    fn neighbors(&self, moving: Bounds, axis: usize) -> [Option<Bounds>; 2] {
        let mut result = [None, None];
        let mut distance = [f32::INFINITY; 2];
        let cross = 1 - axis;
        for &other in &self.layers {
            if moving[0][cross] >= other[2][cross] || moving[2][cross] <= other[0][cross] {
                continue;
            }
            let gaps = [
                moving[0][axis] - other[2][axis],
                other[0][axis] - moving[2][axis],
            ];
            for side in 0..2 {
                if gaps[side] >= 0. && gaps[side] < distance[side] {
                    result[side] = Some(other);
                    distance[side] = gaps[side];
                }
            }
        }
        result
    }

    fn spacing(&self, moving: Bounds, axis: usize) -> Spacing {
        let neighbors = self.neighbors(moving, axis);
        let gaps = [
            neighbors[0].map(|other| Gap::between(other, moving, axis)),
            neighbors[1].map(|other| Gap::between(moving, other, axis)),
        ];
        let mut spacing = Spacing { gaps, pair: None };
        // Center between neighbors. Moving one pixel closes the difference by two.
        if let [Some(left), Some(right)] = gaps {
            spacing.consider(left, right, (right.width() - left.width()) * 0.5);
        }
        // Extend an existing run on either end. Restrict the search to the
        // shared band of the first two objects. No all-pairs search is needed.
        for side in 0..2 {
            let (Some(mut near), Some(gap)) = (neighbors[side], gaps[side]) else {
                continue;
            };
            near[0][1 - axis] = gap.low;
            near[2][1 - axis] = gap.high;
            if let Some(far) = self.neighbors(near, axis)[side] {
                let existing = if side == 0 {
                    Gap::between(far, near, axis)
                } else {
                    Gap::between(near, far, axis)
                };
                let delta = (existing.width() - gap.width()) * if side == 0 { 1. } else { -1. };
                if existing.width() > 0.
                    && gaps[1 - side]
                        .is_none_or(|opposite| existing.width() <= gap.width() + opposite.width())
                {
                    spacing.consider(existing, gap, delta);
                }
            }
        }
        spacing
    }
}

#[derive(Clone, Copy)]
struct Gap {
    start: f32,
    end: f32,
    low: f32,
    high: f32,
}

impl Gap {
    fn between(a: Bounds, b: Bounds, axis: usize) -> Self {
        let cross = 1 - axis;
        Self {
            start: a[2][axis],
            end: b[0][axis],
            low: a[0][cross].max(b[0][cross]),
            high: a[2][cross].min(b[2][cross]),
        }
    }

    fn width(self) -> f32 {
        self.end - self.start
    }
}

struct Pair {
    gaps: [Gap; 2],
    delta: f32,
}

struct Spacing {
    gaps: [Option<Gap>; 2],
    pair: Option<Pair>,
}

impl Spacing {
    fn consider(&mut self, a: Gap, b: Gap, delta: f32) {
        let low = a.low.max(b.low);
        let high = a.high.min(b.high);
        if low < high
            && self
                .pair
                .as_ref()
                .is_none_or(|p| delta.abs() < p.delta.abs())
        {
            self.pair = Some(Pair {
                gaps: [Gap { low, high, ..a }, Gap { low, high, ..b }],
                delta,
            });
        }
    }
}
