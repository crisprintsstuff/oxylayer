//! Brush organization is stored separately from the preset data. A brush
//! can belong to several collections without duplicating its tip or settings.
use super::{draw, pack::MAX_BRUSHES, preview, Library};
use crate::OxyLayerApp;
use eframe::egui::{self, Color32, Rect, RichText, Ui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Groups {
    favorites: BTreeSet<String>,
    pub(super) collections: Vec<Collection>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Collection {
    name: String,
    pub(super) members: BTreeSet<String>,
}

impl Collection {
    pub(super) fn new(name: String) -> Self {
        Self {
            name,
            members: BTreeSet::new(),
        }
    }
}

impl Groups {
    pub(super) fn replace(&mut self, old: &str, new: Option<&str>) {
        for set in std::iter::once(&mut self.favorites)
            .chain(self.collections.iter_mut().map(|c| &mut c.members))
        {
            if set.remove(old) {
                if let Some(name) = new {
                    set.insert(name.to_owned());
                }
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub(super) enum View {
    #[default]
    All,
    Favorites,
    Included,
    Saved,
    Collection(usize),
}

const VIEWS: [(View, &str); 4] = [
    (View::All, "All brushes"),
    (View::Favorites, "Favorites"),
    (View::Included, "Included"),
    (View::Saved, "My brushes"),
];

enum Edit {
    Name(Option<usize>, String),
    Remove(usize),
}

#[derive(Default)]
pub(super) struct Browser {
    pub(super) open: bool,
    view: View,
    search: String,
    membership: bool,
    edit: Option<Edit>,
    focus_name: bool,
    message: String,
}

impl Browser {
    pub(super) fn switch(&mut self, view: View) {
        *self = Self {
            open: self.open,
            view,
            ..Self::default()
        };
    }
}

pub(super) fn valid_label(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= 40
        && !name.chars().any(char::is_control)
}

impl Library {
    pub(crate) fn browsing(&self) -> bool {
        self.browser.open
    }

    pub(super) fn view_name(&self) -> &str {
        match self.browser.view {
            View::Collection(i) => &self.groups.collections[i].name,
            v => VIEWS.iter().find(|(view, _)| *view == v).unwrap().1,
        }
    }

    pub(super) fn can_name_collection(&self, name: &str, except: Option<usize>) -> bool {
        let key = name.to_lowercase();
        valid_label(name)
            && !VIEWS.iter().any(|(_, label)| label.to_lowercase() == key)
            && !self
                .groups
                .collections
                .iter()
                .enumerate()
                .any(|(i, c)| Some(i) != except && c.name.to_lowercase() == key)
    }

    fn visible(&self) -> Vec<usize> {
        let query = self.browser.search.trim().to_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(|(i, e)| {
                (query.is_empty() || e.name.to_lowercase().contains(&query))
                    && match self.browser.view {
                        View::All => true,
                        View::Included => *i < self.factory_count,
                        View::Saved => *i >= self.factory_count,
                        View::Favorites => self.groups.favorites.contains(&e.name),
                        View::Collection(j) => {
                            self.browser.membership
                                || self.groups.collections[j].members.contains(&e.name)
                        }
                    }
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn sidebar(&mut self, ui: &mut Ui, height: f32) {
        ui.set_width(161.);
        for (v, label) in VIEWS {
            if ui.selectable_label(self.browser.view == v, label).clicked() {
                self.browser.switch(v);
            }
        }
        ui.separator();
        ui.strong("Collections");
        if ui.button("+ New collection").clicked() {
            self.browser.focus_name = true;
            self.browser.edit = Some(Edit::Name(None, String::new()));
        }
        egui::ScrollArea::vertical()
            .id_salt("collections")
            .max_height(height - 147.)
            .show(ui, |ui| {
                for (i, group) in self.groups.collections.iter().enumerate() {
                    let v = View::Collection(i);
                    if ui
                        .add(
                            egui::Button::selectable(self.browser.view == v, &group.name)
                                .truncate(),
                        )
                        .on_hover_text(&group.name)
                        .clicked()
                    {
                        self.browser.switch(v);
                    }
                }
            });
    }

    fn collection_controls(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(mut edit) = self.browser.edit.take() {
                let mut done = false;
                match &mut edit {
                    Edit::Name(index, name) => {
                        let field = ui.add(
                            egui::TextEdit::singleline(name)
                                .desired_width(186.)
                                .char_limit(40)
                                .hint_text("Collection name"),
                        );
                        if std::mem::take(&mut self.browser.focus_name) {
                            field.request_focus();
                        }
                        let ok = self.can_name_collection(name.trim(), *index);
                        if ui
                            .add_enabled(ok, egui::Button::new("Save"))
                            .on_disabled_hover_text("Use a unique collection name")
                            .clicked()
                            || (ok
                                && field.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        {
                            let name = name.trim().to_owned();
                            if let Some(i) = *index {
                                self.groups.collections[i].name = name;
                            } else {
                                self.groups.collections.push(Collection::new(name));
                                self.browser
                                    .switch(View::Collection(self.groups.collections.len() - 1));
                                self.browser.membership = true;
                            }
                            done = true;
                        }
                    }
                    Edit::Remove(i) => {
                        ui.label("Keep brushes and remove collection?");
                        if ui.button("Remove").clicked() {
                            self.groups.collections.remove(*i);
                            self.browser.switch(View::All);
                            done = true;
                        }
                    }
                }
                if !done && !ui.button("Cancel").clicked() {
                    self.browser.edit = Some(edit);
                }
            } else if let View::Collection(i) = self.browser.view {
                if ui
                    .button(if self.browser.membership {
                        "Finish editing"
                    } else {
                        "Edit brushes"
                    })
                    .clicked()
                {
                    self.browser.membership = !self.browser.membership;
                    self.browser.search.clear();
                }
                if self.browser.membership {
                    ui.label("Select the brushes to include.");
                } else {
                    if ui.button("Rename…").clicked() {
                        self.browser.focus_name = true;
                        self.browser.edit = Some(Edit::Name(Some(i), self.view_name().to_owned()));
                    }
                    if ui.button("Remove…").clicked() {
                        self.browser.edit = Some(Edit::Remove(i));
                    }
                }
            } else {
                ui.label("Choose a stroke to use it. Star a brush to add it to Favorites.");
            }
        });
    }

    fn row(&mut self, ui: &mut Ui, index: usize) -> bool {
        let e = &mut self.entries[index];
        let mut chosen = false;
        ui.horizontal(|ui| {
            let favorite = self.groups.favorites.contains(&e.name);
            let star = if favorite {
                RichText::new("★").color(Color32::from_rgb(255, 194, 80))
            } else {
                RichText::new("☆")
            };
            if ui
                .add_sized([27., 38.], egui::Button::new(star.size(19.)).frame(false))
                .on_hover_text(if favorite {
                    "Remove from Favorites"
                } else {
                    "Add to Favorites"
                })
                .clicked()
            {
                if favorite {
                    self.groups.favorites.remove(&e.name);
                } else {
                    self.groups.favorites.insert(e.name.clone());
                }
            }
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 50.), egui::Sense::click());
            let mut selected = self.selected == Some(index);
            if let (true, View::Collection(i)) = (self.browser.membership, self.browser.view) {
                let members = &mut self.groups.collections[i].members;
                selected = members.contains(&e.name);
                if response.clicked() {
                    if selected {
                        members.remove(&e.name);
                    } else {
                        members.insert(e.name.clone());
                    }
                    selected = !selected;
                }
            } else {
                chosen = response.clicked();
            }
            let bg = if response.hovered() {
                ui.visuals().widgets.hovered.bg_fill
            } else if selected {
                Color32::from_rgb(90, 48, 63)
            } else {
                Color32::from_gray(36)
            };
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 7., bg);
            let texture = e
                .preview
                .get_or_insert_with(|| preview(ui.ctx(), &e.settings));
            let sample = Rect::from_center_size(
                rect.left_center() + egui::vec2(90., 0.),
                egui::vec2(176., 44.),
            );
            draw(ui, sample, texture, Color32::WHITE);
            let label = rect.left_center() + egui::vec2(185., -9.);
            let right = rect.right() - 32.;
            p.with_clip_rect(Rect::from_min_max(
                rect.min,
                egui::pos2(right, rect.bottom()),
            ))
            .text(
                label,
                egui::Align2::LEFT_CENTER,
                &e.name,
                egui::FontId::proportional(14.),
                Color32::WHITE,
            );
            let source = if index < self.factory_count {
                "Included"
            } else {
                "Saved"
            };
            p.text(
                label + egui::vec2(0., 18.),
                egui::Align2::LEFT_CENTER,
                format!("{} px   ·   {source}", e.settings.0.size.round()),
                egui::FontId::proportional(12.),
                Color32::from_gray(180),
            );
            if selected || self.browser.membership {
                p.text(
                    rect.right_center() - egui::vec2(17., 0.),
                    egui::Align2::CENTER_CENTER,
                    if selected { "✓" } else { "+" },
                    egui::FontId::proportional(17.),
                    Color32::WHITE,
                );
            }
            response.on_hover_text(&e.name);
        });
        chosen
    }
}

impl OxyLayerApp {
    pub(crate) fn brush_browser(&mut self, ctx: &egui::Context) {
        if !self.brushes.browsing() {
            return;
        }
        let mut picked = None;
        let mut export = None;
        let mut import = false;
        let modal = egui::Modal::new(egui::Id::unique("brush_browser"))
            .frame(
                egui::Frame::new()
                    .inner_margin(16.)
                    .corner_radius(14.)
                    .fill(Color32::from_rgb(26, 27, 31)),
            )
            .show(ctx, |ui| {
                let library = &mut self.brushes;
                let height = (ctx.content_rect().height() - 158.).clamp(235., 402.);
                ui.set_width(640.);
                ui.visuals_mut().override_text_color = Some(Color32::from_gray(228));
                ui.spacing_mut().item_spacing.y = 5.;
                ui.horizontal(|ui| {
                    ui.heading("Brush library");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Done").clicked() {
                            ui.close();
                        }
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut library.browser.search)
                                .desired_width(205.)
                                .hint_text("Search brush names"),
                        );
                        if field.changed() {
                            library.browser.message.clear();
                        }
                    });
                });
                ui.separator();
                ui.horizontal_top(|ui| {
                    // Bound the vertical separator so the modal cannot grow on each frame.
                    ui.set_height(height + 42.);
                    ui.vertical(|ui| library.sidebar(ui, height));
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        library.collection_controls(ui);
                        let visible = library.visible();
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .id_salt((
                                "brush rows",
                                library.browser.view,
                                library.browser.membership,
                            ))
                            .max_height(height - 28.)
                            .show_rows(ui, 50., visible.len(), |ui, rows| {
                                if visible.is_empty() {
                                    ui.weak(if !library.browser.search.is_empty() {
                                        "No matching brushes."
                                    } else if library.browser.view == View::Favorites {
                                        "Star a brush in All brushes to see it here."
                                    } else if library.browser.view == View::Saved {
                                        "Use Save… in the inspector to create a brush."
                                    } else {
                                        "Choose Edit brushes to add brushes."
                                    });
                                }
                                for row in rows {
                                    let i = visible[row];
                                    if library.row(ui, i) {
                                        picked = Some(i);
                                    }
                                }
                            });
                        ui.separator();
                        ui.horizontal(|ui| {
                            import = ui.button("Import pack…").clicked();
                            let count = visible.len();
                            if ui
                                .add_enabled(
                                    !library.browser.membership
                                        && (1..=MAX_BRUSHES).contains(&count),
                                    egui::Button::new(format!("Export pack ({count})…")),
                                )
                                .on_hover_text("Save the listed presets as an OxyLayer brush pack")
                                .on_disabled_hover_text(
                                    "Finish editing and show 1 to 64 brushes to export.",
                                )
                                .clicked()
                            {
                                export = Some(visible);
                            }
                            ui.add(egui::Label::new(library.view_name()).truncate());
                        });
                    });
                });
                ui.add(
                    egui::Label::new(RichText::new(&library.browser.message).small()).truncate(),
                )
                .on_hover_text(&library.browser.message);
            });
        if let Some(i) = picked {
            self.brushes
                .select(i, &mut self.brush_settings, &mut self.stroke_options);
        }
        if modal.should_close() || picked.is_some() {
            let b = &mut self.brushes.browser;
            b.switch(b.view);
            b.open = false;
        }
        let label = "OxyLayer brush pack";
        let ext = "oxybrush";
        if import {
            if let Some(path) = self.file_dialog().add_filter(label, &[ext]).pick_file() {
                self.brushes.browser.message = match self.brushes.import_pack(&path) {
                    Ok(n) => {
                        format!("Imported {n} into a new collection. Existing brushes were kept.")
                    }
                    Err(e) => format!("Could not import pack. {e}"),
                };
            }
        }
        if let Some(indices) = export {
            if let Some(path) = self.choose_named_path(label, ext, Some("Brushes")) {
                self.brushes.browser.message = match self.brushes.export_pack(&path, &indices) {
                    Ok(()) => format!("Saved {} brushes to {}", indices.len(), path.display()),
                    Err(e) => format!("Could not export pack. {e}"),
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brushes::{profile, tests::Memory, Edit};

    #[test]
    fn browser_stays_inside_the_minimum_window_across_frames() {
        let mut app = OxyLayerApp::new(None);
        app.brushes.open_browser();
        let ctx = egui::Context::default();
        let window = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        for _ in 0..8 {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(window),
                    ..Default::default()
                },
                |ui| app.brush_browser(ui.ctx()),
            )
            .textures_delta
            .clear();
        }
        let bounds = ctx
            .memory(|m| m.area_rect(egui::Id::unique("brush_browser")))
            .unwrap();
        assert!(window.contains_rect(bounds), "{bounds:?}");
    }

    #[test]
    fn saved_organization_follows_renames_and_deletion() {
        let (mut library, b, o) = Library::load(None);
        let active = profile(&b, o);
        library.edit = Some(Edit::Save("Draft".into()));
        library.commit(&active);
        let index = library.custom_index().unwrap();
        for name in ["Writing", "Travel"] {
            let mut c = Collection::new(name.into());
            c.members.insert("Draft".into());
            library.groups.collections.push(c);
        }
        assert!(!library.can_name_collection("writing", None));
        assert!(!library.can_name_collection("Favorites", None));
        assert!(library.can_name_collection("WRITING", Some(0)));
        library
            .groups
            .favorites
            .extend(["Round".into(), "Draft".into()]);
        library.edit = Some(Edit::Rename("Nib".into()));
        library.commit(&active);
        let mut store = Memory::default();
        library.save(&mut store, &b, o);
        let (mut library, _, _) = Library::load(Some(&store));
        for view in [
            View::Collection(0),
            View::Collection(1),
            View::Favorites,
            View::Saved,
        ] {
            library.browser.switch(view);
            library.browser.search = " NIB ".into();
            assert_eq!(library.visible(), [index]);
        }
        library.edit = Some(Edit::Delete);
        library.commit(&active);
        library.browser.switch(View::Favorites);
        assert_eq!(library.visible(), [0]);
        assert!(library
            .groups
            .collections
            .iter()
            .all(|c| c.members.is_empty()));
    }

    #[test]
    fn filtered_pack_carries_image_tip_and_dynamics_without_changing_document_or_color() {
        use crate::ActiveTool;
        use oxylayer_core::Rgba8;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tips.oxybrush");
        let (mut source, mut b, mut o) = Library::load(None);
        b.texture.mask = oxylayer_brush::TipMask::new(2, 1, vec![25, 255]);
        b.texture.angle_jitter = 78;
        o.pressure_scatter = true;
        let active = profile(&b, o);
        source.edit = Some(Edit::Save("Daisy".into()));
        source.commit(&active);
        source.browser.search = "dai".into();
        source.export_pack(&path, &source.visible()).unwrap();
        let mut app = OxyLayerApp::new(None);
        app.choose_tool(ActiveTool::Eraser);
        app.brush_settings.color = Rgba8::BLUE;
        let original = app.snapshot();
        let library = &mut app.brushes;
        let selected = library.selected;
        assert_eq!(library.import_pack(&path).unwrap(), 1);
        assert_eq!(library.selected, selected);
        assert_eq!(library.visible(), [library.factory_count]);
        assert_eq!(library.import_pack(&path).unwrap(), 1);
        assert_eq!(library.entries.len(), library.factory_count + 1);
        std::fs::remove_file(path).unwrap();
        library.select(
            library.visible()[0],
            &mut app.brush_settings,
            &mut app.stroke_options,
        );
        assert_eq!(profile(&app.brush_settings, app.stroke_options), active);
        assert!(app.brush_settings.is_eraser);
        assert_eq!(app.brush_settings.color, Rgba8::BLUE);
        assert_eq!(app.snapshot(), original);
        assert!(!app.history.can_undo());
    }
}
