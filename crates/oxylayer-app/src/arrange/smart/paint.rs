use super::{canvas_size, Bounds, Gap, References, Targets};
use crate::view_ui::Projection;
use eframe::egui::{self, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind};
use glam::Vec2;
use oxylayer_core::Document;

const ALIGN: Color32 = Color32::from_rgb(255, 91, 174);
const MATCH: Color32 = Color32::from_rgb(90, 244, 204);
const DISTANCE: Color32 = Color32::from_rgb(255, 213, 132);
const EPS: f32 = 0.001;

fn point(axis: usize, along: f32, across: f32) -> Vec2 {
    if axis == 0 {
        Vec2::new(along, across)
    } else {
        Vec2::new(across, along)
    }
}

fn line(painter: &Painter, points: [Pos2; 2], color: Color32) {
    painter.line_segment(points, Stroke::new(2.5, Color32::from_black_alpha(115)));
    painter.line_segment(points, Stroke::new(1.2, color));
}

impl References {
    pub(in crate::arrange) fn draw(
        &self,
        painter: &Painter,
        view: Projection,
        moving: Bounds,
        doc: &Document,
        targets: Targets,
        handles: impl Iterator<Item = Pos2>,
    ) {
        // Prefer the shared center over drawing three parallel lines for
        // identically sized layers. Extend each line across all matching layers.
        let mut lines: [Option<(f32, f32, f32)>; 2] = [None; 2];
        self.alignments(doc, moving, targets, |axis, edge, target, other| {
            if (edge - target).abs() > EPS {
                return;
            }
            let cross = 1 - axis;
            let mut lo = moving[0][cross].min(other[0][cross]);
            let mut hi = moving[2][cross].max(other[2][cross]);
            if let Some((value, a, b)) = lines[axis] {
                if (value - edge).abs() <= EPS {
                    lo = lo.min(a);
                    hi = hi.max(b);
                } else if (edge - moving[1][axis]).abs() > EPS {
                    return;
                }
            }
            lines[axis] = Some((edge, lo, hi));
        });
        for (axis, item) in lines.into_iter().enumerate() {
            if let Some((value, lo, hi)) = item {
                let pad = 7. / view.zoom;
                line(
                    painter,
                    [lo - pad, hi + pad].map(|v| view.screen(point(axis, value, v))),
                    ALIGN,
                );
            }
        }
        let mut avoid = Vec::with_capacity(13);
        avoid.extend(handles.map(|p| Rect::from_center_size(p, egui::Vec2::splat(12.))));
        for axis in 0..2 {
            let spacing = self.spacing(moving, axis);
            let mut measure = |gap: Gap, color| gap.draw(painter, view, axis, color, &mut avoid);
            if let Some(pair) = spacing.pair.filter(|pair| pair.delta.abs() <= EPS) {
                for gap in pair.gaps {
                    measure(gap, MATCH);
                }
            } else if spacing.gaps.iter().any(Option::is_some) {
                for gap in spacing.gaps.into_iter().flatten() {
                    measure(gap, DISTANCE);
                }
            } else {
                // With no neighbors, show the closest inside canvas margin,
                // or both when the selection is centered.
                let size = canvas_size(doc);
                let margin = |start, end| Gap {
                    start,
                    end,
                    low: moving[0][1 - axis].max(0.),
                    high: moving[2][1 - axis].min(size[1 - axis]),
                };
                let a = margin(0., moving[0][axis]);
                let b = margin(moving[2][axis], size[axis]);
                if a.width() >= 0. && b.width() >= 0. {
                    if (a.width() - b.width()).abs() <= EPS {
                        measure(a, MATCH);
                        measure(b, MATCH);
                    } else {
                        measure(if a.width() < b.width() { a } else { b }, DISTANCE);
                    }
                }
            }
        }
    }
}

impl Gap {
    fn draw(
        self,
        painter: &Painter,
        view: Projection,
        axis: usize,
        color: Color32,
        avoid: &mut Vec<Rect>,
    ) {
        if self.width() <= EPS || self.low >= self.high {
            return;
        }
        let cross = self.low + 0.72 * (self.high - self.low);
        let [a, b] = [self.start, self.end].map(|x| view.screen(point(axis, x, cross)));
        let normal = (b - a).normalized().rot90();
        line(painter, [a, b], color);
        for p in [a, b] {
            line(painter, [p - normal * 4., p + normal * 4.], color);
        }
        let width = self.width();
        let value = if (width.round() - width).abs() < 0.005 {
            format!("{width:.0} px")
        } else {
            format!("{width:.2} px")
        };
        let galley = painter.layout_no_wrap(value, FontId::monospace(11.), color);
        let size = galley.size() + egui::vec2(12., 6.);
        let midpoint = a.lerp(b, 0.5);
        // Prefer the outside of the measurement, away from center guides.
        // Allow a little more clearance near a rotation or resize handle.
        let outward = if axis == 0 { -normal } else { normal };
        let offset = outward * (size.dot(normal.abs()) * 0.5 + 5.);
        let farther = offset + outward * 12.;
        for shift in [offset, -offset, farther, -farther] {
            let center = midpoint + shift;
            let rect = Rect::from_center_size(center, size);
            if painter.clip_rect().contains_rect(rect)
                && !avoid.iter().any(|r| r.intersects(rect.expand(2.)))
            {
                avoid.push(rect);
                painter.rect(
                    rect,
                    4.,
                    Color32::from_rgb(26, 25, 34),
                    Stroke::new(1., color),
                    StrokeKind::Inside,
                );
                painter.galley(rect.min + egui::vec2(6., 3.), galley, color);
                break;
            }
        }
    }
}
