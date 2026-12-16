use super::{item, Action, Reference};
use crate::{view_ui::Projection, OxyLayerApp};
use eframe::egui::{self, vec2, Color32, Painter, Stroke, Ui};
use oxylayer_core::{Document, LayerId};

pub(crate) const GOLD: Color32 = Color32::from_rgb(255, 196, 79);

/// Tab-local controls. Changing a reference or typing a gap does not edit a project.
pub(crate) struct Panel {
    transform: bool,
    reference: Reference,
    gap: f32,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            transform: false,
            reference: Reference::Selection,
            gap: 16.,
        }
    }
}

impl Panel {
    pub(crate) fn key(&self, doc: &Document) -> Option<LayerId> {
        match self.reference {
            Reference::Key(id) if !self.transform && !doc.additional_layers.is_empty() => {
                if doc.selected_ids().any(|selected| selected == id) {
                    Some(id)
                } else {
                    doc.selected_layer_id
                }
            }
            _ => None,
        }
    }

    pub(crate) fn draw_key(&self, doc: &Document, painter: &Painter, view: Projection) {
        let Some(id) = self.key(doc) else { return };
        let Some(index) = doc.layers.iter().position(|l| l.id == id) else {
            return;
        };
        let Some(tree) = doc.layer_tree() else { return };
        let Some(key) = item(doc, &tree, index) else {
            return;
        };
        // Keep the gold outline distinct when the blue selection frame
        // shares an edge with the key layer.
        let [min, _, max] = key.edges;
        let inset = ((max - min) * 0.15).min(glam::Vec2::splat(3.5 / view.zoom));
        let (min, max) = (min + inset, max - inset);
        let corners =
            [min, glam::vec2(max.x, min.y), max, glam::vec2(min.x, max.y)].map(|p| view.screen(p));
        for stroke in [
            Stroke::new(4., Color32::from_black_alpha(145)),
            Stroke::new(2., GOLD),
        ] {
            painter.add(egui::Shape::closed_line(corners.to_vec(), stroke));
        }
    }

    fn target(&mut self, ui: &mut Ui, doc: &Document) {
        let Some(active) = doc.selected_layer_id else {
            return;
        };
        let key = self.key(doc).unwrap_or(active);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.reference, Reference::Selection, "Selection");
            ui.selectable_value(&mut self.reference, Reference::Key(key), "Key layer");
            ui.selectable_value(&mut self.reference, Reference::Canvas, "Canvas");
        });
        if let Reference::Key(_) = self.reference {
            self.reference = Reference::Key(key);
            ui.horizontal(|ui| {
                ui.colored_label(GOLD, "Fixed");
                let name = doc.find_layer(key).map_or("", |layer| layer.name.as_str());
                egui::ComboBox::from_id_salt("key_layer")
                    .width(ui.available_width() - 3.)
                    .truncate()
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        // Layer numbers disambiguate duplicate names.
                        let selected: std::collections::HashSet<_> = doc.selected_ids().collect();
                        for (index, layer) in doc.layers.iter().enumerate().rev() {
                            if selected.contains(&layer.id) {
                                ui.selectable_value(
                                    &mut self.reference,
                                    Reference::Key(layer.id),
                                    format!("{} · {}", index + 1, layer.name),
                                );
                            }
                        }
                    });
            });
        }
    }

    fn actions(&mut self, ui: &mut Ui, count: usize) -> Option<(usize, Action)> {
        let mut command = None;
        ui.strong("Align edges and centers");
        let width = (ui.available_width() - ui.spacing().item_spacing.x * 2.) / 3.;
        for (axis, labels) in [["Left", "Center", "Right"], ["Top", "Middle", "Bottom"]]
            .into_iter()
            .enumerate()
        {
            ui.horizontal(|ui| {
                for (edge, label) in labels.into_iter().enumerate() {
                    if align_button(ui, width, label, axis, edge) {
                        command = Some((axis, Action::Align(edge)));
                    }
                }
            });
        }
        ui.separator();
        ui.strong("Distribute");
        let auto = count >= 3 || self.reference == Reference::Canvas;
        for (label, action) in [
            ("Equal gaps", Action::EqualGaps),
            ("Centers", Action::Centers),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized([79., 26.], egui::Label::new(label));
                if let Some(axis) = directions(ui, auto) {
                    command = Some((axis, action));
                }
            });
        }
        if !auto {
            ui.weak("Select three layers or use Canvas to distribute.");
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong("Exact gap");
            ui.add(
                egui::DragValue::new(&mut self.gap)
                    .range(0.0..=32768.)
                    .speed(0.5)
                    .max_decimals(2)
                    .suffix(" px"),
            );
        });
        ui.horizontal(|ui| {
            if let Some(axis) = directions(ui, true) {
                command = Some((axis, Action::Gap(self.gap)));
            }
        });
        ui.weak(match self.reference {
            Reference::Selection => "Exact spacing keeps the leftmost or topmost layer in place.",
            Reference::Key(_) => "The gold layer stays fixed. Other layers move around it.",
            Reference::Canvas => {
                "Distribute to the canvas edges. Exact spacing centers the row or column."
            }
        });
        command
    }
}

fn directions(ui: &mut Ui, enabled: bool) -> Option<usize> {
    let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
    let mut axis = None;
    ui.add_enabled_ui(enabled, |ui| {
        for (i, label) in ["Horizontal", "Vertical"].into_iter().enumerate() {
            if ui
                .add_sized([width, 26.], egui::Button::new(label))
                .clicked()
            {
                axis = Some(i);
            }
        }
    });
    axis
}

fn align_button(ui: &mut Ui, width: f32, label: &str, axis: usize, edge: usize) -> bool {
    let button = ui.add_sized([width, 29.], egui::Button::new(format!("     {label}")));
    let painter = ui.painter();
    let point = |a: f32, b: f32| {
        let offset = if axis == 0 { vec2(a, b) } else { vec2(b, a) };
        button.rect.left_center() + vec2(14., 0.) + offset
    };
    let factor = edge as f32 * 0.5;
    let guide = 12. * factor - 6.;
    let blue = Color32::from_rgb(117, 195, 255);
    painter.line_segment([point(guide, -8.), point(guide, 8.)], Stroke::new(1., blue));
    for (y, len) in [(-3., 12.), (3., 7.)] {
        let x = guide - factor * len;
        painter.line_segment([point(x, y), point(x + len, y)], Stroke::new(3., blue));
    }
    button.clicked()
}

impl OxyLayerApp {
    pub(crate) fn alignment_controls(&mut self, ui: &mut Ui) -> bool {
        let panel = &mut self.browser.alignment;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut panel.transform, false, "Align & distribute");
            ui.selectable_value(&mut panel.transform, true, "Transform");
        });
        if panel.transform {
            return false;
        }
        ui.spacing_mut().item_spacing.y = 6.;
        ui.separator();
        let count = self.document.selected_ids().count();
        ui.strong(format!("Reference for {count} layers"));
        panel.target(ui, &self.document);
        ui.separator();
        if let Some((axis, action)) = panel.actions(ui, count) {
            let reference = panel.reference;
            self.place_selection(reference, axis, action);
        }
        true
    }
}
