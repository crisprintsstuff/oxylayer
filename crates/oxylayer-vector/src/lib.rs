use kurbo::{BezPath, Circle, Ellipse, Point, Rect, RoundedRect, Shape};
use oxylayer_pixels::{PixelBuffer, Rgba8};
mod design;
mod fill;
mod fill_layer;
pub use fill_layer::{FillLayer, ImageTile};
mod lighting;
pub use fill::{ColorStop, Gradient, GradientKind, Pattern, PatternKind, Spread};
mod path;
pub use path::{Command, NodeEdit, PathData};
mod boolean;
pub use boolean::Boolean;
mod fonts;
mod text;
pub use design::{Drawing, Outline, Shadow, ShapeData, StrokePosition, Style};
pub use fonts::{system_fonts, Typeface};
use serde::{Deserialize, Serialize};
pub use text::{Alignment, Caret, Font, TextData, TextLayout};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum VectorShape {
    Path(PathData),
    Rectangle {
        width: f64,
        height: f64,
        corner_radius: f64,
    },
    Circle {
        radius: f64,
    },
    Ellipse {
        rx: f64,
        ry: f64,
    },
    Star {
        points: u32,
        inner_radius: f64,
        outer_radius: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorElement {
    pub shape: VectorShape,
    pub fill_color: Option<Rgba8>,
    pub stroke_color: Option<Rgba8>,
    pub stroke_width: f64,
    pub pos_x: f64,
    pub pos_y: f64,
}

impl VectorElement {
    pub fn new_rectangle(x: f64, y: f64, width: f64, height: f64, corner_radius: f64) -> Self {
        Self {
            shape: VectorShape::Rectangle {
                width,
                height,
                corner_radius,
            },
            fill_color: Some(Rgba8::new(0, 122, 255, 255)), // System Blue
            stroke_color: Some(Rgba8::WHITE),
            stroke_width: 2.0,
            pos_x: x,
            pos_y: y,
        }
    }

    pub fn new_circle(center_x: f64, center_y: f64, radius: f64) -> Self {
        Self {
            shape: VectorShape::Circle { radius },
            fill_color: Some(Rgba8::new(255, 45, 85, 255)), // System Pink
            stroke_color: None,
            stroke_width: 0.0,
            pos_x: center_x,
            pos_y: center_y,
        }
    }

    pub fn new_star(
        center_x: f64,
        center_y: f64,
        points: u32,
        inner_radius: f64,
        outer_radius: f64,
    ) -> Self {
        Self {
            shape: VectorShape::Star {
                points,
                inner_radius,
                outer_radius,
            },
            fill_color: Some(Rgba8::new(255, 204, 0, 255)), // System Yellow
            stroke_color: Some(Rgba8::BLACK),
            stroke_width: 1.5,
            pos_x: center_x,
            pos_y: center_y,
        }
    }

    /// Converts to kurbo BezPath
    pub fn to_bez_path(&self) -> BezPath {
        match &self.shape {
            VectorShape::Path(data) => data.bezier(self.pos_x, self.pos_y),
            VectorShape::Rectangle {
                width,
                height,
                corner_radius,
            } => {
                let rect = Rect::new(
                    self.pos_x,
                    self.pos_y,
                    self.pos_x + width,
                    self.pos_y + height,
                );
                if *corner_radius > 0.0 {
                    RoundedRect::from_rect(rect, *corner_radius).to_path(0.1)
                } else {
                    rect.to_path(0.1)
                }
            }
            VectorShape::Circle { radius } => {
                Circle::new(Point::new(self.pos_x, self.pos_y), *radius).to_path(0.1)
            }
            VectorShape::Ellipse { rx, ry } => {
                Ellipse::new(Point::new(self.pos_x, self.pos_y), (*rx, *ry), 0.0).to_path(0.1)
            }
            VectorShape::Star {
                points,
                inner_radius,
                outer_radius,
            } => {
                let mut path = BezPath::new();
                let pts = (*points).clamp(3, 64);
                let step = std::f64::consts::PI / pts as f64;

                for i in 0..(pts * 2) {
                    let r = if i % 2 == 0 {
                        *outer_radius
                    } else {
                        *inner_radius
                    };
                    let angle = i as f64 * step - std::f64::consts::FRAC_PI_2;
                    let x = self.pos_x + r * angle.cos();
                    let y = self.pos_y + r * angle.sin();

                    if i == 0 {
                        path.move_to(Point::new(x, y));
                    } else {
                        path.line_to(Point::new(x, y));
                    }
                }
                path.close_path();
                path
            }
        }
    }

    /// Rasterizes vector shape to a target PixelBuffer with anti-aliasing
    pub fn rasterize(&self, target: &mut PixelBuffer) {
        design::paint_element(self, target);
    }
}
