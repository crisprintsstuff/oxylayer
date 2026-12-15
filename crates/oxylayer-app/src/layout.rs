//! Guides live in the project. Visibility, locking and grid preferences are local.
mod controls;
mod paint;

use crate::{view_ui::Projection, ActiveTool, OxyLayerApp};
use eframe::egui::{self, CursorIcon, Key, PointerButton, Pos2, Rect};
use oxylayer_core::Guide;
use serde::{Deserialize, Serialize};

const RULER: f32 = 24.;
const PREFS: &str = "layout_overlays";

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Options {
    pub rulers: bool,
    pub grid: bool,
    pub guides: bool,
    pub locked: bool,
    pub smart: bool,
    spacing: u32,
    divisions: u32,
    snap_grid: bool,
    snap_guides: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            rulers: false,
            grid: false,
            guides: true,
            locked: false,
            smart: true,
            spacing: 100,
            divisions: 4,
            snap_grid: true,
            snap_guides: true,
        }
    }
}

impl Options {
    // Suppress subdivisions before the main lines. At a very distant zoom
    // skip whole intervals. Snap to the same lines that are actually drawn.
    fn grid_step(self, zoom: f32) -> (f32, u32) {
        let major = self.spacing as f32;
        let minor = major / self.divisions as f32;
        if minor * zoom >= 8. {
            (minor, self.divisions)
        } else {
            let skip = (8. / (major * zoom)).ceil().max(1.);
            (major * skip, 1)
        }
    }

    pub fn targets(self, zoom: f32) -> Targets {
        Targets {
            guides: self.guides && self.snap_guides,
            smart: self.smart,
            grid: (self.grid && self.snap_grid).then(|| self.grid_step(zoom).0),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Targets {
    pub smart: bool,
    pub guides: bool,
    pub grid: Option<f32>,
}

#[derive(Default)]
pub(super) struct Layout {
    pub options: Options,
    dialog: Option<controls::Dialog>,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
struct Drag {
    index: Option<usize>,
    start: Pos2,
    guide: Guide,
    cancelled: bool,
    remove: bool,
}

impl Layout {
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        let mut options: Options = storage
            .and_then(|s| eframe::get_value(s, PREFS))
            .unwrap_or_default();
        options.spacing = options.spacing.clamp(1, 32768);
        options.divisions = options.divisions.clamp(1, 16);
        Self {
            options,
            ..Default::default()
        }
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, PREFS, &self.options);
    }

    pub fn busy(&self) -> bool {
        self.dialog.is_some() || self.drag.is_some()
    }

    pub fn viewport(&self, mut rect: Rect) -> Rect {
        if self.options.rulers && rect.width().min(rect.height()) > RULER * 2. {
            rect.min += egui::Vec2::splat(RULER);
        }
        rect
    }
}

// Follow whichever document axis runs most nearly along the top strip.
// At a quarter turn the two rulers exchange axes and one runs backwards.
fn top_is_x(view: Projection) -> bool {
    let x = view.rotation * egui::Vec2::X;
    x.x.abs() >= x.y.abs()
}

impl OxyLayerApp {
    fn commit_guides(&mut self, guides: Vec<Guide>, label: &'static str) {
        if self.document.guides == guides {
            return;
        }
        self.checkpoint(label);
        self.document.guides = guides;
        self.history_changed();
        self.status_message = label.into();
    }

    fn guide_hit(
        &self,
        p: Pos2,
        view: Projection,
        viewport: Rect,
    ) -> Option<(Option<usize>, Guide)> {
        let options = self.layout.options;
        let top = p.y < viewport.top();
        let left = p.x < viewport.left();
        if options.rulers && top != left {
            return Some((
                None,
                Guide {
                    vertical: left == top_is_x(view),
                    position: 0.,
                },
            ));
        }
        if !options.guides || self.active_tool != ActiveTool::Arrange || !view.contains(p) {
            return None;
        }
        let point = view.world(p);
        let size = [self.document.width, self.document.height];
        self.document
            .guides
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, g)| (0.0..=size[g.axis()] as f32).contains(&g.position))
            .filter_map(|(index, g)| {
                let distance = (point[g.axis()] - g.position).abs() * self.zoom;
                (distance <= 4.).then_some((distance, index, g))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i, g)| (Some(i), g))
    }

    /// Capture the original press, including batched press/move/release frames.
    /// Only the release mutates the document. Escape consumes the rest of a drag.
    pub(super) fn layout_input(
        &mut self,
        response: &egui::Response,
        viewport: Rect,
        view: Projection,
    ) -> bool {
        if self.layout.dialog.is_some() {
            return true;
        }
        let ctx = &response.ctx;
        let blocked = self.export.is_some()
            || self.new_canvas.is_some()
            || self.layer_rename.is_some()
            || self.show_shortcuts
            || self.brushes.browsing()
            || egui::Popup::is_any_open(ctx);
        let (press, release, pos, down, cancel, alt) = ctx.input(|i| {
            let mut press = None;
            let mut release = None;
            for e in &i.events {
                if let egui::Event::PointerButton {
                    button: PointerButton::Primary,
                    pressed,
                    pos,
                    ..
                } = e
                {
                    if *pressed {
                        press = Some(*pos);
                    } else {
                        release = Some(*pos);
                    }
                }
            }
            (
                press,
                release,
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                !i.focused || i.key_pressed(Key::Escape),
                i.modifiers.alt,
            )
        });
        let allowed =
            |p| response.rect.contains(p) && !self.paint_exclusions.iter().any(|r| r.contains(p));
        if self.layout.drag.is_none() && !blocked && self.gesture.is_none() && !self.moving_pixels()
        {
            if let Some(start) = press.filter(|&p| {
                allowed(p) && (response.is_pointer_button_down_on() || release.is_some())
            }) {
                let ruler = !viewport.contains(start);
                if !self.select.painting_selection()
                    && !self.layout.options.locked
                    && (ruler || !alt)
                {
                    if let Some((index, guide)) = self.guide_hit(start, view, viewport) {
                        self.layout.drag = Some(Drag {
                            index,
                            guide,
                            start,
                            cancelled: false,
                            remove: false,
                        });
                    }
                }
                if ruler && self.layout.drag.is_none() {
                    // A locked ruler or its corner must still capture pointer input.
                    self.layout.drag = Some(Drag {
                        index: None,
                        guide: Guide {
                            vertical: false,
                            position: 0.,
                        },
                        start,
                        cancelled: true,
                        remove: false,
                    });
                }
            }
        }
        let Some(mut drag) = self.layout.drag.take() else {
            return false;
        };
        drag.cancelled |= cancel || blocked;
        if let Some(p) = release.or(pos) {
            let axis = drag.guide.axis();
            let point = view.world(p);
            let limit = [self.document.width, self.document.height][axis] as f32;
            drag.remove = !viewport.contains(p) || !view.contains(p);
            if release.is_some() && viewport.contains(p) && !allowed(p) {
                drag.cancelled = true;
            }
            let mut value = point[axis].round();
            if let Some(step) = self
                .layout
                .options
                .targets(self.zoom)
                .grid
                .filter(|_| !alt && self.snapping)
            {
                let target = (point[axis] / step).round() * step;
                if (target - point[axis]).abs() * self.zoom <= 5. {
                    value = target;
                }
            }
            drag.guide.position = value.clamp(0., limit);
            if release.is_some() && !drag.cancelled && p.distance(drag.start) > 2. {
                self.finish_guide(drag);
            }
        }
        if down && release.is_none() {
            self.layout.drag = Some(drag);
        }
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        ctx.request_repaint();
        true
    }

    fn finish_guide(&mut self, drag: Drag) {
        let mut guides = self.document.guides.clone();
        let label = match (drag.index, drag.remove) {
            (Some(i), true) => {
                guides.remove(i);
                "Remove guide"
            }
            (Some(i), false) => {
                guides[i] = drag.guide;
                "Move guide"
            }
            (None, false) if guides.len() < Guide::LIMIT => {
                self.layout.options.guides = true;
                guides.push(drag.guide);
                "Add guide"
            }
            (None, false) => {
                self.status_message = "Guide limit reached".into();
                return;
            }
            (None, true) => return,
        };
        self.commit_guides(guides, label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_coarsens_and_snap_follows_visibility_and_preferences() {
        let mut options = Options {
            grid: true,
            ..Default::default()
        };
        assert_eq!(options.grid_step(1.), (25., 4));
        assert_eq!(options.targets(0.2).grid, Some(100.));
        assert_eq!(options.targets(0.04).grid, Some(200.));
        options.grid = false;
        assert_eq!(options.targets(1.).grid, None);
        options.grid = true;
        options.snap_grid = false;
        options.snap_guides = false;
        let targets = options.targets(1.);
        assert!(!targets.guides && targets.grid.is_none());
    }
}
