//! Local sRGB swatches shared by the painting and design tools. Opacity
//! belongs to the target, so a palette can also be used for translucent fills.
mod sampler;

use crate::OxyLayerApp;
use eframe::{
    egui::{self, Color32, Ui},
    Storage,
};
use oxylayer_core::Rgba8;
use serde::{Deserialize, Serialize};

type Rgb = [u8; 3];
const RECENT: usize = 10;
const CAPACITY: usize = 60;

fn rgb(c: Rgba8) -> Rgb {
    [c.r, c.g, c.b]
}

fn hex([r, g, b]: Rgb) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn parse_hex(text: &str) -> Option<Rgb> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    match digits.len() {
        3 => Some([g * 17, (b >> 4) * 17, (b & 15) * 17]),
        6 => Some([r, g, b]),
        _ => None,
    }
}

fn set_rgb(target: &mut Rgba8, [r, g, b]: Rgb) {
    *target = Rgba8::new(r, g, b, target.a);
}

#[derive(Serialize, Deserialize)]
struct Palette {
    name: String,
    swatches: Vec<Rgb>,
}

enum Edit {
    Name { rename: bool, name: String },
    Delete,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Colors {
    background: Rgb,
    palettes: Vec<Palette>,
    active: usize,
    recent: Vec<Rgb>,
    expanded: bool,
    sampler: sampler::Settings,
    #[serde(skip)]
    edit: Option<Edit>,
    #[serde(skip)]
    input: Option<String>,
    #[serde(skip)]
    pending: Option<Rgb>,
}

impl Default for Colors {
    fn default() -> Self {
        let swatches = [
            0x161821u32,
            0x424555,
            0x73798C,
            0xB3B9C7,
            0xF8F6EE,
            0xFFF0BF,
            0xFFD0B5,
            0xFAB9C7,
            0xDDBDED,
            0xB8CCFF,
            0xFFFFFF,
            0x000000,
            0x278465,
            0x45C3B2,
            0x82D780,
            0xFFCF45,
            0xFF883C,
            0xFF3B5C,
            0xAB55C9,
            0x4163DC,
        ]
        .map(|n| {
            let [_, r, g, b] = n.to_be_bytes();
            [r, g, b]
        })
        .to_vec();
        Self {
            background: [255; 3],
            palettes: vec![Palette {
                name: "Studio".into(),
                swatches,
            }],
            active: 0,
            recent: Vec::new(),
            expanded: true,
            sampler: Default::default(),
            edit: None,
            input: None,
            pending: None,
        }
    }
}

impl Colors {
    pub(super) fn background(&self) -> Rgba8 {
        let [r, g, b] = self.background;
        Rgba8::rgb(r, g, b)
    }

    pub(super) fn load(storage: Option<&dyn Storage>, foreground: &mut Rgba8) -> Self {
        let Some((fg, mut colors)) =
            storage.and_then(|s| eframe::get_value::<(Rgba8, Self)>(s, "paint_colors"))
        else {
            return Self::default();
        };
        if colors.palettes.is_empty() {
            return Self::default();
        }
        *foreground = fg;
        colors.active = colors.active.min(colors.palettes.len() - 1);
        colors.recent.truncate(RECENT);
        colors
    }

    pub(super) fn save(&self, store: &mut dyn Storage, foreground: Rgba8) {
        eframe::set_value(store, "paint_colors", &(foreground, self));
    }

    fn remember(&mut self, value: Rgb) {
        self.recent.retain(|c| *c != value);
        self.recent.insert(0, value);
        self.recent.truncate(RECENT);
    }

    // Record a single final color for a picker drag, not every intermediate hue.
    pub(super) fn finish_picker(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.pointer.primary_down()) {
            if let Some(c) = self.pending.take() {
                self.remember(c);
            }
        }
    }

    fn valid_name(&self, name: &str, rename: bool) -> bool {
        let key = name.trim().to_lowercase();
        !key.is_empty()
            && name.chars().count() <= 32
            && !name.chars().any(char::is_control)
            && !self
                .palettes
                .iter()
                .enumerate()
                .any(|(i, p)| (!rename || i != self.active) && p.name.to_lowercase() == key)
    }

    fn commit(&mut self, edit: Edit) {
        match edit {
            Edit::Name { rename, name } if self.valid_name(&name, rename) => {
                let name = name.trim().to_owned();
                if rename {
                    self.palettes[self.active].name = name;
                } else {
                    self.active = self.palettes.len();
                    self.palettes.push(Palette {
                        name,
                        swatches: Vec::new(),
                    });
                }
            }
            Edit::Delete if self.palettes.len() > 1 => {
                self.palettes.remove(self.active);
                self.active = self.active.min(self.palettes.len() - 1);
            }
            _ => {}
        }
    }

    fn palette_header(&mut self, ui: &mut Ui, value: Rgb) {
        let mut focus = false;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("palette")
                .width(ui.available_width() - 104.)
                .truncate()
                .selected_text(&self.palettes[self.active].name)
                .show_ui(ui, |ui| {
                    for (i, p) in self.palettes.iter().enumerate() {
                        if ui.selectable_value(&mut self.active, i, &p.name).clicked() {
                            self.edit = None;
                        }
                    }
                });
            let list = &mut self.palettes[self.active].swatches;
            if ui
                .add_enabled(
                    list.len() < CAPACITY && !list.contains(&value),
                    egui::Button::new("+ Add"),
                )
                .on_hover_text("Save this color in the palette")
                .on_disabled_hover_text(if list.len() >= CAPACITY {
                    "Palette full (60 colors)"
                } else {
                    "Already saved"
                })
                .clicked()
            {
                list.push(value);
            }
            ui.menu_button("•••", |ui| {
                if ui.button("New palette…").clicked() {
                    self.edit = Some(Edit::Name {
                        rename: false,
                        name: String::new(),
                    });
                    focus = true;
                    ui.close();
                }
                if ui.button("Rename palette…").clicked() {
                    self.edit = Some(Edit::Name {
                        rename: true,
                        name: self.palettes[self.active].name.clone(),
                    });
                    focus = true;
                    ui.close();
                }
                if ui
                    .add_enabled(
                        self.palettes.len() > 1,
                        egui::Button::new("Delete palette…"),
                    )
                    .clicked()
                {
                    self.edit = Some(Edit::Delete);
                    ui.close();
                }
                if ui.button("Clear recent colors").clicked() {
                    self.recent.clear();
                    ui.close();
                }
            });
        });

        if let Some(mut edit) = self.edit.take() {
            let mut cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let save = ui
                .horizontal(|ui| {
                    let ok = match &mut edit {
                        Edit::Name { rename, name } => {
                            let field = ui.add(
                                egui::TextEdit::singleline(name)
                                    .hint_text("Palette name")
                                    .char_limit(32)
                                    .desired_width(ui.available_width() - 116.),
                            );
                            if focus {
                                field.request_focus();
                            }
                            let valid = self.valid_name(name, *rename);
                            ui.add_enabled(valid, egui::Button::new("Save"))
                                .on_disabled_hover_text("Use a unique palette name")
                                .clicked()
                                || (valid
                                    && field.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        }
                        Edit::Delete => {
                            ui.label("Delete this palette?");
                            ui.button("Delete").clicked()
                        }
                    };
                    cancel |= ui.button("Cancel").clicked();
                    ok
                })
                .inner;
            if !cancel {
                if save {
                    self.commit(edit);
                } else {
                    self.edit = Some(edit);
                }
            }
        }
    }

    pub(crate) fn palette_ui(&mut self, ui: &mut Ui, target: &mut Rgba8) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(5., 5.);
            self.palette_header(ui, rgb(*target));
            let list = &mut self.palettes[self.active].swatches;
            if list.is_empty() {
                ui.label("Choose a color, then click + Add.");
            }
            let (mut picked, remove) = grid(ui, list, rgb(*target), true);
            if let Some(i) = remove {
                list.remove(i);
            }
            if !self.recent.is_empty() {
                ui.label(egui::RichText::new("Recent").size(12.));
                picked = picked.or_else(|| grid(ui, &self.recent, rgb(*target), false).0);
            }
            if let Some(value) = picked {
                set_rgb(target, value);
                self.remember(value);
            }
        });
    }

    fn hex_field(&mut self, ui: &mut Ui, fg: &mut Rgba8) {
        let mut text = self.input.take().unwrap_or_else(|| hex(rgb(*fg)));
        let field = ui
            .add(
                egui::TextEdit::singleline(&mut text)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(68.)
                    .char_limit(12),
            )
            .on_hover_text("Hex color · #RGB or #RRGGBB");
        if field.has_focus() {
            if parse_hex(&text).is_none() {
                ui.painter().hline(
                    field.rect.x_range(),
                    field.rect.bottom(),
                    (1., Color32::LIGHT_RED),
                );
            }
            self.input = Some(text);
        } else if field.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if let Some(value) = parse_hex(&text) {
                if value != rgb(*fg) {
                    set_rgb(fg, value);
                    self.remember(value);
                }
            }
        }
    }
}

fn grid(
    ui: &mut Ui,
    swatches: &[Rgb],
    current: Rgb,
    editable: bool,
) -> (Option<Rgb>, Option<usize>) {
    let mut picked = None;
    let mut remove = None;
    let width = ((ui.available_width() - 9. * ui.spacing().item_spacing.x) / 10.).floor();
    for (row, items) in swatches.chunks(10).enumerate() {
        ui.horizontal(|ui| {
            for (col, &value) in items.iter().enumerate() {
                let [r, g, b] = value;
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(width, 21.), egui::Sense::click());
                let p = ui.painter();
                p.rect_filled(rect, 4., Color32::from_rgb(r, g, b));
                if value == current || response.hovered() {
                    p.rect_stroke(
                        rect.expand(1.),
                        5.,
                        (1.5, Color32::WHITE),
                        egui::StrokeKind::Outside,
                    );
                    p.rect_stroke(rect, 4., (1., Color32::BLACK), egui::StrokeKind::Inside);
                }
                if response.clicked() {
                    picked = Some(value);
                }
                response.context_menu(|ui| {
                    if ui.button("Copy hex").clicked() {
                        ui.ctx().copy_text(hex(value));
                        ui.close();
                    }
                    if editable && ui.button("Remove swatch").clicked() {
                        remove = Some(row * 10 + col);
                        ui.close();
                    }
                });
                response.on_hover_text(hex(value));
            }
        });
    }
    (picked, remove)
}

impl OxyLayerApp {
    pub(super) fn swap_colors(&mut self) {
        let fg = &mut self.brush_settings.color;
        let old = rgb(*fg);
        set_rgb(fg, self.colors.background);
        self.colors.background = old;
    }

    pub(super) fn reset_colors(&mut self) {
        self.brush_settings.color = Rgba8::BLACK;
        self.colors.background = [255; 3];
    }

    pub(super) fn paint_colors(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.spacing_mut().interact_size.x = 32.;
            let fg = &mut self.brush_settings.color;
            let response = if self.active_tool == crate::ActiveTool::Pen {
                let mut bytes = fg.to_array();
                let r = ui.color_edit_button_srgba_unmultiplied(&mut bytes);
                if r.changed() {
                    *fg = Rgba8::from_array(bytes);
                }
                r
            } else {
                let mut c = rgb(*fg);
                let r = ui.color_edit_button_srgb(&mut c);
                if r.changed() {
                    set_rgb(fg, c);
                }
                r
            };
            if response.on_hover_text("Foreground").changed() {
                self.colors.pending = Some(rgb(*fg));
            }
            if ui
                .button("⇄")
                .on_hover_text("Swap colors (X) · Reset to black and white (D)")
                .clicked()
            {
                self.swap_colors();
            }
            if ui
                .color_edit_button_srgb(&mut self.colors.background)
                .on_hover_text("Background")
                .changed()
            {
                self.colors.pending = Some(self.colors.background);
            }
            self.colors.hex_field(ui, &mut self.brush_settings.color);
            ui.toggle_value(&mut self.colors.expanded, "Swatches");
        });
        if self.colors.expanded {
            self.colors.palette_ui(ui, &mut self.brush_settings.color);
        }
    }

    pub(super) fn remember_ink(&mut self) {
        self.colors.remember(rgb(self.brush_settings.color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Store(String);
    impl Storage for Store {
        fn get_string(&self, _: &str) -> Option<String> {
            Some(self.0.clone())
        }
        fn set_string(&mut self, _: &str, value: String) {
            self.0 = value;
        }
        fn remove_string(&mut self, _: &str) {
            self.0.clear();
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn hex_entry_is_strict_and_swatch_changes_preserve_opacity() {
        assert_eq!(parse_hex("  #aBc "), Some([170, 187, 204]));
        assert_eq!(parse_hex("0fE208"), Some([15, 226, 8]));
        for value in [
            "", "#", "##123", "+12345", "ab", "1234", "0044ff00", "ü1234", "red",
        ] {
            assert_eq!(parse_hex(value), None);
        }
        let mut target = Rgba8::new(80, 70, 40, 95);
        set_rgb(&mut target, parse_hex("#056").unwrap());
        assert_eq!(target, Rgba8::new(0, 85, 102, 95));
        assert_eq!(hex(rgb(target)), "#005566");
    }

    #[test]
    fn palette_edits_and_recent_colors_survive_reload_without_changing_artwork() {
        let mut app = OxyLayerApp::new(None);
        let initial = app.snapshot();
        let fg = app.brush_settings.color;
        app.swap_colors();
        assert_eq!(app.brush_settings.color, Rgba8::WHITE);
        assert_eq!(app.colors.background, rgb(fg));
        let colors = &mut app.colors;
        colors.commit(Edit::Name {
            rename: false,
            name: " Sky ".into(),
        });
        assert_eq!(colors.active, 1);
        assert!(!colors.valid_name("sky", false));
        assert!(!colors.valid_name("  ", true));
        assert!(!colors.valid_name("Studio", true));
        colors.palettes[1].swatches.push([9, 8, 7]);
        colors.commit(Edit::Name {
            rename: true,
            name: "Dawn".into(),
        });
        for i in 0..15 {
            colors.remember([i; 3]);
        }
        colors.remember([8; 3]);
        let mut store = Store::default();
        colors.save(&mut store, app.brush_settings.color);
        assert_eq!(app.snapshot(), initial);
        assert!(!app.history.can_undo());
        let mut foreground = Rgba8::BLACK;
        let mut loaded = Colors::load(Some(&store), &mut foreground);
        assert_eq!(foreground, Rgba8::WHITE);
        assert_eq!(loaded.background, rgb(fg));
        assert_eq!(loaded.active, 1);
        assert_eq!(loaded.palettes[1].name, "Dawn");
        assert_eq!(loaded.palettes[1].swatches, [[9, 8, 7]]);
        assert_eq!(loaded.recent.len(), RECENT);
        assert_eq!(loaded.recent[0], [8; 3]);
        assert_eq!(loaded.recent[1], [14; 3]);
        assert_eq!(loaded.recent.iter().filter(|&&c| c == [8; 3]).count(), 1);
        loaded.commit(Edit::Delete);
        loaded.commit(Edit::Delete);
        assert_eq!(loaded.active, 0);
        assert_eq!(loaded.palettes.len(), 1);
    }
}
