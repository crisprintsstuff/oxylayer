//! The local brush library is independent of documents, colors and undo history.
mod browser;
mod pack;
use crate::OxyLayerApp;
use eframe::{
    egui::{self, Color32, Rect, TextureHandle, Ui},
    Storage,
};
use oxylayer_brush::{BrushSettings, BrushStroke, BrushTip, StrokeInk, StrokeOptions, TipMask};
use oxylayer_core::{PixelBuffer, Rgba8};

type Profile = (BrushSettings, StrokeOptions);

fn profile(brush: &BrushSettings, options: StrokeOptions) -> Profile {
    (
        BrushSettings {
            color: Rgba8::WHITE,
            is_eraser: false,
            ..brush.clone()
        },
        options,
    )
}

fn usable((b, o): &Profile) -> bool {
    (1. ..=512.).contains(&b.size)
        && [b.hardness, b.opacity, b.flow]
            .into_iter()
            .all(|v| (0. ..=1.).contains(&v))
        && (0.01..=2.).contains(&b.spacing)
        && (5..=100).contains(&o.tip.roundness)
        && (-180..=180).contains(&o.tip.angle)
        && o.stabilization <= 100
        && o.min_size <= 100
        && (10..=90).contains(&o.pressure_midpoint)
        && o.blend_mode != oxylayer_core::BlendMode::Dissolve
        && b.texture.valid()
        && b.texture.mask.as_ref().is_none_or(|m| m.has_coverage())
}

struct Entry {
    name: String,
    settings: Profile,
    preview: Option<TextureHandle>,
}

impl Entry {
    fn new(name: &str, settings: Profile) -> Self {
        Self {
            name: name.into(),
            settings,
            preview: None,
        }
    }
}

fn builtins() -> Vec<Entry> {
    let make = |name, size, hardness, opacity, flow, spacing, roundness, angle, pressure_size| {
        let settings = BrushSettings {
            texture: Default::default(),
            size,
            hardness,
            opacity,
            flow,
            spacing,
            color: Rgba8::WHITE,
            is_eraser: false,
        };
        let options = StrokeOptions {
            tip: BrushTip { roundness, angle },
            pressure_size,
            ..Default::default()
        };
        Entry::new(name, (settings, options))
    };
    let mut entries = vec![
        make("Round", 28., 0.8, 1., 1., 0.15, 100, 0, false),
        make("Fine ink", 5., 1., 1., 1., 0.1, 100, 0, true),
        make("Soft airbrush", 96., 0., 0.8, 0.07, 0.08, 100, 0, false),
        make("Chisel", 34., 1., 1., 1., 0.05, 18, -38, false),
        make("Highlighter", 42., 1., 0.4, 1., 0.07, 35, 65, false),
        make("Dotted", 14., 1., 1., 1., 1.6, 100, 0, false),
    ];
    let mut charcoal = make("Charcoal", 42., 0.4, 1., 0.68, 0.09, 78, -25, false);
    let mut spatter = make("Spatter", 10., 1., 1., 1., 0.36, 100, 0, false);
    let mut blossom = make("Blossom", 32., 1., 1., 1., 1.1, 100, 0, false);
    charcoal.settings.0.texture.grain = 92;
    charcoal.settings.0.texture.grain_size = 2;
    charcoal.settings.0.texture.size_jitter = 20;
    spatter.settings.0.texture.scatter = 230;
    spatter.settings.0.texture.size_jitter = 80;
    spatter.settings.1.pressure_scatter = true;
    let petals = (0..96 * 96)
        .map(|i| {
            let p = glam::vec2((i % 96) as f32 - 47.5, (i / 96) as f32 - 47.5);
            let edge = 34. + 12. * (5. * p.to_angle()).cos();
            let r = p.length();
            (255. * (edge - r + 0.5).min(r - 6.).clamp(0., 1.)) as u8
        })
        .collect();
    let t = &mut blossom.settings.0.texture;
    t.mask = TipMask::new(96, 96, petals);
    t.angle_jitter = 65;
    t.size_jitter = 30;
    t.scatter = 20;
    entries.extend([charcoal, spatter, blossom]);
    entries
}

#[derive(Default, PartialEq)]
pub(super) enum Section {
    #[default]
    Tip,
    Texture,
    Stroke,
}

enum Edit {
    Save(String),
    Rename(String),
    Delete,
}

pub(super) struct Library {
    pub(super) section: Section,
    entries: Vec<Entry>,
    browser: browser::Browser,
    groups: browser::Groups,
    factory_count: usize,
    selected: Option<usize>,
    edit: Option<Edit>,
    live: Option<(Profile, TextureHandle)>,
}

impl Library {
    pub(super) fn load(storage: Option<&dyn Storage>) -> (Self, BrushSettings, StrokeOptions) {
        let entries = builtins();
        let mut library = Self {
            section: Section::default(),
            factory_count: entries.len(),
            browser: Default::default(),
            groups: storage
                .and_then(|s| eframe::get_value(s, "brush_groups"))
                .unwrap_or_default(),
            entries,
            selected: None,
            edit: None,
            live: None,
        };
        let mut active = library.entries[0].settings.clone();
        if let Some(store) = storage {
            let custom: Vec<(String, Profile)> =
                eframe::get_value(store, "brush_library").unwrap_or_default();
            // A new factory name may already belong to a user's saved preset.
            // Keep the saved name so the last active brush still resolves.
            for entry in &mut library.entries {
                while custom
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(&entry.name))
                {
                    entry.name.push_str(" •");
                }
            }
            for (name, settings) in custom {
                if library.valid_name(&name, None) && usable(&settings) {
                    library.entries.push(Entry::new(&name, settings));
                }
            }
            let saved = (
                eframe::get_value(store, "brush_tip").unwrap_or_else(|| active.0.clone()),
                eframe::get_value(store, "stroke_options").unwrap_or_default(),
            );
            if usable(&saved) {
                active = saved;
            }
            if let Some(name) = eframe::get_value::<String>(store, "brush_name") {
                library.selected = library.entries.iter().position(|e| e.name == name);
            }
        }
        if library.selected.is_none() {
            library.selected = library.entries.iter().position(|e| e.settings == active);
        }
        active.0.color = Rgba8::new(255, 59, 92, 255);
        active.0.is_eraser = false;
        (library, active.0, active.1)
    }

    pub(super) fn save(&self, store: &mut dyn Storage, b: &BrushSettings, options: StrokeOptions) {
        let custom = self.entries[self.factory_count..]
            .iter()
            .map(|e| (&e.name, &e.settings))
            .collect::<Vec<_>>();
        eframe::set_value(store, "brush_library", &custom);
        eframe::set_value(store, "brush_groups", &self.groups);
        eframe::set_value(store, "brush_tip", &profile(b, options).0);
        eframe::set_value(store, "stroke_options", &options);
        eframe::set_value(
            store,
            "brush_name",
            &self.selected.map_or("", |i| self.entries[i].name.as_str()),
        );
    }

    fn valid_name(&self, name: &str, except: Option<usize>) -> bool {
        !name.trim().is_empty()
            && name.chars().count() <= 40
            && !self.entries.iter().enumerate().any(|(i, e)| {
                Some(i) != except && e.name.to_lowercase() == name.trim().to_lowercase()
            })
    }

    fn select(&mut self, index: usize, brush: &mut BrushSettings, options: &mut StrokeOptions) {
        let (b, o) = &self.entries[index].settings;
        *brush = BrushSettings {
            color: brush.color,
            is_eraser: brush.is_eraser,
            ..b.clone()
        };
        *options = *o;
        self.selected = Some(index);
        self.edit = None;
    }

    pub(super) fn open_browser(&mut self) {
        self.edit = None;
        self.browser.open = true;
    }

    fn custom_index(&self) -> Option<usize> {
        self.selected.filter(|&i| i >= self.factory_count)
    }

    fn commit(&mut self, active: &Profile) {
        match self.edit.take() {
            Some(Edit::Save(name)) if self.valid_name(&name, None) => {
                self.selected = Some(self.entries.len());
                self.entries.push(Entry::new(name.trim(), active.clone()));
            }
            Some(Edit::Rename(name)) if self.valid_name(&name, self.selected) => {
                if let Some(i) = self.custom_index() {
                    self.groups
                        .replace(&self.entries[i].name, Some(name.trim()));
                    self.entries[i].name = name.trim().into();
                }
            }
            Some(Edit::Delete) => {
                if let Some(i) = self.custom_index() {
                    self.groups.replace(&self.entries[i].name, None);
                    self.entries.remove(i);
                    self.selected = None;
                }
            }
            _ => {}
        }
    }

    fn edit_ui(&mut self, ui: &mut Ui, active: &Profile, focus: bool) {
        let Some(mut edit) = self.edit.take() else {
            return;
        };
        let rename = matches!(edit, Edit::Rename(_));
        let mut ok = false;
        let mut cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
        match &mut edit {
            Edit::Delete => {
                ui.label("Delete this saved brush?");
                ui.horizontal(|ui| {
                    ok = ui.button("Delete").clicked();
                    cancel |= ui.button("Cancel").clicked();
                });
            }
            Edit::Save(name) | Edit::Rename(name) => {
                let field = ui.add(
                    egui::TextEdit::singleline(name)
                        .hint_text("Brush name")
                        .char_limit(40)
                        .desired_width(f32::INFINITY),
                );
                if focus {
                    field.request_focus();
                }
                let valid = self.valid_name(name, if rename { self.selected } else { None });
                if !valid && !name.is_empty() {
                    ui.weak("Choose a unique, nonempty name.");
                }
                ui.horizontal(|ui| {
                    ok = ui
                        .add_enabled(
                            valid,
                            egui::Button::new(if rename { "Rename" } else { "Save" }),
                        )
                        .clicked()
                        || (valid
                            && field.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    cancel |= ui.button("Cancel").clicked();
                });
            }
        }
        if !cancel {
            self.edit = Some(edit);
            if ok {
                self.commit(active);
            }
        }
    }
}

// A short, scaled sample painted by the same path, pressure and coverage
// code as the canvas. Cache textures until their brush settings change.
fn preview(ctx: &egui::Context, settings: &Profile) -> TextureHandle {
    let (mut brush, options) = settings.clone();
    let reach = 0.7 + brush.texture.scatter as f32 * 0.01;
    brush.size = (brush.size.sqrt() * 3.6).clamp(3., 34.).min(23. / reach);
    let amplitude = (30. - brush.size * reach).clamp(6., 13.);
    let mut image = PixelBuffer::new(256, 64);
    let mut ink = StrokeInk::new(&image, options.tip);
    let mut path = BrushStroke::new(brush, options);
    let mut stamp = |p, b: &BrushSettings| {
        ink.stamp(&mut image, p, b, |_| 1.);
    };
    for i in 0..=60 {
        let t = i as f32 / 60.;
        let pos = glam::vec2(
            24. + 208. * t,
            32. - amplitude * (t * std::f32::consts::TAU).sin(),
        );
        path.sample(
            pos,
            Some(0.2 + 0.8 * (t * std::f32::consts::PI).sin()),
            &mut stamp,
        );
    }
    path.finish(&mut stamp);
    ctx.load_texture(
        "brush preview",
        egui::ColorImage::from_rgba_unmultiplied([256, 64], image.as_raw()),
        egui::TextureOptions::LINEAR,
    )
}

fn draw(ui: &Ui, rect: Rect, texture: &TextureHandle, tint: Color32) {
    ui.painter().image(
        texture.id(),
        rect,
        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        tint,
    );
}

impl OxyLayerApp {
    pub(super) fn brush_library(&mut self, ui: &mut Ui) {
        let library = &mut self.brushes;
        let mut active = profile(&self.brush_settings, self.stroke_options);
        let mut focus = false;
        let label = library.selected.map_or_else(
            || "Custom".to_owned(),
            |i| {
                let e = &library.entries[i];
                if e.settings == active {
                    e.name.clone()
                } else {
                    format!("{} *", e.name)
                }
            },
        );
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("brush library")
                .width(ui.available_width() - 98.)
                .height(300.)
                .truncate()
                .selected_text(label)
                .show_ui(ui, |ui| {
                    ui.set_min_width(226.);
                    ui.spacing_mut().item_spacing.y = 3.;
                    let mut picked = None;
                    for (i, e) in library.entries.iter_mut().enumerate() {
                        if i == 0 {
                            ui.weak("Included");
                        }
                        if i == library.factory_count {
                            ui.separator();
                            ui.weak("My brushes");
                        }
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 34.),
                            egui::Sense::click(),
                        );
                        if ui.is_rect_visible(rect) {
                            let texture = e
                                .preview
                                .get_or_insert_with(|| preview(ui.ctx(), &e.settings));
                            if response.hovered() || library.selected == Some(i) {
                                ui.painter().rect_filled(
                                    rect,
                                    5.,
                                    if response.hovered() {
                                        ui.visuals().widgets.hovered.bg_fill
                                    } else {
                                        Color32::from_rgb(90, 48, 63)
                                    },
                                );
                            }
                            let sample = Rect::from_center_size(
                                rect.left_center() + egui::vec2(50., 0.),
                                egui::vec2(100., 30.),
                            );
                            draw(ui, sample, texture, Color32::WHITE);
                            let text = rect.shrink2(egui::vec2(4., 0.));
                            ui.painter()
                                .with_clip_rect(text.intersect(ui.clip_rect()))
                                .text(
                                    rect.left_center() + egui::vec2(105., 0.),
                                    egui::Align2::LEFT_CENTER,
                                    &e.name,
                                    egui::FontId::proportional(13.),
                                    Color32::WHITE,
                                );
                        }
                        if response.clicked() {
                            picked = Some(i);
                            ui.close();
                        }
                        response.on_hover_text(format!("{} · {} px", e.name, e.settings.0.size));
                    }
                    if let Some(i) = picked {
                        library.select(i, &mut self.brush_settings, &mut self.stroke_options);
                        active = library.entries[i].settings.clone();
                    }
                });
            if ui
                .button("Save…")
                .on_hover_text("Save as a new brush")
                .clicked()
            {
                library.edit = Some(Edit::Save(String::new()));
                focus = true;
            }
            ui.menu_button("•••", |ui| {
                let reset = if library.selected.is_some() {
                    "Reset to preset"
                } else {
                    "Reset to Round"
                };
                if ui.button(reset).clicked() {
                    let i = library.selected.unwrap_or(0);
                    library.select(i, &mut self.brush_settings, &mut self.stroke_options);
                    active = library.entries[i].settings.clone();
                    ui.close();
                }
                if let Some(i) = library.custom_index() {
                    if ui.button("Update preset").clicked() {
                        library.entries[i].settings = active.clone();
                        library.entries[i].preview = None;
                        library.edit = None;
                        ui.close();
                    }
                    if ui.button("Rename…").clicked() {
                        library.edit = Some(Edit::Rename(library.entries[i].name.clone()));
                        focus = true;
                        ui.close();
                    }
                    if ui.button("Delete…").clicked() {
                        library.edit = Some(Edit::Delete);
                        ui.close();
                    }
                }
            });
        });
        library.edit_ui(ui, &active, focus);
        if library.live.as_ref().is_none_or(|(p, _)| p != &active) {
            let texture = preview(ui.ctx(), &active);
            library.live = Some((active, texture));
        }
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 58.), egui::Sense::hover());
        let c = self.brush_settings.color;
        let tint = if self.brush_settings.is_eraser || self.select.editing.is_some() {
            Color32::WHITE
        } else {
            Color32::from_rgb(c.r, c.g, c.b)
        };
        let bg = if tint.intensity() < 0.25 {
            Color32::from_gray(220)
        } else {
            Color32::from_gray(18)
        };
        ui.painter().rect_filled(rect, 7., bg);
        draw(ui, rect, &library.live.as_ref().unwrap().1, tint);
        response.on_hover_text("Scaled stroke preview with simulated pen pressure");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    pub(super) struct Memory(std::collections::HashMap<String, String>);
    impl Storage for Memory {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_owned(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn save_rename_reload_and_delete_preserve_the_tool_color_and_document() {
        let mut app = OxyLayerApp::new(None);
        let original = app.snapshot();
        app.choose_tool(crate::ActiveTool::Eraser);
        app.brush_settings.color = Rgba8::BLUE;
        let library = &mut app.brushes;
        let mut store = Memory::default();
        for i in 0..library.factory_count {
            library.select(i, &mut app.brush_settings, &mut app.stroke_options);
            assert!(app.brush_settings.is_eraser);
            assert_eq!(app.brush_settings.color, Rgba8::BLUE);
            assert!(usable(&library.entries[i].settings));
        }
        app.stroke_options.tip = BrushTip {
            roundness: 23,
            angle: 48,
        };
        app.stroke_options.pressure_size = true;
        app.stroke_options.stabilization = 35;
        app.stroke_options.pressure_midpoint = 62;
        app.stroke_options.blend_mode = oxylayer_core::BlendMode::Screen;
        let active = profile(&app.brush_settings, app.stroke_options);
        library.edit = Some(Edit::Save(" Nib ".into()));
        library.commit(&active);
        assert!(!library.valid_name("nib", None));
        assert!(!library.valid_name(" ROUND ", None));
        assert!(!library.valid_name("   ", None));
        library.edit = Some(Edit::Rename("Lettering".into()));
        library.commit(&active);
        library.save(&mut store, &app.brush_settings, app.stroke_options);
        assert_eq!(app.snapshot(), original);
        assert!(!app.history.can_undo());
        let (mut reloaded, b, o) = Library::load(Some(&store));
        let i = reloaded.custom_index().unwrap();
        assert_eq!(reloaded.entries[i].name, "Lettering");
        assert_eq!(reloaded.entries[i].settings, active);
        assert_eq!(profile(&b, o), active);
        assert!(!b.is_eraser);
        reloaded.edit = Some(Edit::Delete);
        reloaded.commit(&active);
        assert_eq!(reloaded.entries.len(), reloaded.factory_count);
        assert!(reloaded.selected.is_none());
        reloaded.selected = Some(0);
        reloaded.edit = Some(Edit::Delete);
        reloaded.commit(&active);
        assert_eq!(reloaded.entries.len(), reloaded.factory_count);
    }

    #[test]
    fn existing_smoothing_preferences_load_with_round_tip_and_invalid_profiles_are_skipped() {
        let mut store = Memory::default();
        store.set_string("stroke_options","(smoothing:true,stabilization:56,catch_up:false,finish_at_cursor:true,pressure_size:true,pressure_opacity:false,pressure_flow:true)".into());
        let mut bad = builtins()[0].settings.clone();
        bad.0.size = 100000.;
        eframe::set_value(&mut store, "brush_library", &vec![("Bad", bad)]);
        let (library, _, o) = Library::load(Some(&store));
        assert_eq!(library.entries.len(), library.factory_count);
        assert_eq!(o.stabilization, 56);
        assert_eq!(o.pressure_midpoint, 50);
        assert_eq!(o.blend_mode, oxylayer_core::BlendMode::Normal);
        assert!(!o.catch_up && o.pressure_size && o.pressure_flow);
        assert_eq!(o.tip, BrushTip::default());
    }

    #[test]
    fn image_presets_keep_their_masks_and_new_factory_names_do_not_hide_saved_brushes() {
        let mut store = Memory::default();
        let (mut library, mut b, mut o) = Library::load(None);
        let flower = library
            .entries
            .iter()
            .position(|e| e.name == "Blossom")
            .unwrap();
        library.select(flower, &mut b, &mut o);
        o.pressure_grain = true;
        o.min_size = 17;
        b.texture.grain = 85;
        let active = profile(&b, o);
        library.edit = Some(Edit::Save("Garden".into()));
        library.commit(&active);
        library.save(&mut store, &b, o);
        let (loaded, brush, options) = Library::load(Some(&store));
        assert_eq!(profile(&brush, options), active);
        assert_eq!(
            loaded.entries[loaded.custom_index().unwrap()].settings,
            active
        );
        eframe::set_value(&mut store, "brush_library", &vec![("Spatter", &active)]);
        eframe::set_value(&mut store, "brush_name", &"Spatter");
        let (loaded, _, _) = Library::load(Some(&store));
        assert_eq!(
            loaded.entries[loaded.custom_index().unwrap()].settings,
            active
        );
    }
}
