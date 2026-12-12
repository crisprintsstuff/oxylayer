#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use oxylayer_brush::{BrushEngine, BrushSettings};
use oxylayer_core::{Document, HistoryManager, Layer, PixelBuffer, Rgba8};
use oxylayer_io::{Effects, Project};
use std::path::PathBuf;

mod arrange;
mod crop;
mod design;
mod enhance;
mod export;
mod inspector;
mod layer_ui;
#[cfg(target_os = "macos")]
mod native_menu;
mod organization;
mod placement;
mod preview;
mod project_ui;
mod recovery;
mod retouch;
mod select;
mod tabs;
mod view_ui;

use project_ui::{RECENT_PROJECTS_KEY, RECENT_PROJECTS_LIMIT};
use view_ui::{CanvasZoom, INSPECTOR_WIDTH, TOOL_STRIP_MARGIN, TOOL_STRIP_WIDTH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTool {
    Arrange,
    Select,
    Crop,
    Text,
    Shape,
    Pen,
    Eyedropper,
    Brush,
    Eraser,
    Retouch,
    Effects,
    ColorGrading,
}

pub struct OxyLayerApp {
    document: Document,
    tabs: tabs::Tabs,
    backup: recovery::Backup,
    select: select::SelectState,
    crop: crop::CropState,
    design: design::Design,
    favorite_fonts: Vec<String>,
    history: HistoryManager<Project>,
    gesture: Option<arrange::Gesture>,
    editing_control: bool,
    snapping: bool,
    new_canvas: Option<placement::CanvasSettings>,
    export: Option<export::Export>,
    active_tool: ActiveTool,
    rendered: Option<PixelBuffer>,
    brush_settings: BrushSettings,
    retouch: retouch::Retouch,
    effects: Effects,
    enhance: enhance::Enhance,
    saved_project: Project,
    project_path: Option<PathBuf>,
    recent_projects: Vec<PathBuf>,
    document_dirty: bool,
    mask_previews: std::collections::HashMap<oxylayer_core::LayerId, egui::TextureHandle>,
    thumbnails: std::collections::HashMap<oxylayer_core::LayerId, egui::TextureHandle>,
    layer_rename: Option<layer_ui::RenameLayer>,
    browser: organization::Browser,
    close_confirmed: bool,
    #[cfg(target_os = "macos")]
    native_menu: Option<native_menu::NativeMenu>,

    // Panels visibility
    show_layers_panel: bool,
    show_inspector: bool,

    // Viewport pan & zoom
    zoom: f32,
    canvas_zoom: CanvasZoom,
    pan: Vec2,
    last_mouse_pos: Option<glam::Vec2>,
    brush_residual_dist: f32,
    stroke_recorded: bool,

    // Render cache
    previews: preview::Preview,
    canvas_texture: Option<egui::TextureHandle>,
    needs_recomposite: bool,

    // Status
    status_message: String,
}

impl OxyLayerApp {
    fn new(storage: Option<&dyn eframe::Storage>) -> Self {
        let width = 900;
        let height = 900;
        let mut document = Document::new("Viewfinder", width, height);

        // Start with the layered Viewfinder sample
        Self::setup_sample_artwork(&mut document);

        let history = HistoryManager::new(50);
        let effects = Effects {
            vignette_enabled: true,
            focus_enabled: true,
            ..Effects::default()
        };
        let saved_project = Project {
            document: document.clone(),
            effects: effects.clone(),
        };

        let mut recent_projects: Vec<PathBuf> = storage
            .and_then(|storage| eframe::get_value(storage, RECENT_PROJECTS_KEY))
            .unwrap_or_default();
        recent_projects.truncate(RECENT_PROJECTS_LIMIT);

        Self {
            document,
            history,
            tabs: Default::default(),
            backup: Default::default(),
            active_tool: ActiveTool::Arrange,
            select: Default::default(),
            crop: Default::default(),
            design: Default::default(),
            favorite_fonts: storage
                .and_then(|s| eframe::get_value(s, "favorite_fonts"))
                .unwrap_or_default(),
            gesture: None,
            editing_control: false,
            snapping: true,
            new_canvas: None,
            export: None,
            rendered: None,
            brush_settings: BrushSettings {
                size: 28.0,
                hardness: 0.8,
                opacity: 1.0,
                flow: 1.0,
                spacing: 0.15,
                color: Rgba8::new(255, 59, 92, 255),
                is_eraser: false,
            },
            effects,
            enhance: Default::default(),
            saved_project,
            project_path: None,
            recent_projects,
            document_dirty: false,
            thumbnails: Default::default(),
            mask_previews: Default::default(),
            layer_rename: None,
            browser: Default::default(),
            close_confirmed: false,
            #[cfg(target_os = "macos")]
            native_menu: None,

            show_layers_panel: true,
            show_inspector: true,

            zoom: 1.0,
            canvas_zoom: CanvasZoom::Fit,
            pan: Vec2::ZERO,
            retouch: Default::default(),
            last_mouse_pos: None,
            brush_residual_dist: 0.0,
            stroke_recorded: false,

            canvas_texture: None,
            previews: Default::default(),
            needs_recomposite: true,

            status_message: "Ready".to_string(),
        }
    }

    fn install_platform_menu(&mut self, _ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
        {
            self.native_menu = native_menu::NativeMenu::install(_ctx)
                .inspect_err(|error| eprintln!("Could not install the macOS menu: {error}"))
                .ok();
            self.sync_platform_menu();
        }
    }

    #[cfg(target_os = "macos")]
    fn sync_platform_menu(&mut self) {
        if let Some(menu) = self.native_menu.as_mut() {
            menu.sync(
                &self.recent_projects,
                self.show_layers_panel,
                self.show_inspector,
                self.previews.enabled,
            );
        }
    }

    fn document_changed(&mut self) {
        self.document_dirty = true;
        self.needs_recomposite = true;
    }

    fn snapshot(&self) -> Project {
        Project {
            document: self.document.clone(),
            effects: self.effects.clone(),
        }
    }

    fn checkpoint(&mut self, label: &'static str) {
        self.history.push_named(&self.snapshot(), label);
    }

    // Numeric controls and sliders emit a change per frame during a drag.
    fn record_control(&mut self, before: &Project, ctx: &egui::Context) {
        let action = match self.active_tool {
            ActiveTool::Text => "Edit text",
            ActiveTool::Shape => "Edit shape",
            ActiveTool::ColorGrading => "Color adjustments",
            ActiveTool::Effects => "Effects",
            ActiveTool::Arrange => "Arrange",
            _ => "Layer properties",
        };
        self.record_named_control(before, ctx, action);
    }

    fn record_named_control(
        &mut self,
        before: &Project,
        ctx: &egui::Context,
        action: &'static str,
    ) {
        if !self.editing_control {
            self.history.push_named(before, action);
        }
        self.editing_control = ctx.input(|i| i.pointer.primary_down());
        self.needs_recomposite = true;
    }

    fn travel_history(&mut self, redo: bool) {
        self.design.cancel();
        let mut current = self.snapshot();
        let changed = if redo {
            self.history.redo(&mut current)
        } else {
            self.history.undo(&mut current)
        };
        if changed {
            if (current.document.width, current.document.height)
                != (self.document.width, self.document.height)
            {
                self.select.deselect();
                self.crop = Default::default();
                self.canvas_zoom = CanvasZoom::Fit;
            }
            self.document = current.document;
            self.layer_rename = None;
            self.thumbnails.clear();
            self.mask_previews.clear();
            self.effects = current.effects;
            self.status_message = if redo { "Redone" } else { "Undone" }.into();
            self.history_changed();
        }
    }

    fn history_changed(&mut self) {
        let saved = &self.saved_project.document;
        self.document_dirty = self.document.width != saved.width
            || self.document.height != saved.height
            || self.document.layers != saved.layers;
        self.needs_recomposite = true;
    }

    fn paint_at(&mut self, position: glam::Vec2) {
        let can_paint = self.document.selected_layer().is_some_and(|layer| {
            self.document
                .state(layer.id)
                .is_some_and(|s| s.visible && !s.locked)
                && self.select.can_paint(layer)
        });
        if !can_paint {
            self.status_message = "Select a visible, unlocked image or mask to paint".into();
            return;
        }
        let layer = self.document.selected_layer().unwrap();
        let size = layer.transform_size().unwrap();
        let forward = layer.transform.to_affine2(size.x, size.y);
        let id = layer.id;
        let painting_mask = self.select.editing == Some(id);
        let Some(inverse) = layer.transform.to_inverse_affine2(size.x, size.y) else {
            return;
        };
        let position = inverse.transform_point2(position);
        if position.min_element() < 0.0 || position.cmpge(size).any() {
            self.last_mouse_pos = None;
            self.brush_residual_dist = 0.0;
            return;
        }
        if self.last_mouse_pos.is_none() {
            self.stroke_recorded = false;
        }
        // A stroke can begin outside the selection. Preserve redo and the clean
        // indicator until the first dab that actually changes a pixel.
        let before = (!self.stroke_recorded).then(|| self.snapshot());
        let mut settings = self.brush_settings.clone();
        if painting_mask {
            settings.color = Rgba8::WHITE;
        }
        let selection = self.select.pixels.as_ref();
        let coverage = |local| {
            selection.map_or(1., |s| {
                s.sample(forward.transform_point2(local)) as f32 / 255.
            })
        };
        if let Some(buffer) = self
            .document
            .selected_layer_mut()
            .and_then(|l| select::paint_target(l, self.select.editing))
        {
            let changed = if let Some(previous) = self.last_mouse_pos {
                BrushEngine::segment_with_coverage(
                    buffer,
                    previous,
                    position,
                    &settings,
                    &mut self.brush_residual_dist,
                    coverage,
                )
            } else {
                BrushEngine::stamp_with_coverage(buffer, position, &settings, coverage)
            };
            self.last_mouse_pos = Some(position);
            if changed {
                if let Some(before) = before {
                    self.history.push_named(
                        &before,
                        if settings.is_eraser {
                            "Erase"
                        } else {
                            "Brush stroke"
                        },
                    );
                    self.stroke_recorded = true;
                    self.status_message = "Ready".into();
                }
                if painting_mask {
                    self.mask_previews.remove(&id);
                } else {
                    self.thumbnails.remove(&id);
                }
                self.document_changed();
            }
        }
    }

    fn use_in_window_menu(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.native_menu.is_none()
        }
        #[cfg(not(target_os = "macos"))]
        {
            true
        }
    }

    /// Sets up multi-layer composition with stylized viewfinder artwork
    fn setup_sample_artwork(doc: &mut Document) {
        doc.layers.clear();
        let w = doc.width;
        let h = doc.height;

        // 1. Background layer: warm cinematic tone gradient
        let mut bg_buf = PixelBuffer::new(w, h);
        for y in 0..h {
            let ty = y as f32 / h as f32;
            for x in 0..w {
                let tx = x as f32 / w as f32;
                let r = (45.0 + tx * 35.0 + ty * 20.0).clamp(0.0, 255.0) as u8;
                let g = (25.0 + tx * 15.0 + ty * 10.0).clamp(0.0, 255.0) as u8;
                let b = (35.0 + (1.0 - tx) * 20.0).clamp(0.0, 255.0) as u8;
                bg_buf.set_pixel(x, y, Rgba8::new(r, g, b, 255));
            }
        }
        let bg_layer = Layer::new_raster("Background", bg_buf);
        doc.layers.push(bg_layer);

        // 2. Center Subject Artwork: Warm decorative pattern
        let mut subject_buf = PixelBuffer::new(w, h);
        let center_x = w as f32 * 0.5;
        let center_y = h as f32 * 0.5;
        for y in 0..h {
            let dy = y as f32 - center_y;
            for x in 0..w {
                let dx = x as f32 - center_x;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist < 320.0 {
                    let angle = dy.atan2(dx);
                    let pattern = (angle * 8.0).sin().abs();
                    let r = (210.0 + pattern * 45.0).clamp(0.0, 255.0) as u8;
                    let g = (45.0 + (1.0 - pattern) * 60.0).clamp(0.0, 255.0) as u8;
                    let b = (105.0 + pattern * 30.0).clamp(0.0, 255.0) as u8;
                    let falloff = ((320.0 - dist) / 60.0).clamp(0.0, 1.0);
                    subject_buf.set_pixel(x, y, Rgba8::new(r, g, b, (falloff * 255.0) as u8));
                }
            }
        }
        let mut subj_layer = Layer::new_raster("Media Placeholder: Replace", subject_buf);
        subj_layer.opacity = 0.95;
        doc.selected_layer_id = Some(subj_layer.id);
        doc.layers.push(subj_layer);

        // 3. Viewfinder Reticle Layer
        let mut frame_buf = PixelBuffer::new(w, h);
        // Draw viewfinder thin lines and corner brackets
        let bracket_color = Rgba8::new(240, 240, 245, 180);
        let inset = 70;
        let arm_len = 50;

        // Top-left bracket
        for x in inset..inset + arm_len {
            frame_buf.set_pixel(x, inset, bracket_color);
            frame_buf.set_pixel(x, inset + 1, bracket_color);
        }
        for y in inset..inset + arm_len {
            frame_buf.set_pixel(inset, y, bracket_color);
            frame_buf.set_pixel(inset + 1, y, bracket_color);
        }

        // Top-right bracket
        for x in (w - inset - arm_len)..(w - inset) {
            frame_buf.set_pixel(x, inset, bracket_color);
            frame_buf.set_pixel(x, inset + 1, bracket_color);
        }
        for y in inset..inset + arm_len {
            frame_buf.set_pixel(w - inset - 1, y, bracket_color);
            frame_buf.set_pixel(w - inset - 2, y, bracket_color);
        }

        // Bottom-left bracket
        for x in inset..inset + arm_len {
            frame_buf.set_pixel(x, h - inset - 1, bracket_color);
            frame_buf.set_pixel(x, h - inset - 2, bracket_color);
        }
        for y in (h - inset - arm_len)..(h - inset) {
            frame_buf.set_pixel(inset, y, bracket_color);
            frame_buf.set_pixel(inset + 1, y, bracket_color);
        }

        // Bottom-right bracket
        for x in (w - inset - arm_len)..(w - inset) {
            frame_buf.set_pixel(x, h - inset - 1, bracket_color);
            frame_buf.set_pixel(x, h - inset - 2, bracket_color);
        }
        for y in (h - inset - arm_len)..(h - inset) {
            frame_buf.set_pixel(w - inset - 1, y, bracket_color);
            frame_buf.set_pixel(w - inset - 2, y, bracket_color);
        }

        let frame_layer = Layer::new_raster("Frame Effect", frame_buf);
        doc.layers.push(frame_layer);

        // 4. Focusing Screen Ring
        let mut focus_buf = PixelBuffer::new(w, h);
        let focus_color = Rgba8::new(255, 255, 255, 140);
        let ring_radius = 65.0;
        for y in 0..h {
            let dy = y as f32 - center_y;
            for x in 0..w {
                let dx = x as f32 - center_x;
                let dist = (dx * dx + dy * dy).sqrt();
                if (dist - ring_radius).abs() <= 1.0 {
                    focus_buf.set_pixel(x, y, focus_color);
                }
            }
        }
        let focus_layer = Layer::new_raster("Focusing Screen Ring", focus_buf);
        doc.layers.push(focus_layer);
    }

    /// Rerenders the document layer composite into an egui TextureHandle
    fn update_texture(&mut self, ctx: &egui::Context) {
        let preview = (self.gesture.is_some() || self.editing_control)
            && ctx.input(|i| i.pointer.primary_down());
        let mut view = self.snapshot();
        if self.enhance.comparing {
            if self.enhance.canvas {
                view.effects = Effects::default();
            } else if let Some(layer) = view.document.selected_layer_mut() {
                layer.effects.clear();
                layer.adjustments = Default::default();
            }
        }
        let composite = if preview {
            self.previews.cpu.render(&view, 640)
        } else {
            view.effects.render(&view.document)
        };

        let w = composite.width() as usize;
        let h = composite.height() as usize;
        let raw = composite.as_raw();
        let image = egui::ColorImage::from_rgba_unmultiplied([w, h], raw);

        if let Some(texture) = &mut self.canvas_texture {
            texture.set(image, egui::TextureOptions::LINEAR);
        } else {
            self.canvas_texture =
                Some(ctx.load_texture("canvas_composite", image, egui::TextureOptions::LINEAR));
        }

        self.rendered = Some(composite);
        self.needs_recomposite = false;
    }
}

impl eframe::App for OxyLayerApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "gpu_arrange", &self.previews.enabled);
        eframe::set_value(storage, "favorite_fonts", &self.favorite_fonts);
        eframe::set_value(storage, RECENT_PROJECTS_KEY, &self.recent_projects);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.confirm_close(ctx);
        #[cfg(target_os = "macos")]
        if !self.close_confirmed {
            while let Some(action) = self
                .native_menu
                .as_ref()
                .and_then(native_menu::NativeMenu::next_action)
            {
                match action {
                    native_menu::Action::File(command) => self.run_file_command(command, ctx),
                    native_menu::Action::Recent(path) => self.open_document(&path, ctx),
                    native_menu::Action::View(command) => self.run_view_command(command),
                    native_menu::Action::Quit => {
                        self.quit_from_menu(ctx);
                        break;
                    }
                }
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let in_window_menu = self.use_in_window_menu();
        if self.export.is_none()
            && self.new_canvas.is_none()
            && self.layer_rename.is_none()
            && self.gesture.is_none()
        {
            if in_window_menu {
                self.file_shortcuts(&ctx);
            }
            self.import_events(&ctx);
            self.editor_shortcuts(&ctx);
        }

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(20, 20, 23);
        visuals.window_fill = Color32::from_rgba_unmultiplied(28, 29, 34, 240);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(38, 39, 44);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(46, 47, 53);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(64, 66, 75);
        visuals.widgets.active.bg_fill = Color32::from_rgb(255, 59, 92);
        visuals.selection.bg_fill = Color32::from_rgb(255, 59, 92);
        ctx.set_visuals(visuals);

        egui::Panel::top("top_navigation_bar")
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(22, 23, 26))
                    .inner_margin(egui::Margin::symmetric(14, 10)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if in_window_menu {
                        self.file_menu(ui);
                        self.view_menu(ui);
                    }

                    self.tab_bar(ui);
                    if matches!(
                        self.active_tool,
                        ActiveTool::Brush | ActiveTool::Eraser | ActiveTool::Retouch
                    ) {
                        ui.separator();
                        ui.label("Size");
                        ui.add(
                            egui::DragValue::new(&mut self.brush_settings.size)
                                .range(1.0..=512.0)
                                .speed(0.5)
                                .suffix(" px"),
                        );
                        ui.label("Opacity");
                        let mut percent = self.brush_settings.opacity * 100.0;
                        if ui
                            .add(
                                egui::DragValue::new(&mut percent)
                                    .range(1.0..=100.0)
                                    .suffix("%"),
                            )
                            .changed()
                        {
                            self.brush_settings.opacity = percent / 100.0;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Export…").clicked() {
                            self.export = Some(Default::default());
                        }
                        self.history_menu(ui);
                        if ui
                            .add_enabled(self.history.can_redo(), egui::Button::new("↷"))
                            .on_hover_text("Redo")
                            .clicked()
                        {
                            self.travel_history(true);
                            ctx.request_repaint();
                        }
                        if ui
                            .add_enabled(self.history.can_undo(), egui::Button::new("↶"))
                            .on_hover_text("Undo")
                            .clicked()
                        {
                            self.travel_history(false);
                            ctx.request_repaint();
                        }
                    });
                });
            });

        egui::Panel::bottom("document_status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} × {} px  ·  {:.0}%",
                            self.document.width,
                            self.document.height,
                            self.zoom * ctx.pixels_per_point() * 100.0,
                        ))
                        .small(),
                    );
                    ui.separator();
                    ui.add(
                        egui::Label::new(egui::RichText::new(&self.status_message).small())
                            .truncate(),
                    )
                    .on_hover_text(&self.status_message);
                });
            });
        });

        // 3. Central Canvas Viewport Area
        let central_panel_response = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(12, 12, 14)))
            .show(ui, |ui| {
                let (viewport_rect, response) =
                    ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());

                let last_zoom = self.zoom;
                self.apply_canvas_view(viewport_rect, ctx.pixels_per_point());

                // Pan and zoom with scroll wheel, middle click, or space-drag.
                // Use real wheel events. A scroll area's inertial tail can continue
                // after the pointer leaves the font list or inspector.
                let scroll_delta = ui.input(|i| {
                    i.events
                        .iter()
                        .filter_map(|e| match e {
                            egui::Event::MouseWheel {
                                delta, modifiers, ..
                            } if !modifiers.command => Some(delta.y),
                            _ => None,
                        })
                        .sum::<f32>()
                });
                if scroll_delta != 0.0
                    && response.hovered()
                    && !egui::Popup::is_any_open(&ctx)
                    && response.hover_pos().is_some_and(|p| {
                        !self.show_inspector
                            || !inspector::inspector_rect(viewport_rect).contains(p)
                    })
                {
                    self.canvas_zoom = CanvasZoom::Manual;
                    let zoom_factor = if scroll_delta > 0.0 { 1.08 } else { 0.92 };
                    self.zoom = (self.zoom * zoom_factor).clamp(0.01, 15.0);
                }

                if response.dragged_by(egui::PointerButton::Middle)
                    || (response.dragged() && ui.input(|i| i.key_down(egui::Key::Space)))
                {
                    self.canvas_zoom = CanvasZoom::Manual;
                    self.pan += response.drag_delta();
                }
                if self.zoom != last_zoom {
                    ctx.request_repaint();
                }
                let doc_w = self.document.width as f32;
                let doc_h = self.document.height as f32;
                let scaled_w = doc_w * self.zoom;
                let scaled_h = doc_h * self.zoom;

                let canvas_center = viewport_rect.center() + self.pan;
                let canvas_rect =
                    Rect::from_center_size(canvas_center, Vec2::new(scaled_w, scaled_h));

                // Checkerboard pattern
                let painter = ui.painter_at(viewport_rect);
                let checker_size = 14.0;
                let clip_rect = canvas_rect.intersect(viewport_rect);

                if clip_rect.is_positive() {
                    let min_x =
                        ((clip_rect.min.x - canvas_rect.min.x) / checker_size).floor() as i32;
                    let max_x =
                        ((clip_rect.max.x - canvas_rect.min.x) / checker_size).ceil() as i32;
                    let min_y =
                        ((clip_rect.min.y - canvas_rect.min.y) / checker_size).floor() as i32;
                    let max_y =
                        ((clip_rect.max.y - canvas_rect.min.y) / checker_size).ceil() as i32;

                    for y in min_y..max_y {
                        for x in min_x..max_x {
                            let is_white = (x + y) % 2 == 0;
                            let color = if is_white {
                                Color32::from_rgb(25, 25, 28)
                            } else {
                                Color32::from_rgb(18, 18, 20)
                            };
                            let tile_rect = Rect::from_min_size(
                                Pos2::new(
                                    canvas_rect.min.x + x as f32 * checker_size,
                                    canvas_rect.min.y + y as f32 * checker_size,
                                ),
                                Vec2::splat(checker_size),
                            );
                            painter.rect_filled(
                                tile_rect.intersect(clip_rect),
                                CornerRadius::ZERO,
                                color,
                            );
                        }
                    }
                }

                // A gesture may stop between motion events. Always restore the
                // full-resolution canvas on release, even at the same position.
                if (self.gesture.is_some() || self.editing_control || self.enhance.comparing)
                    && !ctx.input(|i| i.pointer.primary_down())
                {
                    self.enhance.comparing = false;
                    self.needs_recomposite = true;
                }
                let interactive = ctx.input(|i| i.pointer.primary_down())
                    && (self.gesture.is_some() || self.editing_control);
                if !interactive {
                    self.previews.clear();
                }
                if interactive
                    && self.gesture.is_some()
                    && !self.enhance.comparing
                    && self.previews.draw(
                        &painter,
                        canvas_rect,
                        self.zoom,
                        &self.document,
                        &self.effects,
                    )
                {
                    self.needs_recomposite = false;
                } else {
                    if self.needs_recomposite || self.canvas_texture.is_none() {
                        self.update_texture(&ctx);
                    }
                    if let Some(texture) = &self.canvas_texture {
                        painter.image(
                            texture.id(),
                            canvas_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                }

                // Canvas outline
                painter.rect_stroke(
                    canvas_rect,
                    CornerRadius::same(24),
                    Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 255, 255, 30)),
                    StrokeKind::Inside,
                );

                self.selection_canvas(&response, &painter, canvas_rect);
                if self.active_tool == ActiveTool::Crop {
                    self.crop_canvas(&response, &painter, canvas_rect);
                }
                self.design_canvas(&response, &painter, canvas_rect);
                self.arrange_canvas(&response, &painter, canvas_rect);
                let paint_tool = matches!(self.active_tool, ActiveTool::Brush | ActiveTool::Eraser);
                let dragging = response.dragged_by(egui::PointerButton::Primary);
                let paint_input = dragging || response.clicked_by(egui::PointerButton::Primary);
                if paint_tool && paint_input && !ui.input(|input| input.key_down(egui::Key::Space))
                {
                    let zoom = self.zoom;
                    let world = |pos: Pos2| {
                        let p = (pos - canvas_rect.min) / zoom;
                        glam::vec2(p.x, p.y)
                    };
                    // The first drag event can be several brush widths away
                    // from the press, particularly on a complex masked stack.
                    if response.drag_started_by(egui::PointerButton::Primary) {
                        if let Some(origin) = ctx
                            .input(|i| i.pointer.press_origin())
                            .filter(|p| canvas_rect.contains(*p))
                        {
                            self.paint_at(world(origin));
                        }
                    }
                    if let Some(pos) = response.hover_pos().filter(|p| canvas_rect.contains(*p)) {
                        self.paint_at(world(pos));
                    }
                }
                if self.active_tool == ActiveTool::Retouch {
                    self.retouch_canvas(&response, &painter, canvas_rect);
                }
                self.paint_cursor(&response, &painter, canvas_rect);
                if !dragging {
                    self.last_mouse_pos = None;
                    self.brush_residual_dist = 0.0;
                }

                viewport_rect
            });

        let total_rect = central_panel_response.inner;

        // 4. FLOATING FAR-RIGHT TOOL STRIP (The signature dark vertical pill bar)
        let tool_strip_rect = Rect::from_min_size(
            Pos2::new(
                total_rect.max.x - TOOL_STRIP_WIDTH - TOOL_STRIP_MARGIN,
                total_rect.min.y + 16.0,
            ),
            Vec2::new(TOOL_STRIP_WIDTH, 460.0),
        );

        let mut tool_ui = ui.new_child(egui::UiBuilder::new().max_rect(tool_strip_rect));
        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(26, 27, 31, 235))
            .corner_radius(CornerRadius::same(23))
            .stroke(Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            ))
            .inner_margin(egui::Margin::symmetric(4, 8))
            .show(&mut tool_ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 5.0);

                    let mut tool_icon = |tool: ActiveTool, icon: &str, label: &str| {
                        let is_active = self.active_tool == tool;
                        let text = egui::RichText::new(icon).size(15.0).color(if is_active {
                            Color32::BLACK
                        } else {
                            Color32::from_rgb(200, 200, 210)
                        });

                        let btn_bg = if is_active {
                            Color32::WHITE
                        } else {
                            Color32::TRANSPARENT
                        };

                        let btn = egui::Button::new(text)
                            .fill(btn_bg)
                            .corner_radius(CornerRadius::same(17))
                            .min_size(Vec2::new(34.0, 32.0));

                        if ui.add(btn).on_hover_text(label).clicked() {
                            ctx.request_repaint();
                            self.choose_tool(tool);
                        }
                    };

                    tool_icon(ActiveTool::Arrange, "✥", "Arrange (V)");
                    tool_icon(ActiveTool::Select, "⬚", "Select (M) · Lasso (L)");
                    tool_icon(ActiveTool::Crop, "◰", "Crop (C)");
                    tool_icon(ActiveTool::Text, "T", "Text (T)");
                    tool_icon(ActiveTool::Shape, "◇", "Shape (U)");
                    tool_icon(ActiveTool::Pen, "✎", "Pen (P)");
                    tool_icon(ActiveTool::Brush, "🖌", "Brush (B)");
                    tool_icon(ActiveTool::Eraser, "⌫", "Eraser (E)");
                    tool_icon(
                        ActiveTool::Retouch,
                        "✚",
                        "Retouch · Repair (J) · Heal (H) · Clone (S)",
                    );
                    tool_icon(ActiveTool::Eyedropper, "◩", "Eyedropper (I)");
                    tool_icon(ActiveTool::Effects, "✻", "Effects");
                    tool_icon(ActiveTool::ColorGrading, "◐", "Color Adjustments");
                });
            });

        self.layers_panel(ui, total_rect);

        if self.select.editing.is_some()
            && !self
                .document
                .selected_layer()
                .is_some_and(|l| self.select.editing == Some(l.id) && l.mask.is_some())
        {
            self.select.editing = None;
        }
        self.inspector(ui, total_rect);
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.editing_control = false;
        }
        self.canvas_dialog(&ctx);
        self.export_dialog(&ctx);
        self.recovery_tick(&ctx);
        if self.needs_recomposite {
            ctx.request_repaint();
        }
        #[cfg(target_os = "macos")]
        self.sync_platform_menu();
    }
}

fn main() -> eframe::Result<()> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!("OxyLayer {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    // Graceful graphics driver fallback for WSL2 / virtualized Linux environments
    #[cfg(target_os = "linux")]
    {
        let is_wsl = std::fs::read_to_string("/proc/version")
            .map(|v| v.to_lowercase().contains("microsoft"))
            .unwrap_or(false);

        if is_wsl {
            if std::env::var("LIBGL_ALWAYS_SOFTWARE").is_err() {
                std::env::set_var("LIBGL_ALWAYS_SOFTWARE", "1");
            }
            if std::env::var("GALLIUM_DRIVER").is_err() {
                std::env::set_var("GALLIUM_DRIVER", "llvmpipe");
            }
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 840.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("OxyLayer"),
        ..Default::default()
    };

    eframe::run_native(
        "oxylayer",
        options,
        Box::new(|creation| {
            let mut app = OxyLayerApp::new(creation.storage);
            app.previews.available = creation.wgpu_render_state.is_some();
            app.previews.enabled = creation
                .storage
                .and_then(|s| eframe::get_value(s, "gpu_arrange"))
                .unwrap_or(false);
            app.install_platform_menu(&creation.egui_ctx);
            let limit = creation.egui_ctx.input(|i| i.max_texture_side);
            if let Some(root) = eframe::storage_dir("oxylayer") {
                if let Err(e) = app.start_recovery(root.join("recovery"), limit) {
                    app.status_message = format!("Recovery error. {e}");
                }
            } else {
                app.status_message = "Autosave unavailable. No local data directory.".into();
            }
            for path in std::env::args_os()
                .skip(1)
                .map(PathBuf::from)
                .filter(|p| p.is_file())
            {
                app.open_path(&path, limit);
            }
            Ok(Box::new(app))
        }),
    )
}
