#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use oxylayer_brush::{BrushEngine, BrushSettings};
use oxylayer_core::{Document, HistoryManager, Layer, PixelBuffer, Rgba8};
use oxylayer_io::{Effects, Project};
use std::path::PathBuf;

mod layer_ui;
#[cfg(target_os = "macos")]
mod native_menu;
mod project_ui;
mod view_ui;

use project_ui::{RECENT_PROJECTS_KEY, RECENT_PROJECTS_LIMIT};
use view_ui::{CanvasZoom, EFFECTS_WIDTH, TOOL_STRIP_MARGIN, TOOL_STRIP_WIDTH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTool {
    Brush,
    Eraser,
    Effects,
    ColorGrading,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Effects,
    ColorAdjustments,
}

pub struct OxyLayerApp {
    document: Document,
    history: HistoryManager,
    active_tool: ActiveTool,
    active_sidebar_tab: SidebarTab,
    brush_settings: BrushSettings,
    effects: Effects,
    saved_project: Project,
    project_path: Option<PathBuf>,
    recent_projects: Vec<PathBuf>,
    document_dirty: bool,
    layer_rename: Option<layer_ui::RenameLayer>,
    close_confirmed: bool,
    #[cfg(target_os = "macos")]
    native_menu: Option<native_menu::NativeMenu>,

    // Panels visibility
    show_layers_panel: bool,
    show_effects_panel: bool,

    // Viewport pan & zoom
    zoom: f32,
    canvas_zoom: CanvasZoom,
    pan: Vec2,
    last_mouse_pos: Option<glam::Vec2>,
    brush_residual_dist: f32,

    // Render cache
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
            active_tool: ActiveTool::Effects,
            active_sidebar_tab: SidebarTab::Effects,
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
            saved_project,
            project_path: None,
            recent_projects,
            document_dirty: false,
            layer_rename: None,
            close_confirmed: false,
            #[cfg(target_os = "macos")]
            native_menu: None,

            show_layers_panel: true,
            show_effects_panel: true,

            zoom: 1.0,
            canvas_zoom: CanvasZoom::Fit,
            pan: Vec2::ZERO,
            last_mouse_pos: None,
            brush_residual_dist: 0.0,

            canvas_texture: None,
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
                self.show_effects_panel,
            );
        }
    }

    fn document_changed(&mut self) {
        self.document_dirty = true;
        self.needs_recomposite = true;
    }

    fn history_changed(&mut self) {
        // Layer edits and brush strokes are the document operations in history.
        self.document_dirty = self.document.layers != self.saved_project.document.layers;
        self.needs_recomposite = true;
    }

    fn paint_at(&mut self, position: glam::Vec2) {
        let can_paint = self
            .document
            .selected_layer()
            .is_some_and(|layer| layer.visible && !layer.locked && layer.as_raster().is_some());
        if !can_paint {
            self.status_message = "Select a visible, unlocked raster layer to paint".into();
            return;
        }
        if self.last_mouse_pos.is_none() {
            self.history.push_snapshot(&self.document);
        }
        if let Some(buffer) = self
            .document
            .selected_layer_mut()
            .and_then(Layer::as_raster_mut)
        {
            if let Some(previous) = self.last_mouse_pos {
                BrushEngine::stroke_segment(
                    buffer,
                    previous,
                    position,
                    &self.brush_settings,
                    &mut self.brush_residual_dist,
                );
            } else {
                BrushEngine::stamp(buffer, position, &self.brush_settings);
                self.status_message = "Ready".into();
            }
            self.last_mouse_pos = Some(position);
            self.document_changed();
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

        doc.selected_layer_id = doc.layers.last().map(|l| l.id);
    }

    /// Rerenders the document layer composite into an egui TextureHandle
    fn update_texture(&mut self, ctx: &egui::Context) {
        let composite = self.effects.render(&self.document);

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

        self.needs_recomposite = false;
    }

    /// Renders the compact effect toggle
    fn draw_toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> bool {
        let desired_size = Vec2::new(38.0, 22.0);
        let (rect, response) = ui.allocate_exact_size(desired_size, Sense::click());
        let mut changed = false;

        if response.clicked() {
            *on = !*on;
            changed = true;
        }

        let painter = ui.painter();
        let bg_color = if *on {
            Color32::from_rgb(255, 59, 92) // Signature Coral Pink/Red
        } else {
            Color32::from_rgb(60, 60, 65)
        };

        painter.rect_filled(rect, CornerRadius::same(11), bg_color);

        // Thumb circle
        let thumb_radius = 8.5;
        let thumb_x = if *on {
            rect.max.x - 3.0 - thumb_radius
        } else {
            rect.min.x + 3.0 + thumb_radius
        };
        let thumb_center = Pos2::new(thumb_x, rect.center().y);
        painter.circle_filled(thumb_center, thumb_radius, Color32::WHITE);

        changed
    }
}

impl eframe::App for OxyLayerApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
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
                    native_menu::Action::Recent(path) => self.open_with_confirmation(&path, ctx),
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
        if in_window_menu {
            self.file_shortcuts(&ctx);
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

                    let (doc_icon_rect, _) =
                        ui.allocate_exact_size(Vec2::new(32.0, 26.0), Sense::hover());
                    ui.painter().rect_filled(
                        doc_icon_rect,
                        CornerRadius::same(8),
                        Color32::from_rgb(255, 75, 105),
                    );
                    ui.painter().text(
                        doc_icon_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "⧉",
                        egui::FontId::proportional(16.0),
                        Color32::WHITE,
                    );

                    if ui.button("+").on_hover_text("Add raster layer").clicked() {
                        self.add_layer();
                    }

                    let title = self.project_name();
                    let title_width = ui
                        .fonts_mut(|fonts| {
                            fonts
                                .layout_no_wrap(
                                    title.to_owned(),
                                    egui::FontId::proportional(15.0),
                                    Color32::WHITE,
                                )
                                .size()
                                .x
                                + 4.0
                        })
                        .min(180.0);
                    ui.add_sized(
                        [title_width, 22.0],
                        egui::Label::new(egui::RichText::new(title).size(15.0).strong()).truncate(),
                    )
                    .on_hover_text(title);
                    if self.has_unsaved_changes() {
                        ui.label(
                            egui::RichText::new("●")
                                .size(10.0)
                                .color(Color32::from_rgb(255, 75, 105)),
                        )
                        .on_hover_text("Unsaved changes");
                    }

                    if matches!(self.active_tool, ActiveTool::Brush | ActiveTool::Eraser) {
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
                        if ui
                            .add_enabled(self.history.can_redo(), egui::Button::new("↷"))
                            .on_hover_text("Redo")
                            .clicked()
                            && self.history.redo(&mut self.document)
                        {
                            self.history_changed();
                            ctx.request_repaint();
                        }
                        if ui
                            .add_enabled(self.history.can_undo(), egui::Button::new("↶"))
                            .on_hover_text("Undo")
                            .clicked()
                            && self.history.undo(&mut self.document)
                        {
                            self.history_changed();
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
                let scroll_delta = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll_delta != 0.0
                    && viewport_rect.contains(response.hover_pos().unwrap_or_default())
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

                // Recomposite document if needed
                if self.needs_recomposite || self.canvas_texture.is_none() {
                    self.update_texture(&ctx);
                }

                // Draw Document Image with rounded corners and subtle shadow
                if let Some(texture) = &self.canvas_texture {
                    painter.image(
                        texture.id(),
                        canvas_rect,
                        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }

                // Canvas outline
                painter.rect_stroke(
                    canvas_rect,
                    CornerRadius::same(24),
                    Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 255, 255, 30)),
                    StrokeKind::Inside,
                );

                let paint_tool = matches!(self.active_tool, ActiveTool::Brush | ActiveTool::Eraser);
                let dragging = response.dragged_by(egui::PointerButton::Primary);
                let paint_input = dragging || response.clicked_by(egui::PointerButton::Primary);
                if paint_tool && paint_input && !ui.input(|input| input.key_down(egui::Key::Space))
                {
                    if let Some(pos) = response
                        .hover_pos()
                        .filter(|pos| canvas_rect.contains(*pos))
                    {
                        self.paint_at(glam::Vec2::new(
                            (pos.x - canvas_rect.min.x) / self.zoom,
                            (pos.y - canvas_rect.min.y) / self.zoom,
                        ));
                    }
                }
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
            Vec2::new(TOOL_STRIP_WIDTH, 160.0),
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
                            self.active_tool = tool;
                            match tool {
                                ActiveTool::Effects => {
                                    self.show_effects_panel = true;
                                    self.active_sidebar_tab = SidebarTab::Effects;
                                }
                                ActiveTool::ColorGrading => {
                                    self.show_effects_panel = true;
                                    self.active_sidebar_tab = SidebarTab::ColorAdjustments;
                                }
                                ActiveTool::Brush => {
                                    self.brush_settings.is_eraser = false;
                                }
                                ActiveTool::Eraser => {
                                    self.brush_settings.is_eraser = true;
                                }
                            }
                        }
                    };

                    tool_icon(ActiveTool::Brush, "🖌", "Brush");
                    tool_icon(ActiveTool::Eraser, "⌫", "Eraser");
                    tool_icon(ActiveTool::Effects, "✻", "Effects");
                    tool_icon(ActiveTool::ColorGrading, "◐", "Color Adjustments");
                });
            });

        self.layers_panel(ui, total_rect);

        // 6. Effects and color controls
        if self.show_effects_panel {
            let effects_panel_height = (total_rect.height() - 32.0).clamp(110.0, 580.0);
            let effects_panel_rect = Rect::from_min_size(
                Pos2::new(
                    total_rect.max.x - TOOL_STRIP_WIDTH - TOOL_STRIP_MARGIN - EFFECTS_WIDTH - 12.0,
                    total_rect.min.y + 16.0,
                ),
                Vec2::new(EFFECTS_WIDTH, effects_panel_height),
            );

            let mut effects_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("effects_panel")
                    .max_rect(effects_panel_rect),
            );
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(28, 29, 34, 235))
                .corner_radius(CornerRadius::same(18))
                .stroke(Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                ))
                .inner_margin(14.0)
                .show(&mut effects_ui, |ui| {
                    ui.horizontal(|ui| {
                        let title = match self.active_sidebar_tab {
                            SidebarTab::Effects => "Effects",
                            SidebarTab::ColorAdjustments => "Color",
                        };
                        ui.label(
                            egui::RichText::new(title)
                                .size(15.0)
                                .strong()
                                .color(Color32::from_rgb(240, 240, 245)),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(
                                    egui::RichText::new("✕")
                                        .size(12.0)
                                        .color(Color32::from_rgb(160, 160, 170)),
                                )
                                .clicked()
                            {
                                self.show_effects_panel = false;
                            }
                        });
                    });

                    ui.add_space(8.0);

                    let scroll = egui::ScrollArea::vertical()
                        .max_height((effects_panel_height - 64.0).max(24.0));
                    scroll.show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(0.0, 10.0);

                        // Vignette
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(38, 39, 45, 180))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(12.0)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("Vignette")
                                            .size(14.0)
                                            .strong()
                                            .color(Color32::from_rgb(240, 240, 245)),
                                    );

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if Self::draw_toggle_switch(
                                                ui,
                                                &mut self.effects.vignette_enabled,
                                            ) {
                                                self.needs_recomposite = true;
                                            }
                                        },
                                    );
                                });

                                if self.effects.vignette_enabled {
                                    ui.add_space(8.0);

                                    // Radius Slider
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("Radius")
                                                .size(12.5)
                                                .color(Color32::from_rgb(190, 190, 200)),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(format!(
                                                    "{:.0}%",
                                                    self.effects.vignette_radius * 100.0
                                                ));
                                            },
                                        );
                                    });
                                    if ui
                                        .add(
                                            egui::Slider::new(
                                                &mut self.effects.vignette_radius,
                                                0.0..=1.0,
                                            )
                                            .show_value(false),
                                        )
                                        .changed()
                                    {
                                        self.needs_recomposite = true;
                                    }

                                    ui.add_space(4.0);

                                    // Intensity Slider
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("Intensity")
                                                .size(12.5)
                                                .color(Color32::from_rgb(190, 190, 200)),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(format!(
                                                    "{:.0}%",
                                                    self.effects.vignette_intensity * 100.0
                                                ));
                                            },
                                        );
                                    });
                                    if ui
                                        .add(
                                            egui::Slider::new(
                                                &mut self.effects.vignette_intensity,
                                                0.0..=1.0,
                                            )
                                            .show_value(false),
                                        )
                                        .changed()
                                    {
                                        self.needs_recomposite = true;
                                    }

                                    ui.add_space(4.0);

                                    // Falloff Slider
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("Falloff")
                                                .size(12.5)
                                                .color(Color32::from_rgb(190, 190, 200)),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(format!(
                                                    "{:.0}%",
                                                    self.effects.vignette_falloff * 100.0
                                                ));
                                            },
                                        );
                                    });
                                    if ui
                                        .add(
                                            egui::Slider::new(
                                                &mut self.effects.vignette_falloff,
                                                0.0..=1.0,
                                            )
                                            .show_value(false),
                                        )
                                        .changed()
                                    {
                                        self.needs_recomposite = true;
                                    }
                                }
                            });

                        // Focus blur
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(38, 39, 45, 180))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(12.0)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("Focus")
                                            .size(14.0)
                                            .strong()
                                            .color(Color32::from_rgb(240, 240, 245)),
                                    );

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if Self::draw_toggle_switch(
                                                ui,
                                                &mut self.effects.focus_enabled,
                                            ) {
                                                self.needs_recomposite = true;
                                            }
                                        },
                                    );
                                });

                                if self.effects.focus_enabled {
                                    ui.add_space(8.0);

                                    // Blur Slider
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("Blur")
                                                .size(12.5)
                                                .color(Color32::from_rgb(190, 190, 200)),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(format!(
                                                    "{:.1} px",
                                                    self.effects.focus_blur
                                                ));
                                            },
                                        );
                                    });
                                    if ui
                                        .add(
                                            egui::Slider::new(
                                                &mut self.effects.focus_blur,
                                                0.0..=20.0,
                                            )
                                            .show_value(false),
                                        )
                                        .changed()
                                    {
                                        self.needs_recomposite = true;
                                    }

                                    ui.add_space(4.0);

                                    // Transition Slider
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("Transition")
                                                .size(12.5)
                                                .color(Color32::from_rgb(190, 190, 200)),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(format!(
                                                    "{:.0}%",
                                                    self.effects.focus_transition * 100.0
                                                ));
                                            },
                                        );
                                    });
                                    if ui
                                        .add(
                                            egui::Slider::new(
                                                &mut self.effects.focus_transition,
                                                0.0..=1.0,
                                            )
                                            .show_value(false),
                                        )
                                        .changed()
                                    {
                                        self.needs_recomposite = true;
                                    }
                                }
                            });

                        // EFFECT BLOCK 3: COLOR ADJUSTMENTS (If Color Grading tab active)
                        if self.active_sidebar_tab == SidebarTab::ColorAdjustments {
                            egui::Frame::new()
                                .fill(Color32::from_rgba_unmultiplied(38, 39, 45, 180))
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(12.0)
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new("Color Adjustments")
                                            .size(14.0)
                                            .strong()
                                            .color(Color32::from_rgb(240, 240, 245)),
                                    );
                                    ui.add_space(6.0);

                                    let mut changed = false;

                                    ui.horizontal(|ui| {
                                        ui.label("Exposure:");
                                        changed |= ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut self.effects.color_adjustments.exposure,
                                                    -3.0..=3.0,
                                                )
                                                .suffix(" EV"),
                                            )
                                            .changed();
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Brightness:");
                                        changed |= ui
                                            .add(egui::Slider::new(
                                                &mut self.effects.color_adjustments.brightness,
                                                -0.8..=0.8,
                                            ))
                                            .changed();
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Contrast:");
                                        changed |= ui
                                            .add(egui::Slider::new(
                                                &mut self.effects.color_adjustments.contrast,
                                                -0.8..=0.8,
                                            ))
                                            .changed();
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Saturation:");
                                        changed |= ui
                                            .add(egui::Slider::new(
                                                &mut self.effects.color_adjustments.saturation,
                                                -1.0..=1.0,
                                            ))
                                            .changed();
                                    });

                                    ui.horizontal(|ui| {
                                        ui.label("Temperature:");
                                        changed |= ui
                                            .add(egui::Slider::new(
                                                &mut self.effects.color_adjustments.temperature,
                                                -1.0..=1.0,
                                            ))
                                            .changed();
                                    });

                                    if changed {
                                        self.needs_recomposite = true;
                                    }
                                });
                        }
                    });
                });
        }
        self.rename_layer_dialog(&ctx);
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
            app.install_platform_menu(&creation.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}
