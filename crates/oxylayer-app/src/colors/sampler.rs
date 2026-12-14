//! Sample source pixels, never the zoomed display texture or checkerboard.
use super::{hex, rgb, set_rgb};
use crate::{ActiveTool, OxyLayerApp};
use eframe::egui::{self, Color32, Pos2, Rect};
use glam::Vec2;
use oxylayer_core::{PixelBuffer, Rgba8};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Settings {
    layer: bool,
    radius: u8,
}

struct Sample<'a> {
    pixels: &'a PixelBuffer,
    x: i32,
    y: i32,
}

impl<'a> Sample<'a> {
    fn at(pixels: &'a PixelBuffer, p: Vec2) -> Option<Self> {
        if !p.is_finite()
            || p.min_element() < 0.
            || p.x >= pixels.width() as f32
            || p.y >= pixels.height() as f32
        {
            return None;
        }
        Some(Self {
            pixels,
            x: p.x as i32,
            y: p.y as i32,
        })
    }

    fn pixel(&self, dx: i32, dy: i32) -> Option<Rgba8> {
        self.pixels.get_pixel(
            (self.x + dx).try_into().ok()?,
            (self.y + dy).try_into().ok()?,
        )
    }

    // Weight straight sRGB by coverage so hidden RGB in transparent
    // pixels cannot tint the result. Clip the kernel at image edges.
    fn average(&self, radius: i32) -> Option<Rgba8> {
        let mut sum = [0u32; 3];
        let mut weight = 0;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if let Some(c) = self.pixel(dx, dy) {
                    weight += c.a as u32;
                    for (channel, v) in sum.iter_mut().zip(rgb(c)) {
                        *channel += v as u32 * c.a as u32;
                    }
                }
            }
        }
        if weight == 0 {
            return None;
        }
        let [r, g, b] = sum.map(|total| ((total + weight / 2) / weight) as u8);
        Some(Rgba8::rgb(r, g, b))
    }
}

impl OxyLayerApp {
    fn sample_at(&self, world: Vec2) -> Option<Sample<'_>> {
        if self.colors.sampler.layer {
            let layer = self.document.selected_layer()?;
            let pixels = layer.as_raster()?;
            let inverse = layer
                .transform
                .to_inverse_affine2(pixels.width() as f32, pixels.height() as f32)?;
            Sample::at(pixels, inverse.transform_point2(world))
        } else {
            Sample::at(self.rendered.as_ref()?, world)
        }
    }

    pub(crate) fn sampler_controls(&mut self, ui: &mut egui::Ui) {
        let settings = &mut self.colors.sampler;
        ui.horizontal(|ui| {
            ui.label("Source");
            ui.selectable_value(&mut settings.layer, false, "Canvas");
            ui.selectable_value(&mut settings.layer, true, "Image layer");
        });
        if settings.layer {
            if self
                .document
                .selected_layer()
                .and_then(|l| l.as_raster())
                .is_none()
            {
                ui.label("Select a raster layer or switch to Canvas.");
            } else {
                ui.label("Samples the selected image before masks, opacity and effects.");
            }
        }
        ui.horizontal(|ui| {
            ui.label("Sample");
            for (radius, name) in [(0, "1 px"), (1, "3×3"), (2, "5×5"), (5, "11×11")] {
                ui.selectable_value(&mut settings.radius, radius, name);
            }
        });
        ui.label(
            "Click or drag to sample, then return to Brush. Hold Shift to set the background.",
        );
    }

    pub(crate) fn quick_sample(&self, ctx: &egui::Context) -> bool {
        self.active_tool == ActiveTool::Brush
            && self.select.editing.is_none()
            && self.painting.is_none()
            && pointer_modifiers(ctx).alt
    }

    pub(crate) fn sample_cursor(
        &mut self,
        response: &egui::Response,
        painter: &egui::Painter,
        canvas: Rect,
        pos: Pos2,
    ) {
        response.ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        let delta = (pos - canvas.min) / self.zoom;
        let sample = self.sample_at(Vec2::new(delta.x, delta.y));
        let radius = self.colors.sampler.radius.min(5) as i32;
        let color = sample.as_ref().and_then(|s| s.average(radius));
        let panel = preview_rect(pos, painter.clip_rect(), &self.paint_exclusions);
        // A narrow workspace may have no free space beside the cursor.
        let overlay = response.ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("sample preview"),
        ));
        magnifier(&overlay, panel, sample.as_ref(), radius, color);
        if response.clicked() || response.drag_stopped_by(egui::PointerButton::Primary) {
            let Some(c) = color else {
                self.status_message =
                    "No color here. Choose a visible pixel or change the sample source.".into();
                return;
            };
            let background = pointer_modifiers(&response.ctx).shift;
            if background {
                self.colors.background = rgb(c);
            } else {
                set_rgb(&mut self.brush_settings.color, rgb(c));
            }
            self.colors.remember(rgb(c));
            self.status_message = format!(
                "{} {}",
                if background {
                    "Background"
                } else {
                    "Foreground"
                },
                hex(rgb(c))
            );
            if self.active_tool == ActiveTool::Eyedropper {
                self.choose_tool(ActiveTool::Brush);
            }
        }
    }
}

// A modifier may be released between the click and the next rendered frame.
fn pointer_modifiers(ctx: &egui::Context) -> egui::Modifiers {
    ctx.input(|input| {
        input
            .events
            .iter()
            .rev()
            .find_map(|event| match event {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    modifiers,
                    ..
                } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or(input.modifiers)
    })
}

fn preview_rect(pos: Pos2, clip: Rect, panels: &[Rect]) -> Rect {
    let size = egui::vec2(124., 151.);
    let mut fallback = None;
    for dy in [18., -size.y - 18.] {
        for dx in [18., -size.x - 18.] {
            let candidate = Rect::from_min_size(pos + egui::vec2(dx, dy), size);
            if clip.contains_rect(candidate) {
                fallback.get_or_insert(candidate);
                if !panels.iter().any(|p| p.intersects(candidate)) {
                    return candidate;
                }
            }
        }
    }
    fallback.unwrap_or_else(|| Rect::from_center_size(clip.center(), size))
}

fn magnifier(
    p: &egui::Painter,
    panel: Rect,
    sample: Option<&Sample<'_>>,
    radius: i32,
    color: Option<Rgba8>,
) {
    let origin = panel.min;
    p.rect_filled(panel, 9., Color32::from_gray(25));
    p.rect_stroke(
        panel,
        9.,
        (1., Color32::from_gray(100)),
        egui::StrokeKind::Inside,
    );
    let center = origin + egui::vec2(62., 62.);
    for y in -5..=5 {
        for x in -5..=5 {
            let rect = Rect::from_center_size(
                center + egui::vec2(x as f32, y as f32) * 10.,
                egui::Vec2::splat(10.),
            );
            p.rect_filled(
                rect,
                0.,
                Color32::from_gray(if (x + y) % 2 == 0 { 73 } else { 54 }),
            );
            if let Some(c) = sample.and_then(|s| s.pixel(x, y)) {
                p.rect_filled(
                    rect,
                    0.,
                    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a),
                );
            }
        }
    }
    let area = Rect::from_center_size(center, egui::Vec2::splat((2 * radius + 1) as f32 * 10.));
    p.rect_stroke(area, 0., (2., Color32::BLACK), egui::StrokeKind::Outside);
    p.rect_stroke(area, 0., (1., Color32::WHITE), egui::StrokeKind::Inside);
    let label = if let Some(c) = color {
        p.rect_filled(
            Rect::from_min_size(origin + egui::vec2(9., 125.), egui::vec2(29., 18.)),
            4.,
            Color32::from_rgb(c.r, c.g, c.b),
        );
        hex(rgb(c))
    } else {
        "No color".to_string()
    };
    p.text(
        origin + egui::vec2(78., 134.),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::monospace(13.),
        Color32::WHITE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput, Sense};
    use oxylayer_io::Project;

    #[test]
    fn weighted_samples_clip_to_edges_and_ignore_hidden_rgb() {
        let mut image = PixelBuffer::new(4, 2);
        image.set_pixel(0, 0, Rgba8::RED);
        image.set_pixel(1, 0, Rgba8::new(0, 0, 255, 128));
        image.set_pixel(0, 1, Rgba8::new(0, 255, 0, 0));
        image.set_pixel(2, 0, Rgba8::GREEN);
        let corner = Sample::at(&image, Vec2::splat(0.8)).unwrap();
        assert_eq!(corner.average(0), Some(Rgba8::RED));
        assert_eq!(corner.average(1), Some(Rgba8::rgb(170, 0, 85)));
        assert_eq!(corner.average(5), Some(Rgba8::rgb(102, 102, 51)));
        assert_eq!(Sample::at(&image, Vec2::Y).unwrap().average(0), None);
        for point in [
            Vec2::new(-0.01, 0.),
            Vec2::NAN,
            Vec2::new(4., 0.),
            Vec2::new(0., 2.),
        ] {
            assert!(Sample::at(&image, point).is_none());
        }
    }

    #[test]
    fn transformed_layer_samples_raw_pixels_while_canvas_samples_the_composite() {
        let mut app = OxyLayerApp::new(None);
        let mut image = PixelBuffer::new(8, 8);
        image.set_pixel(2, 4, Rgba8::RED);
        app.replace_project(Project::from_image("test", image), None);
        let layer = app.document.selected_layer_mut().unwrap();
        layer.opacity = 0.;
        layer.transform.rotation = std::f32::consts::FRAC_PI_2;
        layer.transform.scale = Vec2::new(-1.5, 0.75);
        layer.transform.translation = Vec2::new(1., -1.);
        let world = layer
            .transform
            .to_affine2(8., 8.)
            .transform_point2(Vec2::new(2.5, 4.5));
        app.rendered = Some(PixelBuffer::filled(8, 8, Rgba8::BLUE));
        assert_eq!(app.sample_at(world).unwrap().average(0), Some(Rgba8::BLUE));
        app.colors.sampler.layer = true;
        assert_eq!(app.sample_at(world).unwrap().average(0), Some(Rgba8::RED));
        app.document.selected_layer_mut().unwrap().transform.scale.x = 0.;
        assert!(app.sample_at(world).is_none());
    }

    #[test]
    fn preview_avoids_inspector_and_stays_in_view_near_edges() {
        let clip = Rect::from_min_size(Pos2::ZERO, egui::vec2(1280., 840.));
        let panel = Rect::from_min_max(egui::pos2(888., 60.), egui::pos2(1210., 420.));
        for p in [
            egui::pos2(772., 199.),
            egui::pos2(870., 90.),
            egui::pos2(12., 816.),
        ] {
            let r = preview_rect(p, clip, &[panel]);
            assert!(clip.contains_rect(r));
            assert!(!panel.intersects(r));
            assert!(!r.contains(p));
        }
    }

    #[test]
    fn quick_sample_respects_event_modifiers_and_never_leaves_a_mark() {
        let ctx = egui::Context::default();
        let mut app = OxyLayerApp::new(None);
        app.replace_project(Project::from_image("Paper", PixelBuffer::new(96, 96)), None);
        app.rendered = Some(PixelBuffer::filled(96, 96, Rgba8::BLUE));
        app.zoom = 1.;
        app.choose_tool(ActiveTool::Brush);
        let initial = app.snapshot();
        let original = app.brush_settings.color;
        let rect = Rect::from_min_size(Pos2::ZERO, egui::Vec2::splat(96.));
        let pos = rect.center();
        for shift in [true, false] {
            let modifiers = Modifiers {
                alt: true,
                shift,
                ..Default::default()
            };
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            };
            for events in [
                vec![Event::PointerMoved(pos)],
                vec![button(true), button(false)],
            ] {
                ctx.run_ui(
                    RawInput {
                        screen_rect: Some(rect),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let response = ui.allocate_rect(rect, Sense::click_and_drag());
                        app.paint_canvas(&response, rect);
                        app.paint_cursor(&response, ui.painter(), rect);
                    },
                )
                .textures_delta
                .clear();
            }
            assert_eq!(app.colors.background, [0, 0, 255]);
            assert_eq!(
                app.brush_settings.color,
                if shift { original } else { Rgba8::BLUE }
            );
            assert!(app.active_tool == ActiveTool::Brush);
            assert_eq!(app.snapshot(), initial);
            assert!(!app.history.can_undo());
        }
    }
}
