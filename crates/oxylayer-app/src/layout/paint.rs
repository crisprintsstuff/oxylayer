use super::*;
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Stroke};
use glam::Vec2;

const CYAN: Color32 = Color32::from_rgb(48, 219, 244);
const ACTIVE: Color32 = Color32::from_rgb(255, 192, 87);

fn segment(view: Projection, size: Vec2, guide: Guide) -> [Pos2; 2] {
    let axis = guide.axis();
    let mut a = Vec2::ZERO;
    a[axis] = guide.position;
    let mut b = size;
    b[axis] = guide.position;
    [view.screen(a), view.screen(b)]
}

fn grid(painter: &Painter, view: Projection, size: Vec2, options: Options) {
    let (step, divisions) = options.grid_step(view.zoom);
    // Bound iteration to the clip rectangle in document space, even at 6400%.
    let clip = painter.clip_rect();
    let mut min = size;
    let mut max = Vec2::ZERO;
    for corner in [
        clip.left_top(),
        clip.right_top(),
        clip.left_bottom(),
        clip.right_bottom(),
    ] {
        let point = view.world(corner);
        min = min.min(point);
        max = max.max(point);
    }
    for axis in 0..2 {
        let first = ((min[axis] / step).ceil() as u32).max(1);
        let last = (max[axis] / step).floor() as u32;
        for i in first..=last {
            let position = i as f32 * step;
            if position >= size[axis] {
                break;
            }
            let points = segment(
                view,
                size,
                Guide {
                    vertical: axis == 0,
                    position,
                },
            );
            let major = i.is_multiple_of(divisions);
            if major {
                painter.line_segment(points, Stroke::new(2., Color32::from_black_alpha(75)));
            }
            painter.line_segment(
                points,
                Stroke::new(1., Color32::from_white_alpha(if major { 120 } else { 50 })),
            );
        }
    }
}

fn tick_spacing(pixels_per_unit: f32) -> f32 {
    let target = 60. / pixels_per_unit;
    let power = 10_f32.powf(target.log10().floor());
    [1., 2., 5., 10.]
        .into_iter()
        .map(|n| n * power)
        .find(|&s| s >= target)
        .unwrap_or(10. * power)
}

fn ruler(
    p: &Painter,
    view: Projection,
    rect: Rect,
    top: bool,
    pointer: Option<Pos2>,
    guides: impl Iterator<Item = Guide>,
) {
    let axis = usize::from(top != top_is_x(view));
    let p = p.with_clip_rect(rect);
    let length = if top { rect.width() } else { rect.height() };
    let at = |t: f32, d: f32| {
        if top {
            pos2(rect.left() + t, rect.bottom() - d)
        } else {
            pos2(rect.right() - d, rect.top() + t)
        }
    };
    let start = view.world(at(0., 0.))[axis];
    let end = view.world(at(length, 0.))[axis];
    if start == end || !length.is_finite() || length <= 0. {
        return;
    }
    let scale = length / (end - start);
    let step = tick_spacing(scale.abs()) / 5.;
    p.rect_filled(rect, 0., Color32::from_rgb(29, 30, 34));
    p.line_segment(
        [at(0., 0.), at(length, 0.)],
        Stroke::new(1., Color32::from_gray(80)),
    );
    let font = FontId::monospace(10.);
    let color = Color32::from_gray(186);
    for i in (start.min(end) / step).ceil() as i32..=(start.max(end) / step).floor() as i32 {
        let value = i as f32 * step;
        let t = (value - start) * scale;
        let major = i % 5 == 0;
        let c = if i == 0 { CYAN } else { color };
        p.line_segment(
            [at(t, 0.), at(t, if major { 8. } else { 4. })],
            Stroke::new(1., c),
        );
        if major {
            let label = format!("{value:.0}");
            // Never leave a clipped sign or half a coordinate at the corner.
            if t.min(length - t) < label.len() as f32 * 3.5 {
                continue;
            }
            if top {
                p.text(at(t, 15.), Align2::CENTER_CENTER, label, font.clone(), c);
            } else {
                let galley = p.layout_no_wrap(label, font.clone(), c);
                let origin = at(t + galley.size().x / 2., 16. + galley.size().y / 2.);
                p.add(
                    egui::epaint::TextShape::new(origin, galley, c)
                        .with_angle(-std::f32::consts::FRAC_PI_2),
                );
            }
        }
    }
    for guide in guides.filter(|g| g.axis() == axis) {
        let t = (guide.position - start) * scale;
        if (0.0..=length).contains(&t) {
            p.add(egui::Shape::convex_polygon(
                vec![at(t - 4., 6.), at(t + 4., 6.), at(t, 0.)],
                CYAN,
                Stroke::NONE,
            ));
        }
    }
    if let Some(pos) = pointer {
        let t = (view.world(pos)[axis] - start) * scale;
        p.line_segment([at(t, 0.), at(t, RULER)], Stroke::new(1.5, ACTIVE));
    }
}

impl OxyLayerApp {
    fn guide_cursor(&self, p: Pos2, view: Projection, viewport: Rect) -> Option<CursorIcon> {
        if self.layout.options.locked || self.paint_exclusions.iter().any(|r| r.contains(p)) {
            return None;
        }
        let (_, g) = self.guide_hit(p, view, viewport)?;
        Some(if g.vertical == top_is_x(view) {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::ResizeVertical
        })
    }

    pub(crate) fn draw_layout(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        viewport: Rect,
        view: Projection,
    ) {
        let options = self.layout.options;
        let size = Vec2::new(self.document.width as f32, self.document.height as f32);
        let painter = ui.painter_at(viewport);
        if options.grid {
            grid(&painter, view, size, options);
        }
        let drag = self.layout.drag.filter(|d| !d.cancelled);
        let visible = self
            .document
            .guides
            .iter()
            .copied()
            .enumerate()
            .filter(|(i, g)| {
                options.guides
                    && drag.and_then(|d| d.index) != Some(*i)
                    && (0.0..=size[g.axis()]).contains(&g.position)
            })
            .map(|(_, g)| g);
        for g in visible.clone() {
            let points = segment(view, size, g);
            painter.line_segment(points, Stroke::new(2.5, Color32::from_black_alpha(105)));
            painter.line_segment(points, Stroke::new(1., CYAN));
        }
        let pointer = ui
            .ctx()
            .pointer_hover_pos()
            .filter(|&p| response.rect.contains(p));
        if viewport.min != response.rect.min {
            let full = response.rect;
            let top = Rect::from_min_max(pos2(viewport.left(), full.top()), viewport.right_top());
            let left =
                Rect::from_min_max(pos2(full.left(), viewport.top()), viewport.left_bottom());
            ruler(ui.painter(), view, top, true, pointer, visible.clone());
            ruler(ui.painter(), view, left, false, pointer, visible);
            ui.painter().text(
                Rect::from_min_max(full.min, viewport.min).center(),
                Align2::CENTER_CENTER,
                "px",
                FontId::monospace(11.),
                CYAN,
            );
        }
        if let (Some(d), Some(pos)) = (drag, pointer) {
            if !d.remove {
                painter.line_segment(segment(view, size, d.guide), Stroke::new(1.5, ACTIVE));
            }
            let axis = if d.guide.vertical { "X" } else { "Y" };
            let text = if !d.remove {
                format!("{axis}   {} px", d.guide.position)
            } else if d.index.is_some() {
                "Remove guide".into()
            } else {
                "Drag onto canvas".into()
            };
            let font = FontId::monospace(12.);
            let galley = painter.layout_no_wrap(text, font, ACTIVE);
            let mut rect =
                Rect::from_min_size(pos + vec2(14., 14.), galley.size() + vec2(14., 10.));
            rect = rect.translate((viewport.max - rect.max).min(egui::Vec2::ZERO));
            painter.rect_filled(rect, 5., Color32::from_black_alpha(225));
            painter.galley(rect.min + vec2(7., 5.), galley, ACTIVE);
        } else if response.hovered()
            && !ui.input(|i| {
                i.pointer.any_down()
                    || i.modifiers.alt
                    || i.key_down(Key::Space)
                    || i.key_down(Key::R)
            })
        {
            if let Some(cursor) = pointer.and_then(|p| self.guide_cursor(p, view, viewport)) {
                ui.ctx().set_cursor_icon(cursor);
            }
        }
    }
}
