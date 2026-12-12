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
        Self::from_local(path, even_odd, origin, size).map(|data| (data, origin))
    }

    pub(crate) fn from_local(
        path: &Path,
        even_odd: bool,
        origin: Vec2,
        size: Vec2,
    ) -> Option<Self> {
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
        data.valid().then_some(data)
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

#[derive(Clone, Copy, Debug)]
pub enum NodeEdit {
    Split,
    Delete,
    ToggleCurve,
}

impl Command {
    pub fn end(self) -> Option<Vec2> {
        match self {
            Self::Move(p) | Self::Line(p) | Self::Quad(_, p) | Self::Cubic(_, _, p) => Some(p),
            Self::Close => None,
        }
    }
}

impl PathData {
    /// Normalize canvas points onto an integer local grid, preserving subpixels.
    pub fn from_commands(commands: Vec<Command>) -> Option<(Self, Vec2)> {
        let data = Self {
            commands: commands.into(),
            size: Vec2::ONE,
            even_odd: false,
        };
        if !matches!(data.commands.first(), Some(Command::Move(_))) || data.commands.len() > 65536 {
            return None;
        }
        let path = crate::design::from_bezier(&data.bezier(0., 0.))?;
        Self::from_path(&path, false)
    }

    pub fn svg_path(&self, origin: Vec2) -> String {
        self.bezier(origin.x as f64, origin.y as f64).to_svg()
    }

    /// Edits apply to the segment leaving the selected anchor. De Casteljau
    /// subdivision preserves the curve, including its endpoint tangents.
    pub fn edit_node(&mut self, index: usize, edit: NodeEdit) -> Option<usize> {
        use Command::*;
        let p = self.commands.get(index)?.end()?;
        let mut cmds = self.commands.to_vec();
        let first = cmds[..=index].iter().rposition(|c| matches!(c, Move(_)))?;
        let end = first
            + 1
            + cmds[first + 1..]
                .iter()
                .take_while(|c| !matches!(c, Move(_) | Close))
                .count();
        if index >= end {
            return None;
        }
        let closed = matches!(cmds.get(end), Some(Close));
        let next = index + 1;
        let selected = match edit {
            NodeEdit::Delete => {
                let repeated = closed && cmds[first].end() == cmds[end - 1].end();
                let count = end - first - usize::from(repeated);
                if count <= if closed { 3 } else { 2 } {
                    return None;
                }
                // The last curve can terminate on the first anchor. Removing
                // that anchor must remove its duplicate endpoint as well.
                if repeated && index == first {
                    cmds.remove(end - 1);
                }
                cmds.remove(index);
                if first == index {
                    cmds[first] = Move(cmds[first].end()?);
                }
                index.min(end - 2)
            }
            NodeEdit::Split | NodeEdit::ToggleCurve => {
                let mut segment = *cmds.get(next)?;
                if matches!(segment, Move(_)) {
                    return None;
                }
                let closing = matches!(segment, Close);
                if closing {
                    segment = Line(cmds[first].end()?);
                }
                let q = segment.end()?;
                if matches!(edit, NodeEdit::ToggleCurve) {
                    let replacement = if matches!(segment, Line(_)) {
                        Cubic(p.lerp(q, 1. / 3.), p.lerp(q, 2. / 3.), q)
                    } else {
                        Line(q)
                    };
                    if closing {
                        cmds.insert(next, replacement);
                    } else {
                        cmds[next] = replacement;
                    }
                    index
                } else {
                    let (left, right) = match segment {
                        Line(_) => (Line(p.midpoint(q)), Line(q)),
                        Quad(a, _) => {
                            let (a, b) = (p.midpoint(a), a.midpoint(q));
                            (Quad(a, a.midpoint(b)), Quad(b, q))
                        }
                        Cubic(a, b, _) => {
                            let (a, b, c) = (p.midpoint(a), a.midpoint(b), b.midpoint(q));
                            let (d, e) = (a.midpoint(b), b.midpoint(c));
                            (Cubic(a, d, d.midpoint(e)), Cubic(e, c, q))
                        }
                        _ => return None,
                    };
                    if !closing {
                        cmds[next] = right;
                    }
                    cmds.insert(next, left);
                    next
                }
            }
        };
        if cmds.len() > 65536 {
            return None;
        }
        self.commands = cmds.into();
        Some(selected)
    }
}
