//! Layer-local contours shared by snapshots until a point is edited.
use glam::Vec2;
use kurbo::{BezPath, Point};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tiny_skia::{Path, PathSegment};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Command {
    Move(Vec2),
    Line(Vec2),
    Quad(Vec2, Vec2),
    Cubic(Vec2, Vec2, Vec2),
    Close,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PathData {
    pub size: Vec2,
    pub commands: Arc<[Command]>,
    pub even_odd: bool,
}

impl PathData {
    /// Align the local raster grid with the source page, keeping fractional nodes.
    pub fn from_path(path: &Path, even_odd: bool) -> Option<(Self, Vec2)> {
        let b = path.bounds();
        let origin = Vec2::new(b.left(), b.top()).floor();
        let size = (Vec2::new(b.right(), b.bottom()).ceil() - origin).max(Vec2::ONE);
        let local = |p: tiny_skia::Point| Vec2::new(p.x, p.y) - origin;
        let commands = path
            .segments()
            .map(|s| match s {
                PathSegment::MoveTo(p) => Command::Move(local(p)),
                PathSegment::LineTo(p) => Command::Line(local(p)),
                PathSegment::QuadTo(a, p) => Command::Quad(local(a), local(p)),
                PathSegment::CubicTo(a, b, p) => Command::Cubic(local(a), local(b), local(p)),
                PathSegment::Close => Command::Close,
            })
            .collect();
        let data = Self {
            size,
            commands,
            even_odd,
        };
        data.valid().then_some((data, origin))
    }

    pub fn valid(&self) -> bool {
        let valid = |p: Vec2| p.is_finite() && p.abs().max_element() <= 16384.;
        self.size.is_finite()
            && self.size.min_element() >= 1.
            && self.size.max_element() <= 16384.
            && (2..=65536).contains(&self.commands.len())
            && matches!(self.commands.first(), Some(Command::Move(_)))
            && self.commands.iter().all(|cmd| match *cmd {
                Command::Move(p) | Command::Line(p) => valid(p),
                Command::Quad(a, p) => valid(a) && valid(p),
                Command::Cubic(a, b, p) => valid(a) && valid(b) && valid(p),
                Command::Close => true,
            })
    }

    pub(crate) fn bezier(&self, x: f64, y: f64) -> BezPath {
        let mut path = BezPath::new();
        let at = |p: Vec2| Point::new(x + p.x as f64, y + p.y as f64);
        for cmd in self.commands.iter() {
            match *cmd {
                Command::Move(p) => path.move_to(at(p)),
                Command::Line(p) => path.line_to(at(p)),
                Command::Quad(a, p) => path.quad_to(at(a), at(p)),
                Command::Cubic(a, b, p) => path.curve_to(at(a), at(b), at(p)),
                Command::Close => path.close_path(),
            }
        }
        path
    }
}
