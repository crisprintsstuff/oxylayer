pub mod blend;
pub mod document;
pub mod fill;
mod groups;
pub use groups::{LayerInfo, StackEdit};
pub mod history;
pub mod layer;
pub mod selection;
mod sizing;
pub use sizing::{valid_dimensions, Anchor, Sampling};
pub mod transform;

pub use blend::BlendMode;
pub use document::{Document, Guide};
pub use history::HistoryManager;
pub use layer::{Layer, LayerId, LayerKind, ShapeData, TextData};
pub use oxylayer_pixels::{buffer, color, PixelBuffer, Rgba32F, Rgba8};
pub use selection::{MaskSettings, Selection};
pub use transform::Transform2D;

#[derive(thiserror::Error, Debug)]
pub enum OxyError {
    #[error("Layer not found: {0:?}")]
    LayerNotFound(LayerId),
    #[error("Invalid dimensions: {0}x{1}")]
    InvalidDimensions(u32, u32),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}
