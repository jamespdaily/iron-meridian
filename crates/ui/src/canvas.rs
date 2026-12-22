//! Turns shapes, pictures and text into triangles with smooth edges.

use crate::art::{Art, Slot};
use crate::color::Color;
use bytemuck::{Pod, Zeroable};
use glam::{Affine2, Vec2, vec2};
use std::ops::Range;

/// One corner, as the UI shader reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    /// Pixels from the top left.
    pub position: [f32; 2],
    /// Where to look in the picture or letter sheet.
    pub uv: [f32; 2],
    /// Linear and multiplied by its opacity.
    pub color: [f32; 4],
    /// 0 for a plain colour, 1 for a picture, 2 for a letter.
    pub kind: f32,
}

/// Triangles that share a clipping rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    /// Left, top, right and bottom, pixels.
    pub clip: [f32; 4],
    pub indices: Range<u32>,
}

/// What a shape is filled with.
#[derive(Clone, Copy, Debug)]
pub enum Brush {
    Solid(Color),
    /// From the top colour to the bottom one.
    Fade(Color, Color),
    /// A picture stretched over the rectangle from the first corner to the second.
    Picture(Slot, Vec2, Vec2),
}

impl From<Color> for Brush {
    fn from(c: Color) -> Brush {
        Brush::Solid(c)
    }
}

/// Everything the UI draws in a frame, back to front. Positions given to it go
/// through `transform`, so callers work in whatever units they like.
#[derive(Debug, Default)]
pub struct Canvas {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub batches: Vec<Batch>,
    pub transform: Affine2,
    pub opacity: f32,
    clips: Vec<[f32; 4]>,
}

impl Canvas {
    /// Wipes it for a frame `size` pixels large.
    pub fn begin(&mut self, size: Vec2) {
        self.vertices.clear();
        self.indices.clear();
        self.batches.clear();
        self.transform = Affine2::IDENTITY;
        self.opacity = 1.0;
        self.clips = vec![[0.0, 0.0, size.x, size.y]];
    }

    /// Hides what is drawn outside the rectangle from `min` to `max`, until [`Canvas::unclip`].
    pub fn clip(&mut self, min: Vec2, max: Vec2) {
        let corners = [min, vec2(max.x, min.y), max, vec2(min.x, max.y)].map(|p| self.transform.transform_point2(p));
        let lo = corners.into_iter().fold(Vec2::INFINITY, Vec2::min);
        let hi = corners.into_iter().fold(Vec2::NEG_INFINITY, Vec2::max);
        let [l, t, r, b] = *self.clips.last().expect("begin was called");
        let (l, t) = (l.max(lo.x), t.max(lo.y));
        self.clips.push([l, t, r.min(hi.x).max(l), b.min(hi.y).max(t)]);
    }

    pub fn unclip(&mut self) {
        self.clips.pop();
    }

    /// The clipping rectangle in force, pixels.
    pub fn clipped_to(&self) -> [f32; 4] {
        *self.clips.last().expect("begin was called")
    }

    /// Fills a shape that can be seen whole from its middle, as any convex one can.
    pub fn fill(&mut self, points: &[Vec2], brush: impl Into<Brush>) {
        self.fill_soft(points, brush, 1.0);
    }

    /// Fills a shape whose edge fades out over `blur` pixels.
    pub fn fill_soft(&mut self, points: &[Vec2], brush: impl Into<Brush>, blur: f32) {
        if points.len() < 3 {
            return;
        }
        let brush = brush.into();
        let (top, bottom) = points.iter().fold((f32::MAX, f32::MIN), |(t, b), p| (t.min(p.y), b.max(p.y)));
        let look = |p: Vec2| match brush {
            Brush::Solid(c) => ([0.0; 2], c, 0.0),
            Brush::Fade(a, b) => ([0.0; 2], a.mix(b, (p.y - top) / (bottom - top).max(1e-6)), 0.0),
            Brush::Picture(slot, min, max) => (slot.at((p - min) / (max - min)), Color([1.0; 4]), 1.0),
        };
        let screen: Vec<Vec2> = points.iter().map(|p| self.transform.transform_point2(*p)).collect();
        let (inner, outer) = (offset(&screen, -blur / 2.0), offset(&screen, blur / 2.0));
        let middle = points.iter().sum::<Vec2>() / points.len() as f32;
        let first = self.vertices.len() as u32;
        let (uv, color, kind) = look(middle);
        self.vertex(self.transform.transform_point2(middle), uv, color, kind);
        for i in 0..points.len() {
            let (uv, color, kind) = look(points[i]);
            self.vertex(inner[i], uv, color, kind);
            self.vertex(outer[i], uv, Color::default(), kind);
        }
        let n = points.len() as u32;
        for i in 0..n {
            let (a, b) = (first + 1 + 2 * i, first + 1 + 2 * ((i + 1) % n));
            self.triangles(&[first, a, b, a, a + 1, b, b, a + 1, b + 1]);
        }
    }

    /// Fills a small upright rectangle to whole pixels, so its edges are sharp
    /// without softening: for the many tiny things over a battle.
    pub fn block(&mut self, min: Vec2, max: Vec2, color: Color) {
        let min = self.transform.transform_point2(min).round();
        let max = self.transform.transform_point2(max).round().max(min + 1.0);
        let first = self.vertices.len() as u32;
        for p in [min, vec2(max.x, min.y), max, vec2(min.x, max.y)] {
            self.vertex(p, [0.0; 2], color, 0.0);
        }
        self.triangles(&[first, first + 1, first + 2, first, first + 2, first + 3]);
    }

    /// Draws a line `width` units wide through `points`, back to the first if `closed`.
    pub fn stroke(&mut self, points: &[Vec2], closed: bool, width: f32, color: Color) {
        if points.len() < 2 {
            return;
        }
        let screen: Vec<Vec2> = points.iter().map(|p| self.transform.transform_point2(*p)).collect();
        // Thinner than a pixel is drawn a pixel wide and fainter.
        let wide = width * self.transform.matrix2.determinant().abs().sqrt();
        let (half, color) = (wide.max(1.0) / 2.0, color.fade(wide.min(1.0)));
        let edges = [(-half - 0.5, false), (-half + 0.5, true), (half - 0.5, true), (half + 0.5, false)];
        let sides = edges.map(|(by, _)| shifted(&screen, closed, by));
        let first = self.vertices.len() as u32;
        for i in 0..screen.len() {
            for (side, (_, solid)) in sides.iter().zip(edges) {
                self.vertex(side[i], [0.0; 2], if solid { color } else { Color::default() }, 0.0);
            }
        }
        let n = screen.len() as u32;
        for i in 0..if closed { n } else { n - 1 } {
            let (a, b) = (first + 4 * i, first + 4 * ((i + 1) % n));
            for s in 0..3 {
                self.triangles(&[a + s, a + s + 1, b + s, b + s, a + s + 1, b + s + 1]);
            }
        }
    }

    /// Writes one line of text with the top left of its line at `at`, `line` units high.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, art: &Art, font: &str, size: f32, line: f32, at: Vec2, text: &str, color: Color) {
        let Some(font) = art.font(font) else { return };
        let mut pen = at + vec2(0.0, font.baseline(size, line));
        for c in text.chars() {
            let Some(g) = font.glyph(c) else { continue };
            if let Some(cell) = &g.cell {
                let (min, max) = (pen + cell.min * size, pen + cell.max * size);
                let first = self.vertices.len() as u32;
                let [l, t, r, b] = cell.uv;
                for (p, uv) in
                    [(min, [l, t]), (vec2(max.x, min.y), [r, t]), (max, [r, b]), (vec2(min.x, max.y), [l, b])]
                {
                    self.vertex(self.transform.transform_point2(p), uv, color, 2.0);
                }
                self.triangles(&[first, first + 1, first + 2, first, first + 2, first + 3]);
            }
            pen.x += g.advance * size;
        }
    }

    fn vertex(&mut self, position: Vec2, uv: [f32; 2], color: Color, kind: f32) {
        self.vertices.push(Vertex { position: position.into(), uv, color: color.fade(self.opacity).0, kind });
    }

    fn triangles(&mut self, corners: &[u32]) {
        let clip = self.clipped_to();
        let start = self.indices.len() as u32;
        self.indices.extend_from_slice(corners);
        let end = self.indices.len() as u32;
        match self.batches.last_mut() {
            Some(b) if b.clip == clip => b.indices.end = end,
            _ => self.batches.push(Batch { clip, indices: start..end }),
        }
    }
}

/// Twice the area a shape covers, negative if it goes round the other way.
pub fn area(points: &[Vec2]) -> f32 {
    (0..points.len()).map(|i| points[i].perp_dot(points[(i + 1) % points.len()])).sum()
}

/// The shape grown by `by` all round, or shrunk if negative.
pub fn offset(points: &[Vec2], by: f32) -> Vec<Vec2> {
    shifted(points, true, if area(points) < 0.0 { -by } else { by })
}

/// Each point moved `by` to the right of the way the line runs there (y points down).
fn shifted(points: &[Vec2], closed: bool, by: f32) -> Vec<Vec2> {
    let n = points.len();
    let normal = |a: Vec2, b: Vec2| -(b - a).normalize_or_zero().perp();
    (0..n)
        .map(|i| {
            let before = (i > 0 || closed).then(|| normal(points[(i + n - 1) % n], points[i]));
            let after = (i + 1 < n || closed).then(|| normal(points[i], points[(i + 1) % n]));
            let (a, b) = (before.or(after).unwrap_or_default(), after.or(before).unwrap_or_default());
            let middle = a + b;
            // Sharp corners would shoot off to infinity; cut them at twice the width.
            let reach = 2.0 * middle.length_squared().max(1.0).recip();
            points[i] + middle * by * reach
        })
        .collect()
}

/// Cuts a line into dashes `on` long with gaps of `off`, starting `from` into the pattern.
pub fn dashes(points: &[Vec2], on: f32, off: f32, from: f32) -> Vec<[Vec2; 2]> {
    let (mut out, mut run) = (Vec::new(), from);
    for pair in points.windows(2) {
        let length = pair[0].distance(pair[1]);
        let at = |d: f32| pair[0].lerp(pair[1], d / length.max(1e-6));
        let mut d = 0.0;
        while d < length {
            let phase = (run + d).rem_euclid(on + off);
            let step = if phase < on { on - phase } else { on + off - phase }.max(1e-3);
            let end = (d + step).min(length);
            if phase < on {
                out.push([at(d), at(end)]);
            }
            d = end;
        }
        run += length;
    }
    out
}

/// A shape with `sides` equal sides and corners `radius` from its middle, a flat side on top.
pub fn regular(middle: Vec2, radius: f32, sides: u32) -> Vec<Vec2> {
    let corner = |i: u32| (i as f32 + 0.5) / sides as f32 * std::f32::consts::TAU;
    (0..sides).map(|i| middle + radius * vec2(corner(i).sin(), -corner(i).cos())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [Vec2; 4] = [vec2(10.0, 10.0), vec2(20.0, 10.0), vec2(20.0, 20.0), vec2(10.0, 20.0)];

    #[test]
    fn growing_works_whichever_way_a_shape_is_drawn() {
        let mut turned = SQUARE;
        turned.reverse();
        for shape in [SQUARE, turned] {
            let grown = offset(&shape, 2.0);
            assert!((area(&grown).abs() / 2.0 - 14.0 * 14.0).abs() < 1e-3, "{grown:?}");
        }
    }

    #[test]
    fn a_new_clip_starts_a_new_batch_and_never_reaches_past_the_old_one() {
        let mut c = Canvas::default();
        c.begin(vec2(100.0, 50.0));
        let white = Color([1.0; 4]);
        c.fill(&SQUARE, white);
        c.fill(&SQUARE, white);
        c.clip(vec2(40.0, 40.0), vec2(80.0, 80.0));
        c.fill(&SQUARE, white);
        c.unclip();
        c.fill(&SQUARE, white);
        let clips: Vec<_> = c.batches.iter().map(|b| b.clip).collect();
        let whole = [0.0, 0.0, 100.0, 50.0];
        assert_eq!(clips, [whole, [40.0, 40.0, 80.0, 50.0], whole]);
        assert_eq!(c.batches.last().unwrap().indices.end as usize, c.indices.len());
        assert!(c.indices.iter().all(|i| (*i as usize) < c.vertices.len()));
    }

    #[test]
    fn dashes_carry_on_round_corners() {
        let cut = dashes(&[Vec2::ZERO, vec2(15.0, 0.0), vec2(15.0, 15.0)], 10.0, 10.0, 0.0);
        let should = [[Vec2::ZERO, vec2(10.0, 0.0)], [vec2(15.0, 5.0), vec2(15.0, 15.0)]];
        assert_eq!(cut.len(), should.len());
        for (a, b) in cut.iter().flatten().zip(should.iter().flatten()) {
            assert!(a.distance(*b) < 1e-3, "{cut:?}");
        }
    }

    #[test]
    fn a_regular_shape_is_flat_on_top() {
        let nut = regular(Vec2::ZERO, 10.0, 8);
        let top = nut.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        assert_eq!(nut.iter().filter(|p| (p.y - top).abs() < 1e-3).count(), 2);
    }
}
