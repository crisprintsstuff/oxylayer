//! Image clipboard, selection commands and the shared Edit menu.
mod movement;
use crate::{layer_ui::Action, project_ui::styled_menu, ActiveTool, OxyLayerApp};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use glam::Vec2;
use oxylayer_core::{Document, Layer, LayerKind, PixelBuffer, Selection};

#[derive(Default)]
pub(super) struct Editor {
    // On X11 the clipboard owner must live past the copy operation.
    system: Option<arboard::Clipboard>,
    last: Option<Clip>,
    moving: Option<movement::Move>,
}

struct Clip {
    image: PixelBuffer,
    origin: Vec2,
}

impl Editor {
    fn system(&mut self) -> Result<&mut arboard::Clipboard, &'static str> {
        if self.system.is_none() {
            self.system = arboard::Clipboard::new().ok();
        }
        self.system
            .as_mut()
            .ok_or("Could not open the system clipboard.")
    }

    fn write(&mut self, clip: Clip) -> Result<(), &'static str> {
        let image = &clip.image;
        self.system()?
            .set_image(arboard::ImageData {
                width: image.width() as usize,
                height: image.height() as usize,
                bytes: image.as_raw().into(),
            })
            .map_err(|_| "Could not copy the image. The original is unchanged.")?;
        self.last = Some(clip);
        Ok(())
    }

    fn read(&mut self) -> Result<PixelBuffer, &'static str> {
        let image = self
            .system()?
            .get_image()
            .map_err(|_| "No readable image on the clipboard.")?;
        PixelBuffer::from_raw(
            image.width as u32,
            image.height as u32,
            image.bytes.into_owned(),
        )
        .ok_or("Invalid clipboard image.")
    }

    // egui converts clipboard RGBA to premultiplied color. Restore the exact
    // original bytes for a matching image, especially at soft edges.
    fn event_image(&self, image: &egui::ColorImage) -> Option<PixelBuffer> {
        if let Some(last) = &self.last {
            let b = &last.image;
            if image.size == [b.width() as usize, b.height() as usize]
                && image.pixels.iter().zip(b.as_raw().as_chunks::<4>().0).all(
                    |(&c, &[r, g, b, a])| c == egui::Color32::from_rgba_unmultiplied(r, g, b, a),
                )
            {
                return Some(b.clone());
            }
        }
        PixelBuffer::from_raw(
            image.width() as u32,
            image.height() as u32,
            image
                .pixels
                .iter()
                .flat_map(|p| p.to_srgba_unmultiplied())
                .collect(),
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Command {
    Undo,
    Redo,
    Cut,
    Copy,
    Merged,
    Paste,
    InPlace,
    Duplicate,
    SelectAll,
    Deselect,
}
use Command::*;
pub(super) const COMMANDS: [Command; 10] = [
    Undo, Redo, Cut, Copy, Merged, Paste, InPlace, Duplicate, SelectAll, Deselect,
];

impl Command {
    pub(super) fn label(self) -> &'static str {
        match self {
            Undo => "Undo",
            Redo => "Redo",
            Cut => "Cut",
            Copy => "Copy",
            Merged => "Copy Merged",
            Paste => "Paste",
            InPlace => "Paste in Place",
            Duplicate => "Duplicate Layer or Selection",
            SelectAll => "Select All",
            Deselect => "Deselect",
        }
    }

    pub(super) fn starts_group(self) -> bool {
        matches!(self, Cut | Duplicate | SelectAll)
    }

    fn shortcut(self) -> KeyboardShortcut {
        let mut mods = Modifiers::COMMAND;
        mods.shift = matches!(self, Redo | Merged | InPlace);
        let key = match self {
            Undo | Redo => Key::Z,
            Cut => Key::X,
            Copy | Merged => Key::C,
            Paste | InPlace => Key::V,
            Duplicate => Key::J,
            SelectAll => Key::A,
            Deselect => Key::D,
        };
        KeyboardShortcut::new(mods, key)
    }
}

impl OxyLayerApp {
    pub(super) fn edit_menu(&mut self, ui: &mut egui::Ui) {
        styled_menu(ui, "Edit", |ui| {
            for command in COMMANDS {
                if command.starts_group() {
                    ui.separator();
                }
                let label = if command == Duplicate && self.select.pixels.is_some() {
                    "Layer via Copy"
                } else if command == Duplicate {
                    "Duplicate Layer"
                } else {
                    command.label()
                };
                let enabled = if self.select.painting_selection()
                    && !matches!(command, Undo | Redo | SelectAll | Deselect)
                {
                    false
                } else {
                    match command {
                        Undo => self.can_undo(),
                        Redo => self.can_redo(),
                        Cut | Copy => self.pixel_source(command == Cut).is_ok(),
                        Deselect => {
                            self.select.painting_selection() || self.select.pixels.is_some()
                        }
                        Duplicate if self.select.pixels.is_some() => {
                            self.pixel_source(false).is_ok()
                        }
                        Duplicate => self.document.selected_layer_id.is_some(),
                        _ => true,
                    }
                };
                let shortcut = ui.ctx().format_shortcut(&command.shortcut());
                if ui
                    .add_enabled(enabled, egui::Button::new(label).shortcut_text(shortcut))
                    .clicked()
                {
                    ui.close();
                    self.run_edit(command);
                }
            }
        });
    }

    pub(super) fn run_edit(&mut self, command: Command) {
        if self.gesture.is_some()
            || self.edit.moving.is_some()
            || self.painting.is_some()
            || self.retouch.painting()
            || self.show_shortcuts
            || self.brushes.browsing()
            || self.export.is_some()
            || self.new_canvas.is_some()
            || self.layer_rename.is_some()
        {
            return;
        }
        if self.select.painting_selection() {
            if matches!(command, Undo | Redo | SelectAll | Deselect) {
                let shortcut = command.shortcut();
                self.quick_key(shortcut.logical_key, shortcut.modifiers);
            }
            return;
        }
        if let Err(message) = self.try_edit(command) {
            self.status_message = message.into();
        }
    }

    fn try_edit(&mut self, command: Command) -> Result<(), &'static str> {
        match command {
            Undo | Redo => self.travel_history(command == Redo),
            Cut | Copy | Merged => self.copy_pixels(command, Editor::write)?,
            Paste | InPlace => {
                let image = self.edit.read()?;
                self.paste_pixels(image, command == InPlace);
            }
            Duplicate => {
                if let Some(sel) = &self.select.pixels {
                    let (layer, _) = sel.lift(self.pixel_source(false)?, false).ok_or(EMPTY)?;
                    self.insert_pixels(layer, "Layer via Copy");
                } else if let Some(id) = self.document.selected_layer_id {
                    self.layer_action(id, Action::Duplicate);
                }
            }
            SelectAll => {
                self.choose_tool(ActiveTool::Select);
                self.select_all();
            }
            Deselect => self.select.deselect(),
        }
        Ok(())
    }

    fn copy_pixels(
        &mut self,
        command: Command,
        write: impl FnOnce(&mut Editor, Clip) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let (clip, remaining) = self.prepare_copy(command)?;
        write(&mut self.edit, clip)?;
        if let Some(image) = remaining {
            self.checkpoint("Cut");
            let layer = self.document.selected_layer_mut().unwrap();
            layer.kind = LayerKind::Raster(image);
            self.thumbnails.remove(&layer.id);
            self.select.deselect();
            self.document_changed();
        }
        self.status_message = if command == Cut {
            "Cut pixels"
        } else {
            "Copied pixels"
        }
        .into();
        Ok(())
    }

    fn pixel_source(&self, mutating: bool) -> Result<&Layer, &'static str> {
        let layer = self
            .document
            .selected_layer()
            .filter(|l| {
                self.document.additional_layers.is_empty()
                    && self.select.editing.is_none()
                    && l.as_raster().is_some()
                    && self.document.state(l.id).is_some_and(|s| s.visible)
            })
            .ok_or("Select one visible image layer, or use Copy Merged.")?;
        if mutating && layer.lock_alpha {
            return Err("Unlock transparency before cutting or moving pixels.");
        }
        if mutating && !self.document.unlocked(layer.id) {
            return Err("Unlock the image before cutting or moving pixels.");
        }
        Ok(layer)
    }

    fn prepare_copy(&self, command: Command) -> Result<(Clip, Option<PixelBuffer>), &'static str> {
        let (w, h) = (self.document.width, self.document.height);
        let selection = self
            .select
            .pixels
            .clone()
            .unwrap_or_else(|| Selection::all(w, h));
        let mut remaining = None;
        let rendered = if command == Merged {
            self.effects.render(&self.document)
        } else {
            let layer = self.pixel_source(command == Cut)?;
            if command == Cut {
                remaining = Some(selection.cut_remainder(layer).ok_or(EMPTY)?);
            }
            let mut isolated = Document::empty("Copy", w, h);
            let mut source = layer.clone();
            source.is_clipping_mask = false;
            isolated.add_layer(source);
            isolated.composite()
        };
        let (image, origin) = selection.copy_canvas(&rendered).ok_or(EMPTY)?;
        Ok((Clip { image, origin }, remaining))
    }

    pub(super) fn paste_event(&mut self, image: &egui::ColorImage) {
        if let Some(image) = self.edit.event_image(image) {
            self.paste_pixels(image, false);
        }
    }

    fn paste_pixels(&mut self, image: PixelBuffer, in_place: bool) {
        let origin = self
            .edit
            .last
            .as_ref()
            .filter(|c| c.image == image)
            .map(|c| c.origin);
        let Some(origin) = origin else {
            // External images do not carry canvas coordinates. Keep the
            // existing fit-to-canvas behavior for these images.
            self.place_image("Clipboard", image, false);
            self.select.deselect();
            return;
        };

        let mut layer = Layer::new_raster("Clipboard", image);
        let canvas = Vec2::new(self.document.width as f32, self.document.height as f32);
        layer.transform.translation = if in_place {
            origin
        } else {
            ((canvas - layer.size().unwrap()) * 0.5).round()
        };
        self.insert_pixels(layer, if in_place { "Paste in Place" } else { "Paste" });
    }

    fn insert_pixels(&mut self, layer: Layer, label: &'static str) {
        self.checkpoint(label);
        self.document.insert_above_selection(layer);
        self.select.deselect();
        self.choose_tool(ActiveTool::Arrange);
        self.document_changed();
        self.status_message = label.into();
    }
}

#[cfg(test)]
mod tests;

const EMPTY: &str = "No image pixels in this selection.";
