use crate::Project;
use oxylayer_core::{Document, Layer, Rgba8, ShapeData};
use oxylayer_vector::{Gradient, PathData, Style, VectorShape};
use tiny_skia::Path;

/// Limit cumulative work as well as the dimensions of each individual object.
pub(super) struct Artwork {
    pub doc: Document,
    pixels: u64,
    segments: usize,
}

impl Artwork {
    pub fn new(w: u32, h: u32) -> Self {
        Self {
            doc: Document::empty("EPS", w, h),
            pixels: 0,
            segments: 0,
        }
    }

    pub fn reserve(&mut self, pixels: u64, segments: usize) -> Option<()> {
        self.pixels += pixels;
        self.segments += segments;
        (self.doc.layers.len() < 4096 && self.pixels <= 64 * 1024 * 1024 && self.segments <= 131072)
            .then_some(())
    }

    pub fn add_path(
        &mut self,
        path: Path,
        color: Rgba8,
        gradient: Option<Gradient>,
        even_odd: bool,
    ) -> Option<()> {
        let (data, origin) = PathData::from_path(&path, even_odd)?;
        self.reserve(data.size.x as u64 * data.size.y as u64, data.commands.len())?;
        let kind = if gradient.is_some() {
            "Gradient"
        } else {
            "Path"
        };
        let mut layer = Layer::new_shape(
            format!("{kind} {}", self.doc.layer_count() + 1),
            ShapeData {
                shape: VectorShape::Path(data),
                color,
                style: Style {
                    gradient,
                    ..Default::default()
                },
            },
        );
        layer.transform.translation = origin;
        self.doc.add_layer(layer);
        Some(())
    }

    pub fn project(mut self, title: &str) -> Project {
        self.doc.title = title.into();
        Project {
            document: self.doc,
            effects: Default::default(),
        }
    }
}
