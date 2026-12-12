//! Combine filled outlines in canvas space without sampling pixels.
use crate::{Drawing, PathData};
use glam::{Affine2, Vec2};
use kurbo::{Affine, BezPath};
use linesweeper::topology::Topology;

#[derive(Clone, Copy, Debug)]
pub enum Boolean {
    Union,
    Subtract,
    Intersect,
    Exclude,
}

fn outline((drawing, matrix): (&Drawing, Affine2)) -> Option<BezPath> {
    let (path, origin) = PathData::from_path(drawing.outline()?, drawing.even_odd())?;
    if path.commands.len() > 4096 || !matrix.is_finite() {
        return None;
    }
    let origin = origin + drawing.offset;
    let path = path.bezier(origin.x as f64, origin.y as f64);
    Some(Affine::new(matrix.to_cols_array().map(f64::from)) * path)
}

impl Boolean {
    pub fn combine(
        self,
        lower: (&Drawing, Affine2),
        upper: (&Drawing, Affine2),
    ) -> Result<(PathData, Vec2), &'static str> {
        let invalid = "Use two closed shapes with up to 4,096 commands each";
        let a = outline(lower).ok_or(invalid)?;
        let b = outline(upper).ok_or(invalid)?;
        let topology = Topology::from_paths_binary(&a, &b, 0.0001).map_err(|_| invalid)?;
        let inside = |w: i32, even_odd| if even_odd { w % 2 != 0 } else { w != 0 };
        let contours = topology.contours(|w| {
            let a = inside(w.shape_a, lower.0.even_odd());
            let b = inside(w.shape_b, upper.0.even_odd());
            match self {
                Self::Union => a || b,
                Self::Subtract => a && !b,
                Self::Intersect => a && b,
                Self::Exclude => a != b,
            }
        });
        let mut result = BezPath::new();
        for c in contours.contours() {
            result.extend(c.path.elements().iter().copied());
            if result.elements().len() > 65536 {
                return Err("Result has too many nodes");
            }
        }
        let path = crate::design::from_bezier(&result).ok_or("The result is empty")?;
        PathData::from_path(&path, true).ok_or("Result exceeds path limits")
    }
}
