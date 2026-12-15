use crate::{
    crop::CropState, recovery::Backup, select::SelectState, ActiveTool, CanvasZoom, OxyLayerApp,
};
use eframe::egui;
use oxylayer_core::{HistoryManager, PixelBuffer};
use oxylayer_io::Project;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

pub(super) struct Tab {
    pub project: Project,
    saved: Project,
    path: Option<PathBuf>,
    changed: bool,
    history: HistoryManager<Project>,
    select: SelectState,
    browser: crate::organization::Browser,
    crop: CropState,
    pen: crate::design::pen::Pen,
    tool: ActiveTool,
    pan: egui::Vec2,
    zoom: f32,
    view: CanvasZoom,
    angle: f32,
    pub backup: Backup,
    canvas_effects: bool,
    status: String,
}

impl Tab {
    pub fn dirty(&self) -> bool {
        self.changed || self.backup.recovered || self.project.effects != self.saved.effects
    }
}

// Keep inactive documents in display order. The active document lives in
// the editor, so rendering and editing never require a second working copy.
pub(super) struct Tabs {
    pub others: Vec<Tab>,
    pub active: usize,
    pub directory: Option<PathBuf>,
    pub last_check: Instant,
}
impl Default for Tabs {
    fn default() -> Self {
        Self {
            others: Vec::new(),
            active: 0,
            directory: None,
            last_check: Instant::now(),
        }
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b
        || a.canonicalize()
            .is_ok_and(|p| b.canonicalize().is_ok_and(|other| other == p))
}

impl OxyLayerApp {
    fn park(&mut self) -> Tab {
        Tab {
            project: self.snapshot(),
            saved: self.saved_project.clone(),
            path: self.project_path.take(),
            changed: self.document_dirty,
            history: std::mem::replace(&mut self.history, HistoryManager::new(50)),
            select: std::mem::take(&mut self.select),
            browser: std::mem::take(&mut self.browser),
            crop: std::mem::take(&mut self.crop),
            pen: std::mem::take(&mut self.design.pen),
            tool: self.active_tool,
            pan: self.pan,
            angle: self.navigation.angle,
            zoom: self.zoom,
            view: std::mem::replace(&mut self.canvas_zoom, CanvasZoom::Fit),
            backup: std::mem::take(&mut self.backup),
            canvas_effects: self.enhance.canvas,
            status: std::mem::take(&mut self.status_message),
        }
    }

    fn activate(&mut self, tab: Tab) {
        self.replace_project(tab.project, tab.path);
        self.saved_project = tab.saved;
        self.document_dirty = tab.changed;
        self.history = tab.history;
        self.select = tab.select;
        self.browser = tab.browser;
        self.crop = tab.crop;
        self.design.pen = tab.pen;
        self.active_tool = tab.tool;
        self.brush_settings.is_eraser = tab.tool == ActiveTool::Eraser;
        self.pan = tab.pan;
        self.navigation.angle = tab.angle;
        self.zoom = tab.zoom;
        self.canvas_zoom = tab.view;
        self.backup = tab.backup;
        self.enhance.canvas = tab.canvas_effects;
        self.status_message = tab.status;
    }

    pub(super) fn open_tab(&mut self, project: Project, path: Option<PathBuf>) {
        let tab = self.park();
        self.tabs.others.insert(self.tabs.active, tab);
        self.tabs.active = self.tabs.others.len();
        self.replace_project(project, path);
    }

    fn switch_tab(&mut self, index: usize) {
        if index == self.tabs.active || index > self.tabs.others.len() {
            return;
        }
        let current = self.park();
        self.tabs.others.insert(self.tabs.active, current);
        let next = self.tabs.others.remove(index);
        self.tabs.active = index;
        self.activate(next);
    }

    pub(super) fn other_path(&self, path: &Path) -> Option<usize> {
        self.tabs
            .others
            .iter()
            .position(|t| t.path.as_ref().is_some_and(|p| same_path(p, path)))
            .map(|i| i + usize::from(i >= self.tabs.active))
    }

    pub(super) fn focus_open_project(&mut self, path: &Path) -> bool {
        if let Some(i) = self.other_path(path) {
            self.switch_tab(i);
            return true;
        }
        self.project_path
            .as_ref()
            .is_some_and(|p| same_path(p, path))
    }

    pub(super) fn close_tab(&mut self) {
        if !self.can_leave_project() {
            return;
        }
        if let Err(e) = self.backup.clear() {
            self.status_message = format!("Recovery cleanup failed. {e}");
            return;
        }
        if self.tabs.others.is_empty() {
            self.backup = Backup::default();
            self.replace_project(
                Project::from_image("Untitled", PixelBuffer::new(900, 900)),
                None,
            );
            self.status_message = "New canvas".into();
        } else {
            self.tabs.active = self.tabs.active.min(self.tabs.others.len() - 1);
            let next = self.tabs.others.remove(self.tabs.active);
            self.activate(next);
        }
    }

    pub(super) fn confirm_all_tabs(&mut self) -> bool {
        let start = self.tabs.active;
        for i in 0..=self.tabs.others.len() {
            self.switch_tab(i);
            if !self.can_leave_project() {
                return false;
            }
        }
        self.switch_tab(start);
        // A cancellation above must leave previously declined tabs recoverable.
        for tab in &mut self.tabs.others {
            if let Err(e) = tab.backup.clear() {
                self.status_message = e;
                return false;
            }
        }
        if let Err(e) = self.backup.clear() {
            self.status_message = e;
            return false;
        }
        true
    }

    pub(super) fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let mut target = None;
        let mut close = false;
        let active = self.tabs.active;
        let width = (ui.available_width()
            - if matches!(
                self.active_tool,
                ActiveTool::Brush | ActiveTool::Eraser | ActiveTool::Retouch
            ) {
                500.
            } else {
                268.
            })
        .max(126.);
        egui::ScrollArea::horizontal()
            .id_salt("document tabs")
            .max_width(width)
            .auto_shrink([true, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    for i in 0..=self.tabs.others.len() {
                        let selected = i == active;
                        let (name, dirty, path, recovered) = if selected {
                            (
                                self.project_name(),
                                self.has_unsaved_changes(),
                                self.project_path.as_deref(),
                                self.backup.recovered,
                            )
                        } else {
                            let t = &self.tabs.others[i - usize::from(i > active)];
                            let path = t.path.as_deref();
                            (
                                path.and_then(Path::file_stem)
                                    .and_then(|s| s.to_str())
                                    .unwrap_or(&t.project.document.title),
                                t.dirty(),
                                path,
                                t.backup.recovered,
                            )
                        };
                        let title = format!(
                            "{}{}{}",
                            if recovered { "Recovered · " } else { "" },
                            name,
                            if dirty { "  ●" } else { "" }
                        );
                        let response = ui
                            .add(
                                egui::Button::selectable(selected, title)
                                    .truncate()
                                    .min_size(egui::vec2(70., 24.)),
                            )
                            .on_hover_text(
                                path.map_or_else(|| name.to_owned(), |p| p.display().to_string()),
                            );
                        if response.clicked() {
                            target = Some(i);
                        }
                        if selected && ui.button("✕").on_hover_text("Close document").clicked() {
                            close = true;
                        }
                    }
                });
            });
        if let Some(i) = target {
            self.switch_tab(i);
        }
        if close {
            self.close_tab();
        }
        if ui.button("+").on_hover_text("New canvas").clicked() {
            self.new_canvas = Some(Default::default());
        }
    }

    pub(super) fn history_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("History", |ui| {
            let current = self.history.position();
            let mut target = None;
            egui::ScrollArea::vertical()
                .max_height(310.)
                .show(ui, |ui| {
                    for (index, label) in std::iter::once("Start of history")
                        .chain(self.history.actions())
                        .enumerate()
                    {
                        let row =
                            ui.selectable_label(index == current, format!("{index:02}   {label}"));
                        if index == current && ui.is_sizing_pass() {
                            row.scroll_to_me(None);
                        }
                        if row.clicked() {
                            target = Some(index);
                        }
                    }
                });
            if let Some(index) = target {
                for _ in 0..index.abs_diff(current) {
                    self.travel_history(index > current);
                }
                ui.close();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxylayer_io::ProjectFile;
    #[test]
    fn switching_and_reopening_preserves_independent_edits_and_views() {
        let mut app = OxyLayerApp::new(None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("one.oxy");
        let one = Project::from_image("one", PixelBuffer::new(5, 5));
        ProjectFile::save_project(&one, &path).unwrap();
        app.open_path(&path, 4096);
        app.add_layer();
        app.select_all();
        app.pan = egui::vec2(31., 9.);
        app.navigation.angle = 37.;
        let edited = app.snapshot();
        app.open_tab(Project::from_image("two", PixelBuffer::new(8, 7)), None);
        assert!(!app.has_unsaved_changes());
        assert_eq!(app.navigation.angle, 0.);
        assert!(app.select.pixels.is_none());
        assert!(!app.history.can_undo());
        app.open_path(&path, 4096);
        assert_eq!(app.tabs.others.len(), 2);
        assert_eq!(app.snapshot(), edited);
        assert_eq!(app.pan.x, 31.);
        assert_eq!(app.navigation.angle, 37.);
        assert!(app.select.pixels.is_some() && app.has_unsaved_changes());
        app.travel_history(false);
        assert_eq!(app.snapshot(), one);
        app.switch_tab(2);
        assert_eq!(app.project_name(), "two");
        app.close_tab();
        assert_eq!(app.project_name(), "one");
        assert!(app.history.can_redo());
        app.travel_history(true);
        assert_eq!(app.snapshot(), edited);
    }
}
