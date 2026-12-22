//! Letters as distance fields: each texel says how far it is from the
//! letter's edge, so one small sheet draws crisp text at any size.

use anyhow::{Context, Result};
use glam::{Vec2, vec2};
use std::ops::Range;
use ttf_parser::{Face, OutlineBuilder};

/// Texels per em in the sheet.
const EM: f32 = 64.0;
/// How far from the edge the field reaches either way, texels. Matches the UI shader.
pub const SPREAD: f32 = 6.0;
/// What a letter is looked up by: plain ASCII, and two marks of punctuation.
const EXTRA: [char; 2] = ['\u{2019}', '\u{2013}'];

pub struct Glyph {
    /// How far it moves the pen, ems.
    pub advance: f32,
    /// None for a space.
    pub cell: Option<Cell>,
}

/// Where a letter is drawn and where it is in the sheet.
pub struct Cell {
    /// Corners from the pen, ems, y down.
    pub min: Vec2,
    pub max: Vec2,
    /// Left, top, right, bottom in the sheet, 0 to 1.
    pub uv: [f32; 4],
}

pub struct Font {
    glyphs: Vec<Option<Glyph>>,
    ascent: f32,
    descent: f32,
}

/// A letter's field before it has a place in the sheet.
pub struct Field {
    pub size: (u32, u32),
    pub texels: Vec<u8>,
    glyph: usize,
}

impl Font {
    /// Reads a font and works out the field of every letter in it.
    pub fn parse(data: &[u8]) -> Result<(Font, Vec<Field>)> {
        let face = Face::parse(data, 0).context("not a font")?;
        let scale = 1.0 / face.units_per_em() as f32;
        let mut font = Font {
            glyphs: Vec::new(),
            ascent: face.ascender() as f32 * scale,
            descent: -face.descender() as f32 * scale,
        };
        let mut fields = Vec::new();
        for c in (' '..='~').chain(EXTRA) {
            let glyph = face.glyph_index(c).map(|id| {
                let mut outline = Outline { scale: scale * EM, ..Outline::default() };
                face.outline_glyph(id, &mut outline);
                let cell = (!outline.lines.is_empty()).then(|| {
                    let (min, size, texels) = outline.field();
                    fields.push(Field { size, texels, glyph: font.glyphs.len() });
                    let span = vec2(size.0 as f32, size.1 as f32);
                    Cell { min: min / EM, max: (min + span) / EM, uv: [0.0; 4] }
                });
                Glyph { advance: face.glyph_hor_advance(id).unwrap_or(0) as f32 * scale, cell }
            });
            font.glyphs.push(glyph);
        }
        Ok((font, fields))
    }

    /// Records where in the sheet a field went.
    pub fn place(&mut self, field: &Field, uv: [f32; 4]) {
        if let Some(cell) = self.glyphs[field.glyph].as_mut().and_then(|g| g.cell.as_mut()) {
            cell.uv = uv;
        }
    }

    pub fn glyph(&self, c: char) -> Option<&Glyph> {
        let i = match EXTRA.iter().position(|e| *e == c) {
            Some(i) => 95 + i,
            None => (c as usize).checked_sub(32).filter(|i| *i < 95)?,
        };
        self.glyphs[i].as_ref()
    }

    /// From the top of a line `line` units high down to where letters stand.
    pub fn baseline(&self, size: f32, line: f32) -> f32 {
        (line - (self.ascent + self.descent) * size) / 2.0 + self.ascent * size
    }

    pub fn width(&self, text: &str, size: f32) -> f32 {
        text.chars().filter_map(|c| self.glyph(c)).map(|g| g.advance * size).sum()
    }

    /// Breaks `text` between words into lines at most `limit` units wide, and
    /// wherever it breaks itself. A word too long for a line gets its own.
    pub fn wrap(&self, text: &str, size: f32, limit: f32) -> Vec<Range<usize>> {
        let mut lines = Vec::new();
        let mut start = 0;
        for paragraph in text.split('\n') {
            let end = start + paragraph.len();
            let (mut from, mut to) = (start, start);
            for word in paragraph.split(' ') {
                let next = to + word.len() + usize::from(to > start);
                if to > from && self.width(&text[from..next], size) > limit {
                    lines.push(from..to);
                    from = to + 1;
                }
                to = next;
            }
            lines.push(from.min(end)..end);
            start = end + 1;
        }
        lines
    }
}

/// A letter's edge as straight lines, in texels with y down.
#[derive(Default)]
struct Outline {
    scale: f32,
    lines: Vec<(Vec2, Vec2)>,
    start: Vec2,
    pen: Vec2,
}

impl Outline {
    fn line(&mut self, to: Vec2) {
        if to != self.pen {
            self.lines.push((self.pen, to));
        }
        self.pen = to;
    }

    fn curve(&mut self, at: impl Fn(f32) -> Vec2) {
        const STEPS: u32 = 8;
        for i in 1..=STEPS {
            self.line(at(i as f32 / STEPS as f32));
        }
    }

    fn point(&self, x: f32, y: f32) -> Vec2 {
        vec2(x, -y) * self.scale
    }

    /// Its top left corner, size, and field: 128 on the edge and more inside.
    fn field(&self) -> (Vec2, (u32, u32), Vec<u8>) {
        let ends = || self.lines.iter().flat_map(|(a, b)| [*a, *b]);
        let min = ends().fold(Vec2::INFINITY, Vec2::min).floor() - (SPREAD + 1.0);
        let max = ends().fold(Vec2::NEG_INFINITY, Vec2::max).ceil() + (SPREAD + 1.0);
        let (w, h) = ((max.x - min.x) as usize, (max.y - min.y) as usize);
        let centre = |x: usize, y: usize| min + vec2(x as f32 + 0.5, y as f32 + 0.5);

        // The distance to the nearest line, only as far as the field reaches.
        let mut near = vec![SPREAD * SPREAD; w * h];
        for &(a, b) in &self.lines {
            let lo = (a.min(b) - min - SPREAD).max(Vec2::ZERO);
            let hi = a.max(b) - min + SPREAD;
            for y in lo.y as usize..(hi.y.ceil() as usize).min(h) {
                for x in lo.x as usize..(hi.x.ceil() as usize).min(w) {
                    let p = centre(x, y);
                    let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                    let d = p.distance_squared(a.lerp(b, t));
                    near[y * w + x] = near[y * w + x].min(d);
                }
            }
        }

        // Inside is where the lines to the left wind round a number of times that isn't zero.
        let mut texels = vec![0; w * h];
        for y in 0..h {
            let row = centre(0, y).y;
            let mut crossings: Vec<(f32, i32)> = self
                .lines
                .iter()
                .filter(|(a, b)| (a.y <= row) != (b.y <= row))
                .map(|(a, b)| (a.x + (row - a.y) / (b.y - a.y) * (b.x - a.x), if a.y < b.y { 1 } else { -1 }))
                .collect();
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut passed = crossings.iter().peekable();
            let mut winding = 0;
            for x in 0..w {
                while let Some((_, turn)) = passed.next_if(|(at, _)| *at <= centre(x, y).x) {
                    winding += turn;
                }
                let d = near[y * w + x].sqrt() * if winding != 0 { 1.0 } else { -1.0 };
                texels[y * w + x] = (128.0 + d / SPREAD * 127.0).round() as u8;
            }
        }
        (min, (w as u32, h as u32), texels)
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.point(x, y);
        self.pen = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.line(self.point(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.pen, self.point(x1, y1), self.point(x, y));
        self.curve(|t| a.lerp(b, t).lerp(b.lerp(c, t), t));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c, d) = (self.pen, self.point(x1, y1), self.point(x2, y2), self.point(x, y));
        self.curve(|t| {
            let (p, q, r) = (a.lerp(b, t), b.lerp(c, t), c.lerp(d, t));
            p.lerp(q, t).lerp(q.lerp(r, t), t)
        });
    }

    fn close(&mut self) {
        self.line(self.start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_bright_inside_dark_outside_and_even_in_a_hole() {
        // A square 20 texels across with a hole 8 across, wound the other way.
        let mut o = Outline { scale: 1.0, ..Outline::default() };
        let mut ring = |points: [(f32, f32); 4]| {
            o.move_to(points[0].0, points[0].1);
            points[1..].iter().for_each(|p| o.line_to(p.0, p.1));
            o.close();
        };
        ring([(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]);
        ring([(6.0, 6.0), (6.0, 14.0), (14.0, 14.0), (14.0, 6.0)]);
        let (min, (w, h), texels) = o.field();
        assert_eq!((w, h), (34, 34));
        let at = |x: f32, y: f32| texels[(y - min.y) as usize * w as usize + (x - min.x) as usize];
        assert!(at(3.0, -10.0) > 170, "in the wall");
        assert!(at(10.0, -10.0) < 90, "in the hole");
        assert_eq!(at(-6.5, 6.0), 1, "far outside");
        let edge = (at(0.0, -10.0) as i32 + at(-1.0, -10.0) as i32) / 2;
        assert!((edge - 128).abs() <= 1, "the edge is halfway");
    }
}
