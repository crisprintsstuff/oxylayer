use crate::{fonts, Drawing, PathData, Style};
use glam::Vec2;
use harfrust::{Feature, ShapeOptions, Tag};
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
    /// A PostScript face name, with `font` retained as the portable fallback.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_font: Option<String>,
    pub kerning: bool,
    pub baseline_shift: f32,
    pub paragraph_spacing: f32,
    pub box_width: Option<f32>,
    pub baseline: Option<PathData>,
    pub path_offset: f32,
    pub reverse_path: bool,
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
            system_font: None,
            kerning: true,
            baseline_shift: 0.,
            paragraph_spacing: 0.,
            box_width: None,
            baseline: None,
            path_offset: 0.,
            reverse_path: false,
            alignment: Alignment::default(),
            style: Style::default(),
        }
    }
}

/// Character indices match the editor, including for multibyte and ligated text.
/// Coordinates are local to the logical text frame, before Drawing::offset.
#[derive(Clone, Copy)]
pub struct Caret {
    pub index: usize,
    pub top: Vec2,
    pub bottom: Vec2,
    pub line: usize,
}

pub struct TextLayout {
    pub drawing: Drawing,
    pub carets: Vec<Caret>,
}

impl TextLayout {
    pub fn nearest(&self, point: Vec2) -> &Caret {
        let distance = |c: &Caret| point.distance_squared((c.top + c.bottom) * 0.5);
        self.carets
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .unwrap()
    }
}

struct Segment {
    start: f32,
    point: Vec2,
    direction: Vec2,
}

#[derive(Default)]
struct Track {
    segments: Vec<Segment>,
    length: f32,
}

impl Track {
    fn new(path: &PathData) -> Option<Self> {
        use kurbo::PathEl;
        let mut track = Self::default();
        let first = path.commands.first()?.end()?;
        let mut previous = first;
        // Only the first contour is a baseline. Never jump across a hole.
        let bezier = path.bezier(0., 0.);
        let mut iter = bezier.iter();
        let start = iter.next()?;
        let contour =
            std::iter::once(start).chain(iter.take_while(|e| !matches!(e, PathEl::MoveTo(_))));
        kurbo::flatten(contour, 0.25, |el| {
            let point = match el {
                PathEl::LineTo(p) => Vec2::new(p.x as f32, p.y as f32),
                PathEl::ClosePath => first,
                _ => return,
            };
            let delta = point - previous;
            let length = delta.length();
            if length > 0.0001 && track.segments.len() < 131072 {
                track.segments.push(Segment {
                    start: track.length,
                    point: previous,
                    direction: delta / length,
                });
                track.length += length;
            }
            previous = point;
        });
        (track.length > 0.).then_some(track)
    }

    // Extrapolate along endpoint tangents so overflow remains visible and editable.
    fn sample(&self, distance: f32, reverse: bool) -> (Vec2, Vec2) {
        let at = if reverse {
            self.length - distance
        } else {
            distance
        };
        let i = self
            .segments
            .partition_point(|s| s.start <= at)
            .saturating_sub(1);
        let s = &self.segments[i];
        (
            s.point + s.direction * (at - s.start),
            if reverse { -s.direction } else { s.direction },
        )
    }
}

struct Pen {
    path: PathBuilder,
    scale: f32,
    origin: Vec2,
    tangent: Vec2,
}

impl Pen {
    fn map(&self, x: f32, y: f32) -> Vec2 {
        self.origin + self.tangent.rotate(Vec2::new(x, -y) * self.scale)
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.map(x, y);
        self.path.move_to(p.x, p.y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.map(x, y);
        self.path.line_to(p.x, p.y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        let c = self.map(a, b);
        let p = self.map(x, y);
        self.path.quad_to(c.x, c.y, p.x, p.y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let first = self.map(a, b);
        let second = self.map(c, d);
        let p = self.map(x, y);
        self.path
            .cubic_to(first.x, first.y, second.x, second.y, p.x, p.y);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

struct Cluster {
    start: usize,
    end: usize,
    whitespace: bool,
    width: f32,
    glyphs: Vec<(GlyphId, Vec2)>,
}

struct Line {
    clusters: Vec<Cluster>,
    advance: f32,
    start: usize,
    y: f32,
    rtl: bool,
}

fn wrap(clusters: &[Cluster], limit: f32, spacing: f32) -> usize {
    let mut width = 0.;
    let mut word = 0;
    for (i, c) in clusters.iter().enumerate() {
        if i > 0 {
            width += spacing;
        }
        width += c.width;
        if i > 0 && width > limit && !c.whitespace {
            return if word > 0 { word } else { i };
        }
        if c.whitespace {
            word = i + 1;
        }
    }
    clusters.len()
}

impl TextData {
    pub fn valid(&self) -> bool {
        self.text.chars().count() <= 4096
            && self.style.valid()
            && (1.0..=2048.).contains(&self.font_size)
            && (0.5..=5.).contains(&self.line_height)
            && (-20.0..=100.).contains(&self.letter_spacing)
            && (-2048.0..=2048.).contains(&self.baseline_shift)
            && (0.0..=2048.).contains(&self.paragraph_spacing)
            && (-16384.0..=16384.).contains(&self.path_offset)
            && self.box_width.is_none_or(|w| (1.0..=16384.).contains(&w))
            && self.baseline.as_ref().is_none_or(PathData::valid)
            && self
                .system_font
                .as_ref()
                .is_none_or(|name| (1..=256).contains(&name.len()))
    }

    pub fn missing_font(&self) -> bool {
        self.system_font
            .as_deref()
            .is_some_and(|name| fonts::resolve(name).is_none())
    }

    pub fn drawing(&self) -> Drawing {
        self.layout().drawing
    }

    pub fn layout(&self) -> TextLayout {
        let data = self.system_font.as_deref().and_then(fonts::resolve);
        let (bytes, index) = if let Some(face) = &data {
            (face.bytes.as_ref(), face.index)
        } else {
            let bytes = match self.font {
                Font::Ubuntu => epaint_default_fonts::UBUNTU_LIGHT,
                Font::Hack => epaint_default_fonts::HACK_REGULAR,
            };
            (bytes, 0)
        };
        let face = Face::parse(bytes, index).expect("validated typeface");
        let font = FontRef::from_index(bytes, index).expect("validated typeface");
        let scale = self.font_size.clamp(1., 2048.) / face.units_per_em() as f32;
        let track = self.baseline.as_ref().and_then(Track::new);
        let lines = self.lines(font, scale, track.is_some());
        let width = track
            .as_ref()
            .map(|t| t.length)
            .or(self.box_width)
            .unwrap_or_else(|| lines.iter().fold(1_f32, |w, l| w.max(l.advance)));
        let ascent = face.ascender() as f32 * scale;
        let descent = -(face.descender() as f32) * scale;
        let height = ascent + descent + lines.last().unwrap().y;
        let mut pen = Pen {
            path: PathBuilder::new(),
            scale,
            origin: Vec2::ZERO,
            tangent: Vec2::X,
        };
        let mut carets = Vec::new();
        for (line, run) in lines.into_iter().enumerate() {
            let mut x = (width - run.advance)
                * match self.alignment {
                    Alignment::Left => 0.,
                    Alignment::Center => 0.5,
                    Alignment::Right => 1.,
                };
            let sample = |x: f32| {
                let (p, t) = track.as_ref().map_or((Vec2::new(x, ascent), Vec2::X), |t| {
                    t.sample(x + self.path_offset, self.reverse_path)
                });
                (p + t.perp() * (run.y - self.baseline_shift), t)
            };
            let mut caret = |index, x| {
                let (point, tangent) = sample(x);
                carets.push(Caret {
                    index,
                    line,
                    top: point - tangent.perp() * ascent,
                    bottom: point + tangent.perp() * descent,
                });
            };
            if run.clusters.is_empty() {
                caret(run.start, x);
            }
            for (i, c) in run.clusters.into_iter().enumerate() {
                if i > 0 {
                    x += self.spacing();
                }
                let (mid, tangent) = sample(x + c.width * 0.5);
                pen.tangent = tangent;
                for (glyph, offset) in c.glyphs {
                    pen.origin = mid + tangent.rotate(offset - Vec2::X * (c.width * 0.5));
                    face.outline_glyph(glyph, &mut pen);
                }
                let count = c.end - c.start;
                for j in usize::from(i > 0)..=count {
                    caret(
                        if run.rtl { c.end - j } else { c.start + j },
                        x + c.width * j as f32 / count as f32,
                    );
                }
                x += c.width;
            }
        }
        let size = self
            .baseline
            .as_ref()
            .filter(|_| track.is_some())
            .map_or(Vec2::new(width, height), |b| b.size);
        TextLayout {
            drawing: Drawing::new(
                pen.path.finish(),
                size.x,
                size.y,
                self.color,
                self.style.clone(),
            ),
            carets,
        }
    }

    fn spacing(&self) -> f32 {
        self.letter_spacing.clamp(-self.font_size * 0.5, 512.)
    }

    fn lines(&self, font: FontRef<'_>, scale: f32, on_path: bool) -> Vec<Line> {
        let data = ShaperData::new(&font);
        let shaper = data.shaper(&font).build();
        let features = [Feature::new(Tag::new(b"kern"), 0, ..)];
        let leading = self.font_size * self.line_height;
        let mut lines = Vec::new();
        let mut start = 0;
        let mut y = 0.;
        for paragraph in self.text.split('\n') {
            let mut input = UnicodeBuffer::new();
            input.push_str(paragraph);
            input.guess_segment_properties();
            let options = if self.kerning {
                ShapeOptions::new()
            } else {
                ShapeOptions::new().features(&features)
            };
            let glyphs = shaper.shape(input, options);
            let mut indices = vec![0; paragraph.len() + 1];
            for (i, (byte, _)) in paragraph.char_indices().enumerate() {
                indices[byte] = i;
            }
            let mut clusters: Vec<Cluster> = Vec::new();
            for (info, pos) in glyphs.glyph_infos().iter().zip(glyphs.glyph_positions()) {
                let byte = info.cluster as usize;
                let index = start + indices[byte];
                if clusters.last().is_none_or(|c| c.start != index) {
                    clusters.push(Cluster {
                        start: index,
                        end: 0,
                        whitespace: paragraph[byte..].starts_with(char::is_whitespace),
                        width: 0.,
                        glyphs: Vec::new(),
                    });
                }
                let c = clusters.last_mut().unwrap();
                c.glyphs.push((
                    GlyphId(info.glyph_id as u16),
                    Vec2::new(
                        c.width + pos.x_offset as f32 * scale,
                        -(pos.y_offset as f32) * scale,
                    ),
                ));
                c.width += pos.x_advance as f32 * scale;
            }
            let rtl = clusters.len() > 1 && clusters[0].start > clusters[1].start;
            if rtl {
                clusters.reverse();
            }
            let end = start + paragraph.chars().count();
            let mut next = end;
            for c in clusters.iter_mut().rev() {
                c.end = next;
                next = c.start;
            }
            let mut remaining = clusters.into_iter();
            loop {
                let n = if on_path {
                    remaining.len()
                } else {
                    wrap(
                        remaining.as_slice(),
                        self.box_width.unwrap_or(f32::INFINITY),
                        self.spacing(),
                    )
                };
                let mut row: Vec<_> = remaining.by_ref().take(n).collect();
                let start = row.first().map_or(start, |c| c.start);
                // Keep the trailing space selectable, but align visible ink at a soft break.
                let visible = if remaining.len() > 0 {
                    row.iter().rposition(|c| !c.whitespace).map_or(n, |i| i + 1)
                } else {
                    n
                };
                let advance = row[..visible].iter().map(|c| c.width).sum::<f32>()
                    + self.spacing() * visible.saturating_sub(1) as f32;
                if rtl {
                    row.reverse();
                }
                lines.push(Line {
                    clusters: row,
                    advance,
                    start,
                    y,
                    rtl,
                });
                y += leading;
                if remaining.len() == 0 {
                    break;
                }
            }
            start = end + 1;
            y += self.paragraph_spacing;
        }
        lines
    }
}
