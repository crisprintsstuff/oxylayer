use crate::blend::BlendMode;
use crate::buffer::PixelBuffer;
use crate::transform::Transform2D;
use glam::Vec2;
use oxylayer_filter::{apply_stack, ColorAdjustments, Effect};
use oxylayer_vector::Drawing;
pub use oxylayer_vector::{ShapeData, TextData};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LayerId(pub Uuid);

impl LayerId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for LayerId {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LayerKind {
    Raster(PixelBuffer),
    Fill(oxylayer_vector::FillLayer),
    Text(TextData),
    Shape(ShapeData),
    Group(Vec<LayerId>),
    /// Apply this layer's settings to the composite beneath it.
    Adjustment,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    /// Protect raster alpha during pixel edits. Masks have their own coverage.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lock_alpha: bool,
    pub opacity: f32, // 0.0 .. 1.0
    pub blend_mode: BlendMode,
    pub transform: Transform2D,
    /// Restrict this layer to the nearest unclipped sibling below it.
    pub is_clipping_mask: bool,
    /// Layer-local coverage in the alpha channel. RGB is ignored.
    pub mask: Option<PixelBuffer>,
    #[serde(default, skip_serializing_if = "crate::MaskSettings::is_default")]
    pub mask_settings: crate::MaskSettings,
    #[serde(default, skip_serializing_if = "ColorAdjustments::is_identity")]
    pub adjustments: ColorAdjustments,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    pub kind: LayerKind,
}

impl Layer {
    fn new(name: impl Into<String>, kind: LayerKind) -> Self {
        Self {
            id: LayerId::new(),
            name: name.into(),
            visible: true,
            locked: false,
            lock_alpha: false,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            transform: Transform2D::default(),
            is_clipping_mask: false,
            mask: None,
            mask_settings: Default::default(),
            adjustments: Default::default(),
            effects: Vec::new(),
            kind,
        }
    }

    pub fn new_raster(name: impl Into<String>, buffer: PixelBuffer) -> Self {
        Self::new(name, LayerKind::Raster(buffer))
    }

    pub fn new_fill(name: impl Into<String>, fill: oxylayer_vector::FillLayer) -> Self {
        Self::new(name, LayerKind::Fill(fill))
    }

    pub fn is_fill(&self) -> bool {
        matches!(self.kind, LayerKind::Fill(_))
    }

    /// Image and fill masks share the layer's local pixel grid.
    pub fn pixel_dimensions(&self) -> Option<(u32, u32)> {
        match &self.kind {
            LayerKind::Raster(b) => Some((b.width(), b.height())),
            LayerKind::Fill(f) => Some((f.width, f.height)),
            _ => None,
        }
    }

    pub fn new_text(name: impl Into<String>, text: impl Into<String>, font_size: f32) -> Self {
        Self::new(
            name,
            LayerKind::Text(TextData {
                text: text.into(),
                font_size,
                ..Default::default()
            }),
        )
    }

    pub fn new_shape(name: impl Into<String>, data: ShapeData) -> Self {
        Self::new(name, LayerKind::Shape(data))
    }

    pub fn new_adjustment(name: impl Into<String>) -> Self {
        Self::new(name, LayerKind::Adjustment)
    }

    pub fn is_adjustment(&self) -> bool {
        matches!(self.kind, LayerKind::Adjustment)
    }

    pub fn new_group(name: impl Into<String>) -> Self {
        Self::new(name, LayerKind::Group(Vec::new()))
    }

    pub fn drawing(&self) -> Option<Drawing> {
        match &self.kind {
            LayerKind::Text(text) => Some(text.drawing()),
            LayerKind::Fill(fill) => Some(fill.drawing()),
            LayerKind::Shape(shape) => Some(shape.drawing()),
            _ => None,
        }
    }

    pub fn size(&self) -> Option<Vec2> {
        if let Some((w, h)) = self.pixel_dimensions() {
            Some(Vec2::new(w as f32, h as f32))
        } else {
            self.drawing().map(|d| d.size)
        }
    }

    /// Members already use canvas coordinates. A group transform only
    /// positions its mask, which must not expand the Arrange frame.
    pub fn transform_size(&self) -> Option<Vec2> {
        self.size().or_else(|| {
            self.mask
                .as_ref()
                .map(|m| Vec2::new(m.width() as f32, m.height() as f32))
        })
    }

    /// Process a copy-on-write raster before the layer mask and transform.
    pub fn apply_effects(&self, buffer: &mut PixelBuffer, scale: f32) {
        self.adjustments.apply_to_buffer(buffer);
        apply_stack(buffer, &self.effects, scale);
    }

    pub fn has_active_effects(&self) -> bool {
        !self.adjustments.is_identity() || self.effects.iter().any(Effect::is_active)
    }

    pub fn as_raster(&self) -> Option<&PixelBuffer> {
        match &self.kind {
            LayerKind::Raster(buf) => Some(buf),
            _ => None,
        }
    }

    pub fn as_raster_mut(&mut self) -> Option<&mut PixelBuffer> {
        match &mut self.kind {
            LayerKind::Raster(buf) => Some(buf),
            _ => None,
        }
    }
}
