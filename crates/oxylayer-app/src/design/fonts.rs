use super::*;
use oxylayer_vector::system_fonts;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Browser {
    filter: String,
    sample: String,
    starred: bool,
    previews: HashMap<String, Option<egui::TextureHandle>>,
}

impl Browser {
    fn preview(&mut self, ui: &mut egui::Ui, text: &TextData, key: &str) -> bool {
        if self.previews.len() >= 96 && !self.previews.contains_key(key) {
            self.previews.clear();
        }
        let image = self.previews.entry(key.into()).or_insert_with(|| {
            let sample = TextData {
                font: text.font,
                system_font: text.system_font.clone(),
                text: self.sample.clone(),
                font_size: 24.,
                ..Default::default()
            };
            if sample.missing_font() {
                return None;
            }
            let drawing = sample.drawing();
            let pixels = drawing.render((144. / drawing.size.max_element()).min(2.));
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [pixels.width() as usize, pixels.height() as usize],
                pixels.as_raw(),
            );
            Some(
                ui.ctx()
                    .load_texture(key, image, egui::TextureOptions::LINEAR),
            )
        });
        if let Some(image) = image {
            ui.add(
                egui::Image::new(&*image)
                    .fit_to_exact_size(egui::vec2(64., 28.))
                    .maintain_aspect_ratio(true),
            );
            true
        } else {
            ui.weak("N/A");
            false
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        text: &mut TextData,
        favorites: &mut Vec<String>,
    ) {
        let fallback = match text.font {
            Font::Ubuntu => "Ubuntu Light",
            Font::Hack => "Hack Regular",
        };
        if text.missing_font() {
            ui.colored_label(
                Color32::LIGHT_RED,
                format!("Missing font · using {fallback} until replaced"),
            );
        }
        let label = text.system_font.as_deref().unwrap_or(fallback);
        egui::ComboBox::from_id_salt("typeface")
            .width(ui.available_width())
            .height(340.)
            .truncate()
            .selected_text(label)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                let mut sample: String = text
                    .text
                    .trim()
                    .chars()
                    .take_while(|c| !c.is_whitespace())
                    .take(6)
                    .collect();
                if sample.is_empty() {
                    sample = "Aa".into();
                }
                if self.sample != sample {
                    self.sample = sample;
                    self.previews.clear();
                }
                ui.set_width(284.);
                ui.spacing_mut().item_spacing = egui::vec2(5., 4.);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .hint_text("Search family, weight, style")
                            .desired_width(216.),
                    );
                    ui.toggle_value(&mut self.starred, "★ Only");
                });
                let query = self.filter.trim().to_lowercase();
                let bundled = [("Ubuntu Light", Font::Ubuntu), ("Hack Regular", Font::Hack)];
                let choices: Vec<_> = bundled
                    .into_iter()
                    .map(|(name, font)| (name, format!("{name} · Bundled"), Some(font)))
                    .chain(system_fonts().iter().map(|f| {
                        (
                            f.name.as_str(),
                            format!("{} · {}{} {}", f.family, f.weight, f.width, f.slant),
                            None,
                        )
                    }))
                    .filter(|(key, name, _)| {
                        (!self.starred || favorites.iter().any(|f| f == key))
                            && (query.is_empty()
                                || name.to_lowercase().contains(&query)
                                || key.to_lowercase().contains(&query))
                    })
                    .collect();
                if choices.is_empty() {
                    ui.weak("No matching fonts");
                }
                egui::ScrollArea::vertical().max_height(274.).show_rows(
                    ui,
                    30.,
                    choices.len(),
                    |ui, rows| {
                        for row in rows {
                            let (key, name, bundled) = &choices[row];
                            ui.push_id(key, |ui| {
                                ui.horizontal(|ui| {
                                    ui.set_height(30.);
                                    let favorite = favorites.iter().position(|f| f == key);
                                    if ui
                                        .selectable_label(
                                            favorite.is_some(),
                                            if favorite.is_some() { "★" } else { "☆" },
                                        )
                                        .on_hover_text("Favorite")
                                        .clicked()
                                    {
                                        if let Some(i) = favorite {
                                            favorites.remove(i);
                                        } else {
                                            favorites.push((*key).into());
                                        }
                                    }
                                    let choice = TextData {
                                        font: bundled.unwrap_or(text.font),
                                        system_font: bundled.is_none().then(|| (*key).to_string()),
                                        ..Default::default()
                                    };
                                    let available = self.preview(ui, &choice, key);
                                    let selected = text.system_font == choice.system_font
                                        && text.font == choice.font;
                                    let button =
                                        egui::Button::selectable(selected, name).truncate();
                                    if ui
                                        .add_enabled(available, button)
                                        .on_hover_text(*key)
                                        .clicked()
                                    {
                                        text.font = choice.font;
                                        text.system_font = choice.system_font;
                                        ui.close();
                                    }
                                })
                            });
                        }
                    },
                );
            });
    }
}
