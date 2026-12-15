use super::*;

pub(super) struct Dialog {
    options: Options,
    guides: Vec<Guide>,
}

impl Dialog {
    fn controls(&mut self, ui: &mut egui::Ui, size: [u32; 2]) -> bool {
        ui.set_width(366.);
        ui.spacing_mut().item_spacing.y = 6.;
        ui.heading("Grid and Guides");
        ui.checkbox(&mut self.options.rulers, "Show pixel rulers");
        ui.separator();
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.options.grid, "Show grid");
            ui.checkbox(&mut self.options.snap_grid, "Snap to grid");
        });
        ui.horizontal(|ui| {
            ui.label("Spacing");
            ui.add(
                egui::DragValue::new(&mut self.options.spacing)
                    .range(1..=32768)
                    .suffix(" px"),
            );
            ui.label("Subdivisions");
            ui.add(egui::DragValue::new(&mut self.options.divisions).range(1..=16));
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.options.guides, "Show guides");
            ui.checkbox(&mut self.options.snap_guides, "Snap to guides");
            ui.checkbox(&mut self.options.locked, "Lock guides");
        });
        ui.label("Drag from a ruler to add a guide. Use Arrange to move it or drag it off the canvas to remove it.");
        ui.add_enabled_ui(!self.options.locked, |ui| {
            ui.horizontal(|ui| {
                for (vertical, label) in [(true, "+ Vertical"), (false, "+ Horizontal")] {
                    if ui
                        .add_enabled(self.guides.len() < Guide::LIMIT, egui::Button::new(label))
                        .clicked()
                    {
                        self.guides.push(Guide {
                            vertical,
                            position: size[usize::from(!vertical)] as f32 * 0.5,
                        });
                        self.options.guides = true;
                    }
                }
                if ui
                    .add_enabled(!self.guides.is_empty(), egui::Button::new("Clear all"))
                    .clicked()
                {
                    self.guides.clear();
                }
            });
            let mut delete = None;
            egui::ScrollArea::vertical()
                .max_height(154.)
                .show(ui, |ui| {
                    for (i, g) in self.guides.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            let axis = g.axis();
                            ui.add_sized(
                                [96., 22.],
                                egui::Label::new(if g.vertical {
                                    "Vertical · X"
                                } else {
                                    "Horizontal · Y"
                                }),
                            );
                            let max = size[axis] as f32;
                            ui.add(
                                egui::DragValue::new(&mut g.position)
                                    .max_decimals(2)
                                    .range(0.0..=max)
                                    .clamp_existing_to_range(false)
                                    .suffix(" px"),
                            );
                            if ui.small_button("Remove").clicked() {
                                delete = Some(i);
                            }
                            if !(0.0..=max).contains(&g.position) {
                                ui.weak("Off canvas");
                            }
                        });
                    }
                });
            if let Some(i) = delete {
                self.guides.remove(i);
            }
        });
        ui.separator();
        ui.weak("Guide positions are saved in this project. Arrange snaps to visible lines. Hold Alt/Option to bypass snapping.");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let apply = ui
                .add(
                    egui::Button::new("Apply")
                        .selected(true)
                        .min_size(egui::vec2(72., 26.)),
                )
                .clicked();
            if ui.button("Cancel").clicked() {
                ui.close();
            }
            apply
        })
        .inner
    }
}

impl OxyLayerApp {
    pub(crate) fn layout_settings(&mut self) {
        if self.layout.busy()
            || self.sizing.is_some()
            || self.gesture.is_some()
            || self.painting.is_some()
            || self.show_shortcuts
            || self.brushes.browsing()
            || self.export.is_some()
            || self.new_canvas.is_some()
            || self.layer_rename.is_some()
            || self.moving_pixels()
            || self.retouch.painting()
            || self.navigating()
        {
            return;
        }
        self.layout.dialog = Some(Dialog {
            options: self.layout.options,
            guides: self.document.guides.clone(),
        });
    }

    pub(crate) fn layout_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.layout.dialog.take() else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::unique("grid_and_guides")).show(ctx, |ui| {
            dialog.controls(ui, [self.document.width, self.document.height])
        });
        if modal.inner {
            self.layout.options = dialog.options;
            self.commit_guides(dialog.guides, "Edit guides");
            ctx.request_repaint();
        } else if !modal.should_close() {
            self.layout.dialog = Some(dialog);
        }
    }
}
