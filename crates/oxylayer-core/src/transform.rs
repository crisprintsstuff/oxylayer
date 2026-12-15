use glam::{Affine2, Vec2};
use serde::{Deserialize, Serialize};

/// 2D Transform for layers and objects
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform2D {
    pub translation: Vec2,
    pub rotation: f32, // In radians
    pub scale: Vec2,
    /// Horizontal shear in the rotated frame, needed for nonuniform world scaling.
    #[serde(default, skip_serializing_if = "zero")]
    pub shear: f32,
    pub pivot: Vec2, // Normalized pivot within layer bounds (0.5, 0.5 = center)
}

fn zero(value: &f32) -> bool {
    *value == 0.
}

impl Default for Transform2D {
    fn default() -> Self {
        Self {
            translation: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
            shear: 0.,
            pivot: Vec2::new(0.5, 0.5),
        }
    }
}

impl Transform2D {
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            translation: Vec2::new(x, y),
            ..Default::default()
        }
    }

    pub(crate) fn resize_world(&mut self, size: Vec2, ratio: Vec2) {
        let pivot = self.pivot * size;
        self.translation = (self.translation + pivot) * ratio - pivot;
        if ratio.x == ratio.y {
            self.scale *= ratio;
            return;
        }
        // Factor the stretched basis as rotation × shear × signed scale.
        // Keeping the signs in scale preserves the user's flip controls.
        let x = Vec2::from_angle(self.rotation);
        let stretched = x * ratio;
        let length = stretched.length();
        let axis = stretched / length;
        let y = (x.perp() + x * self.shear) * ratio;
        let height = ratio.x * ratio.y / length;
        self.shear = axis.dot(y) / height;
        self.rotation = axis.to_angle();
        self.scale *= Vec2::new(length, height);
    }

    /// Computes the forward 2D affine matrix for a layer of given width and height
    pub fn to_affine2(&self, width: f32, height: f32) -> Affine2 {
        let pivot_px = Vec2::new(self.pivot.x * width, self.pivot.y * height);

        let mut basis = Affine2::from_scale(self.scale);
        basis.matrix2.y_axis.x = self.shear * self.scale.y;
        Affine2::from_translation(self.translation + pivot_px)
            * Affine2::from_angle(self.rotation)
            * basis
            * Affine2::from_translation(-pivot_px)
    }

    /// Computes the inverse matrix to map canvas coordinates back to layer pixel coordinates
    pub fn to_inverse_affine2(&self, width: f32, height: f32) -> Option<Affine2> {
        let forward = self.to_affine2(width, height);
        let det = forward.matrix2.determinant();
        if !det.is_finite() || det.abs() < 1e-12 {
            None
        } else {
            Some(forward.inverse())
        }
    }
}
