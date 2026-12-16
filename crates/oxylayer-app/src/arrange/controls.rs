//! Arrange inspector. Presets describe a local transform, never a position.
use super::{bounds, frame, multiple};
use eframe::egui::{self, DragValue, Ui};
use glam::{vec2, Vec2};
use oxylayer_core::{Document, Transform2D};
use serde::{Deserialize, Serialize};

const KEY: &str = "arrange_transforms";
const LIMIT: usize = 64;

#[derive(Serialize, Deserialize)]
struct Preset {
    name: String,
    scale: Vec2,
    rotation: f32,
    shear: f32,
    pivot: Vec2,
}

impl Preset {
    fn capture(name: &str, t: Transform2D) -> Self {
        Self {
            name: name.trim().to_owned(),
            scale: t.scale,
            rotation: t.rotation,
            shear: t.shear,
            pivot: t.pivot,
        }
    }

    fn valid(&self) -> bool {
        !self.name.is_empty()
            && self.name.chars().count() <= 40
            && self.scale.is_finite()
            && self.scale.abs().min_element() > 0.
            && self.rotation.is_finite()
            && self.shear.is_finite()
            && self.pivot.is_finite()
            && self.pivot.clamp(Vec2::ZERO, Vec2::ONE) == self.pivot
    }

    fn apply(&self, t: &mut Transform2D, size: Vec2) {
        // The destination's chosen point stays in place, even across layer sizes.
        t.set_pivot(size, self.pivot);
        t.scale = self.scale;
        t.shear = self.shear;
        t.rotation = self.rotation;
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Transforms {
    pub linked: bool,
    presets: Vec<Preset>,
    #[serde(skip)]
    name: String,
    #[serde(skip)]
    pub edit_pivot: bool,
    #[serde(skip)]
    selection_pivot: Option<Vec2>,
    #[serde(skip)]
    selection: Vec<oxylayer_core::LayerId>,
    #[serde(skip)]
    angles: [f32; 2],
}

impl Transforms {
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        let mut prefs: Self = storage
            .and_then(|s| eframe::get_value(s, KEY))
            .unwrap_or(Self {
                linked: true,
                presets: Vec::new(),
                name: String::new(),
                edit_pivot: false,
                selection_pivot: None,
                selection: Vec::new(),
                angles: [0.; 2],
            });
        prefs.presets.retain(Preset::valid);
        prefs.presets.truncate(LIMIT);
        prefs
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, KEY, self);
    }

    pub fn frame(&mut self, doc: &Document) -> Option<(Transform2D, Vec2)> {
        if !doc.selected_ids().eq(self.selection.iter().copied()) {
            self.selection.clear();
            self.selection.extend(doc.selected_ids());
            self.selection_pivot = None;
            self.angles = [0.; 2];
            self.edit_pivot = false;
        }
        let (mut t, size) = frame(doc)?;
        if multiple(doc) {
            if let Some(pivot) = self.selection_pivot {
                t.pivot = pivot;
            }
        }
        Some((t, size))
    }

    fn presets(&mut self, ui: &mut Ui, t: &mut Transform2D, size: Vec2, shared: bool) {
        egui::Popup::from_toggle_button_response(&ui.button("Presets"))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(245.);
                ui.spacing_mut().item_spacing = egui::vec2(6., 6.);
                ui.strong("Transform presets");
                ui.weak("Scale, flips, rotation, skew and pivot");
                if !shared {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.name)
                                .desired_width(154.)
                                .char_limit(40)
                                .hint_text("Preset name"),
                        );
                        let preset = Preset::capture(&self.name, *t);
                        let existing = self.presets.iter().position(|p| p.name == preset.name);
                        let label = if existing.is_some() { "Update" } else { "Save" };
                        if ui
                            .add_enabled(
                                preset.valid()
                                    && (existing.is_some() || self.presets.len() < LIMIT),
                                egui::Button::new(label),
                            )
                            .clicked()
                        {
                            if let Some(i) = existing {
                                self.presets[i] = preset;
                            } else {
                                self.presets.push(preset);
                            }
                            self.name.clear();
                        }
                    });
                } else {
                    ui.weak(
                        "Apply to the selection as a whole. Select one layer to save a preset.",
                    );
                }
                let mut remove = None;
                egui::ScrollArea::vertical()
                    .max_height(180.)
                    .show(ui, |ui| {
                        for (i, preset) in self.presets.iter().enumerate() {
                            ui.horizontal(|ui| {
                                if ui
                                    .add_sized(
                                        [169., 22.],
                                        egui::Button::new(&preset.name).truncate(),
                                    )
                                    .on_hover_text(format!(
                                        "Scale {:.1}% × {:.1}% · Rotate {:.1}° · Skew {:.1}°",
                                        preset.scale.x * 100.,
                                        preset.scale.y * 100.,
                                        preset.rotation.to_degrees(),
                                        preset.shear.atan().to_degrees()
                                    ))
                                    .clicked()
                                {
                                    preset.apply(t, size);
                                    ui.close();
                                }
                                if ui.small_button("Remove").clicked() {
                                    remove = Some(i);
                                }
                            });
                        }
                    });
                if let Some(i) = remove {
                    self.presets.remove(i);
                }
            });
    }

    pub fn controls(
        &mut self,
        ui: &mut Ui,
        initial: (Transform2D, Vec2),
        shared: bool,
        canvas: Vec2,
    ) -> Transform2D {
        let (mut t, size) = initial;
        ui.spacing_mut().item_spacing.y = 6.;
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.linked, "Lock aspect ratio");
            self.presets(ui, &mut t, size, shared);
            if !shared
                && ui
                    .button("Reset")
                    .on_hover_text("Restore original size and orientation at the current center")
                    .clicked()
            {
                let center = bounds(t, size)[1];
                t = Transform2D::new(center.x - size.x * 0.5, center.y - size.y * 0.5);
            }
        });
        let dimensions = size * t.scale.abs();
        let origin = bounds(t, size)[1] - dimensions * 0.5;
        ui.horizontal(|ui| {
            for (axis, label) in ["X", "Y"].into_iter().enumerate() {
                ui.label(label);
                let mut position = origin[axis];
                if ui
                    .add(
                        DragValue::new(&mut position)
                            .update_while_editing(false)
                            .suffix(" px"),
                    )
                    .changed()
                {
                    t.translation[axis] += position - origin[axis];
                }
            }
        });
        ui.horizontal(|ui| {
            for (axis, label) in ["W", "H"].into_iter().enumerate() {
                ui.label(label);
                let mut d = dimensions[axis];
                if ui
                    .add(
                        DragValue::new(&mut d)
                            .update_while_editing(false)
                            .range(1.0..=1_000_000.)
                            .clamp_existing_to_range(false)
                            .suffix(" px"),
                    )
                    .changed()
                {
                    let ratio = d / dimensions[axis];
                    if self.linked {
                        t.scale *= ratio;
                    } else {
                        t.scale[axis] *= ratio;
                    }
                }
            }
        });
        // The shared frame is canvas-aligned again after every operation.
        // Apply both angles once, without compounding them on every drag tick.
        if shared {
            ui.horizontal(|ui| {
                ui.label("Rotate");
                ui.add(angle(&mut self.angles[0]));
                ui.label("Skew");
                ui.add(skew(&mut self.angles[1]));
                if ui
                    .add_enabled(self.angles != [0.; 2], egui::Button::new("Apply"))
                    .clicked()
                {
                    t.rotation = self.angles[0].to_radians();
                    t.shear = self.angles[1].to_radians().tan();
                    self.angles = [0.; 2];
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.label("Rotation");
                let mut degrees = t.rotation.to_degrees();
                if ui.add(angle(&mut degrees)).changed() {
                    t.rotation = degrees.to_radians();
                }
                ui.label("Skew");
                let mut degrees = t.shear.atan().to_degrees();
                if ui
                    .add(skew(&mut degrees))
                    .on_hover_text("Horizontal skew along the layer's local X axis")
                    .changed()
                {
                    t.shear = degrees.to_radians().tan();
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Flip horizontal").clicked() {
                t.scale.x *= -1.;
            }
            if ui.button("Flip vertical").clicked() {
                t.scale.y *= -1.;
            }
            if shared {
                for sign in [-1., 1.] {
                    if ui
                        .small_button(if sign < 0. { "−90°" } else { "+90°" })
                        .clicked()
                    {
                        t.rotation = sign * std::f32::consts::FRAC_PI_2;
                    }
                }
            }
        });
        ui.separator();
        let mut pivot = t.pivot;
        ui.horizontal(|ui| {
            pivot_grid(ui, &mut pivot);
            ui.vertical(|ui| {
                if shared {
                    ui.strong("Selection pivot");
                    ui.weak("Relative to the current bounds");
                } else {
                    ui.horizontal(|ui| {
                        ui.strong("Pivot");
                        ui.checkbox(&mut self.edit_pivot, "Drag on canvas")
                            .on_hover_text(
                            "Drag the gold crosshair to change the pivot without moving the layer",
                        );
                    });
                    ui.horizontal(|ui| {
                        for (axis, label) in ["X", "Y"].into_iter().enumerate() {
                            ui.label(label);
                            let mut value = pivot[axis] * 100.;
                            if ui
                                .add(
                                    DragValue::new(&mut value)
                                        .update_while_editing(false)
                                        .range(0.0..=100.)
                                        .speed(0.25)
                                        .suffix("%"),
                                )
                                .changed()
                            {
                                pivot[axis] = value / 100.;
                            }
                        }
                    });
                }
            });
        });
        if pivot != t.pivot {
            if shared {
                self.selection_pivot = Some(pivot);
            } else {
                t.set_pivot(size, pivot);
            }
        }
        ui.separator();
        ui.strong("Align to canvas");
        let edges = bounds(t, size);
        for (axis, names) in [["Left", "Center", "Right"], ["Top", "Middle", "Bottom"]]
            .into_iter()
            .enumerate()
        {
            ui.horizontal(|ui| {
                for (i, name) in names.into_iter().enumerate() {
                    if ui.add_sized([76., 24.], egui::Button::new(name)).clicked() {
                        t.translation[axis] += canvas[axis] * (i as f32 * 0.5) - edges[i][axis];
                    }
                }
            });
        }
        t
    }
}

fn angle(degrees: &mut f32) -> DragValue<'_> {
    DragValue::new(degrees)
        .update_while_editing(false)
        .speed(0.5)
        .max_decimals(2)
        .suffix("°")
}
fn skew(degrees: &mut f32) -> DragValue<'_> {
    angle(degrees)
        .range(-80.0..=80.)
        .clamp_existing_to_range(false)
}

fn pivot_grid(ui: &mut Ui, pivot: &mut Vec2) {
    use egui::{Color32, Stroke};
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(57.), egui::Sense::click());
    let hover = response
        .hover_pos()
        .or_else(|| response.interact_pointer_pos());
    let index = |p: egui::Pos2| {
        ((p - rect.min) / 19.)
            .floor()
            .clamp(egui::Vec2::ZERO, egui::Vec2::splat(2.))
    };
    if let Some(p) = response
        .interact_pointer_pos()
        .filter(|_| response.clicked())
    {
        let cell = index(p);
        *pivot = vec2(cell.x, cell.y) * 0.5;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, 5., Color32::from_gray(45));
    for y in 0..3 {
        for x in 0..3 {
            let cell = egui::vec2(x as f32, y as f32);
            let center = rect.min + (cell + egui::Vec2::splat(0.5)) * 19.;
            let active = pivot.abs_diff_eq(vec2(cell.x, cell.y) * 0.5, 0.0001);
            let color = if active {
                Color32::from_rgb(255, 196, 79)
            } else if hover.map(index) == Some(cell) {
                Color32::WHITE
            } else {
                Color32::from_gray(154)
            };
            painter.circle(center, if active { 4.5 } else { 3. }, color, Stroke::NONE);
        }
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Choose a pivot for rotation, skew, flips and numeric resizing");
}

#[cfg(test)]
mod tests;
