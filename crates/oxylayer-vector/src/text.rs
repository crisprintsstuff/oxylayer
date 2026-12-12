use crate::{Drawing, Style};
use harfrust::{FontRef, ShaperData, UnicodeBuffer};
use oxylayer_pixels::Rgba8;
use serde::{Deserialize, Serialize};
use tiny_skia::PathBuilder;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Font {
    #[default]
    Ubuntu,
    Hack,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Alignment {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextData {
    pub text: String,
    pub font_size: f32,
    pub color: Rgba8,
    pub letter_spacing: f32,
    pub line_height: f32,
    pub font: Font,
    pub alignment: Alignment,
    pub style: Style,
}

impl Default for TextData {
    fn default() -> Self {
        Self {
            text: "Text".into(),
            font_size: 24.,
            color: Rgba8::WHITE,
            letter_spacing: 0.,
            line_height: 1.2,
            font: Font::default(),
            alignment: Alignment::default(),
            style: Style::default(),
        }
    }
}

// TrueType outlines use an upward y-axis and font units. Convert at the
// baseline so kerning, mark placement and the outline share one coordinate space.
struct Pen {
    path: PathBuilder,
    scale: f32,
    x: f32,
    y: f32,
}
impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path
            .move_to(self.x + x * self.scale, self.y - y * self.scale);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path
            .line_to(self.x + x * self.scale, self.y - y * self.scale);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.path.quad_to(
            self.x + a * self.scale,
            self.y - b * self.scale,
            self.x + x * self.scale,
            self.y - y * self.scale,
        );
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.path.cubic_to(
            self.x + a * self.scale,
            self.y - b * self.scale,
            self.x + c * self.scale,
            self.y - d * self.scale,
            self.x + x * self.scale,
            self.y - y * self.scale,
        );
    }
    fn close(&mut self) {
        self.path.close();
    }
}

impl TextData {
    pub fn valid(&self) -> bool {
        self.text.chars().count() <= 4096
            && self.style.valid()
            && (1.0..=2048.).contains(&self.font_size)
            && (0.5..=5.).contains(&self.line_height)
            && (-20.0..=100.).contains(&self.letter_spacing)
    }

    pub fn drawing(&self) -> Drawing {
        let bytes = match self.font {
            Font::Ubuntu => epaint_default_fonts::UBUNTU_LIGHT,
            Font::Hack => epaint_default_fonts::HACK_REGULAR,
        };
        let face = Face::parse(bytes, 0).expect("bundled typeface");
        let font = FontRef::new(bytes).expect("bundled typeface");
        let data = ShaperData::new(&font);
        let shaper = data.shaper(&font).build();
        let size = self.font_size.clamp(1., 2048.);
        let scale = size / face.units_per_em() as f32;
        let mut pen = Pen {
            path: PathBuilder::new(),
            scale,
            x: 0.,
            y: 0.,
        };
        let spacing = self.letter_spacing.clamp(-size * 0.5, 512.);
        let leading = size * self.line_height.clamp(0.5, 5.);
        let mut lines = Vec::new();
        let mut width = 1_f32;
        for line in self.text.split('\n') {
            let mut input = UnicodeBuffer::new();
            input.push_str(line);
            input.guess_segment_properties();
            let glyphs = shaper.shape(input, Default::default());
            let mut x = 0.;
            let mut last = None;
            let mut run = Vec::new();
            for (info, pos) in glyphs.glyph_infos().iter().zip(glyphs.glyph_positions()) {
                if last.is_some_and(|prev| prev != info.cluster) {
                    x += spacing;
                }
                last = Some(info.cluster);
                run.push((
                    GlyphId(info.glyph_id as u16),
                    x + pos.x_offset as f32 * scale,
                    pos.y_offset as f32 * scale,
                ));
                x += pos.x_advance as f32 * scale;
            }
            width = width.max(x);
            lines.push((x, run));
        }
        let height = (face.ascender() as f32 - face.descender() as f32) * scale
            + (lines.len() - 1) as f32 * leading;
        for (line, (advance, run)) in lines.into_iter().enumerate() {
            let start = (width - advance)
                * match self.alignment {
                    Alignment::Left => 0.,
                    Alignment::Center => 0.5,
                    Alignment::Right => 1.,
                };
            for (glyph, x, y) in run {
                pen.x = start + x;
                pen.y = face.ascender() as f32 * scale + line as f32 * leading - y;
                face.outline_glyph(glyph, &mut pen);
            }
        }
        Drawing::new(pen.path.finish(), width, height, self.color, self.style)
    }
}
