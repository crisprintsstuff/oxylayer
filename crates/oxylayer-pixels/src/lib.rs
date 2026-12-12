//! Shared pixel primitives used by both filters and the document compositor.
pub mod buffer;
pub mod color;

pub use buffer::PixelBuffer;
pub use color::{Rgba32F, Rgba8};
