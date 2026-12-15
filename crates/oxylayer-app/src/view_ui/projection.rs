//! Canvas angles are a display transform. Keep document points, layer
//! transforms, selection pixels and export dimensions in their original frame.
use eframe::egui::{self, emath::Rot2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2};

#[derive(Clone, Copy)]
pub(crate) struct Projection {
    pub rect: Rect,
    pub rotation: Rot2,
    pub zoom: f32,
}

impl Projection {
    pub fn new(rect: Rect, zoom: f32, degrees: f32) -> Self {
        Self {
            rect,
            zoom,
            rotation: Rot2::from_angle(degrees.to_radians()),
        }
    }

    // Project already zoomed points, e.g. crop grid and mirrored cursors.
    pub fn turn(self, p: Pos2) -> Pos2 {
        if self.rotation == Rot2::IDENTITY {
            return p;
        }
        self.rect.center() + self.rotation * (p - self.rect.center())
    }

    pub fn flat(self, p: Pos2) -> Pos2 {
        if self.rotation == Rot2::IDENTITY {
            return p;
        }
        self.rect.center() + self.rotation.inverse() * (p - self.rect.center())
    }

    pub fn world(self, p: Pos2) -> glam::Vec2 {
        let v = (self.flat(p) - self.rect.min) / self.zoom;
        glam::vec2(v.x, v.y)
    }

    pub fn delta(self, v: Vec2) -> glam::Vec2 {
        let v = self.rotation.inverse() * v / self.zoom;
        glam::vec2(v.x, v.y)
    }

    pub fn screen(self, v: glam::Vec2) -> Pos2 {
        self.turn(self.rect.min + egui::vec2(v.x, v.y) * self.zoom)
    }

    pub fn contains(self, p: Pos2) -> bool {
        self.rect.contains(self.flat(p))
    }

    pub fn corners(self, rect: Rect) -> [Pos2; 4] {
        corners(rect).map(|p| self.turn(p))
    }

    pub fn image(self, painter: &Painter, texture: egui::TextureId) {
        let mut mesh = Mesh::with_texture(texture);
        mesh.add_rect_with_uv(
            self.rect,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
        self.draw_mesh(painter, mesh);
    }

    fn draw_mesh(self, painter: &Painter, mut mesh: Mesh) {
        for v in &mut mesh.vertices {
            v.pos = self.turn(v.pos);
        }
        painter.add(Shape::mesh(mesh));
    }

    pub fn outline(self, painter: &Painter) {
        painter.add(Shape::closed_line(
            self.corners(self.rect).to_vec(),
            Stroke::new(1.5, Color32::from_white_alpha(30)),
        ));
    }

    pub fn checkerboard(self, painter: &Painter) {
        // Bound the work by the visible viewport even at very high zoom.
        let visible = Rect::from_points(&corners(painter.clip_rect()).map(|p| self.flat(p)))
            .intersect(self.rect);
        if !visible.is_positive() {
            return;
        }
        const STEP: f32 = 14.;
        let first = (visible.min - self.rect.min) / STEP;
        let last = (visible.max - self.rect.min) / STEP;
        let mut mesh = Mesh::default();
        for y in first.y.floor() as i32..last.y.ceil() as i32 {
            for x in first.x.floor() as i32..last.x.ceil() as i32 {
                let color = if (x + y) % 2 == 0 {
                    Color32::from_rgb(25, 25, 28)
                } else {
                    Color32::from_rgb(18, 18, 20)
                };
                let tile = Rect::from_min_size(
                    self.rect.min + egui::vec2(x as f32, y as f32) * STEP,
                    Vec2::splat(STEP),
                );
                mesh.add_colored_rect(tile.intersect(self.rect), color);
            }
        }
        self.draw_mesh(painter, mesh);
    }
}

fn corners(r: Rect) -> [Pos2; 4] {
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

impl crate::OxyLayerApp {
    pub(crate) fn projection(&self, canvas: Rect) -> Projection {
        Projection::new(canvas, self.zoom, self.navigation.angle)
    }
}
