//! What a skin's `.ron` file holds: named styles, screens and tooltips.

use crate::canvas::regular;
use crate::color::Color;
use anyhow::{Context, Result};
use glam::{Vec2, vec2};
use serde::Deserialize;
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sheet {
    pub styles: HashMap<String, Style>,
    pub screens: HashMap<String, Node>,
    /// Shown while the pointer rests on something with this `tip`.
    pub tips: HashMap<String, Node>,
}

impl Sheet {
    pub fn parse(text: &str) -> Result<Sheet> {
        use ron::extensions::Extensions;
        let options = ron::Options::default().with_default_extension(Extensions::IMPLICIT_SOME);
        options.from_str(text).context("reading a UI sheet")
    }
}

/// Something on a screen. Text in `{braces}` anywhere below is a name in the view.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Node {
    /// Names of styles, laid one over the other in order.
    pub class: String,
    /// Laid over those.
    pub style: Style,
    pub text: String,
    /// The picture to fill it with.
    pub image: String,
    /// Only there while this is on. `!name` for while it is off.
    pub when: Option<String>,
    /// One copy for each item in this list, whose values it then sees.
    /// Items with an `id` keep their place on screen when the list changes.
    pub each: Option<String>,
    /// What a click asks the game for, with the nearest `id`.
    pub act: Option<String>,
    /// While this is on it looks disabled and a click is refused.
    pub off: Option<String>,
    /// The tooltip, which may have more in it.
    pub tip: Option<String>,
    /// Drawn by the game, which is given `arg`.
    pub paint: Option<String>,
    pub arg: String,
    pub children: Vec<Node>,
}

/// A length: units, or a share of what it is in, like `"50%"`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(try_from = "RawLen")]
pub enum Len {
    Units(f32),
    Share(f32),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawLen {
    Units(f32),
    Text(String),
}

impl TryFrom<RawLen> for Len {
    type Error = String;

    fn try_from(raw: RawLen) -> Result<Len, String> {
        match raw {
            RawLen::Units(v) => Ok(Len::Units(v)),
            RawLen::Text(t) => {
                let share = t.strip_suffix('%').and_then(|n| n.parse::<f32>().ok());
                share.map(|v| Len::Share(v / 100.0)).ok_or_else(|| format!("{t:?} is not a length like 20 or \"50%\""))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
    /// Only along the line: as far apart as they go.
    Between,
}

/// Which way children run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Run {
    Down,
    Across,
    /// Right to left.
    Back,
}

/// The outline that is filled, stroked and clicked.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum Shape {
    Box,
    /// Corners cut off by this much.
    Cut(f32),
    /// Corners rounded to this radius.
    Round(f32),
    /// Sides leaning in by this much at the bottom left and top right.
    Slant(f32),
    /// Narrower at the bottom by this much each side.
    Taper(f32),
    /// Eight equal sides.
    Nut,
    /// A top that curves up by this much.
    Arch(f32),
    /// Corners as shares of its width and height.
    Poly(Vec<(f32, f32)>),
}

/// How a picture fits what it fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Fit {
    Stretch,
    /// All of it, standing on the bottom.
    Whole,
    /// Fills it, cut off evenly where it doesn't fit.
    Cover,
    /// The same, but keeps its left edge.
    CoverLeft,
}

macro_rules! style {
    ($($(#[$doc:meta])* $name:ident: $ty:ty,)*) => {
        /// How something looks. What is left out comes from the style under it.
        #[derive(Clone, Debug, Default, PartialEq, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct Style {
            $($(#[$doc])* pub $name: Option<$ty>,)*
        }

        impl Style {
            /// Lays `over` on top.
            pub fn lay(&mut self, over: &Style) {
                $(if over.$name.is_some() {
                    self.$name.clone_from(&over.$name);
                })*
            }
        }
    };
}

style! {
    width: Len,
    height: Len,
    max_width: Len,
    /// Space inside: top, right, bottom, left.
    pad: (f32, f32, f32, f32),
    /// Space outside: top, right, bottom, left.
    margin: (f32, f32, f32, f32),
    gap: f32,
    run: Run,
    /// Where children go along the way they run.
    justify: Align,
    /// Where children go across it.
    align: Align,
    /// Its own place across, whatever the parent says.
    place: Align,
    /// Share of the spare room it takes.
    grow: f32,
    /// Distances from the parent's edges. Any of these takes it out of the line.
    left: Len,
    top: Len,
    right: Len,
    bottom: Len,

    fill: Color,
    /// The fill at the bottom, if it fades from one to the other.
    fade: Color,
    shape: Shape,
    /// An edge around the outside: how wide, and its colour.
    edge: (f32, Color),
    /// How far down it falls, how soft it is, and its colour.
    shadow: (f32, f32, Color),
    fit: Fit,
    /// Degrees clockwise, with everything in it.
    turn: f32,
    opacity: f32,
    /// Hides what reaches outside it.
    clip: bool,
    /// Lets the pointer through to what is behind, though it is filled.
    ghost: bool,

    font: String,
    size: f32,
    /// How high a line of text is.
    line: f32,
    color: Color,
    text_align: Align,

    /// Where it comes from as it appears, and goes to as it disappears.
    enter: (f32, f32),
    /// Where it goes to instead.
    leave: (f32, f32),
    /// Slides to a new place or size instead of jumping.
    glide: bool,
    /// How it moves under the pointer.
    lift: (f32, f32),
    /// The fill under the pointer.
    hot_fill: Color,
    hot_color: Color,
}

impl Style {
    /// The outline of something `size` large, from its top left corner.
    pub fn outline(&self, size: Vec2) -> Vec<Vec2> {
        let Vec2 { x: w, y: h } = size;
        let corner = |middle: Vec2, r: Vec2, from: f32, steps: u32, out: &mut Vec<Vec2>| {
            for i in 0..=steps {
                let a = from + FRAC_PI_2 * i as f32 / steps as f32;
                out.push(middle + r * vec2(a.cos(), a.sin()));
            }
        };
        let mut out = match self.shape.as_ref().unwrap_or(&Shape::Box) {
            Shape::Box => vec![Vec2::ZERO, vec2(w, 0.0), size, vec2(0.0, h)],
            &Shape::Cut(c) => [(c, 0.0), (w - c, 0.0), (w, c), (w, h - c), (w - c, h), (c, h), (0.0, h - c), (0.0, c)]
                .map(Vec2::from)
                .to_vec(),
            &Shape::Slant(s) => vec![vec2(s, 0.0), vec2(w, 0.0), vec2(w - s, h), vec2(0.0, h)],
            &Shape::Taper(s) => vec![Vec2::ZERO, vec2(w, 0.0), vec2(w - s, h), vec2(s, h)],
            Shape::Nut => regular(size / 2.0, size.min_element() / 2.0 / (PI / 8.0).cos(), 8),
            Shape::Round(r) => {
                let r = r.min(size.min_element() / 2.0);
                let steps = (r.sqrt() as u32 + 2).min(24);
                let mut out = Vec::new();
                for (i, m) in [vec2(w - r, h - r), vec2(r, h - r), vec2(r, r), vec2(w - r, r)].into_iter().enumerate() {
                    corner(m, Vec2::splat(r), FRAC_PI_2 * i as f32, steps, &mut out);
                }
                out
            }
            &Shape::Arch(rise) => {
                let mut out = vec![size, vec2(0.0, h)];
                corner(vec2(w / 2.0, rise), vec2(w / 2.0, rise), PI, 16, &mut out);
                corner(vec2(w / 2.0, rise), vec2(w / 2.0, rise), PI + FRAC_PI_2, 16, &mut out);
                out
            }
            Shape::Poly(points) => points.iter().map(|p| Vec2::from(*p) * size).collect(),
        };
        // Arcs meet in the same point, and an edge with no length has no
        // direction to be softened or outlined in.
        out.dedup_by(|a, b| a.distance(*b) < 1e-3);
        if out.len() > 1 && out[0].distance(out[out.len() - 1]) < 1e-3 {
            out.pop();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::area;

    #[test]
    fn a_sheet_reads_back_and_later_styles_win() {
        let text = r##"(
            styles: {
                "card": (width: 196, height: "50%", fill: "#ffffff", shape: Cut(12)),
                "hot": (fill: "#000000", run: Back),
            },
            screens: { "hud": (class: "card hot", when: "!over", children: [(text: "{fuel}")]) },
        )"##;
        let s = Sheet::parse(text).unwrap();
        let mut style = s.styles["card"].clone();
        style.lay(&s.styles["hot"]);
        assert_eq!((style.width, style.height), (Some(Len::Units(196.0)), Some(Len::Share(0.5))));
        assert_eq!((style.fill, style.run), (Some(Color::hex(0)), Some(Run::Back)));
        assert_eq!(s.screens["hud"].children[0].text, "{fuel}");
        assert!(Sheet::parse("(styles: {\"a\": (widht: 3)})").is_err(), "a misspelt field is an error");
        assert!(Sheet::parse("(styles: {\"a\": (width: \"wide\")})").is_err());
    }

    #[test]
    fn a_circle_is_round_where_its_quarters_meet() {
        let style = Style { shape: Some(Shape::Round(28.0)), ..Style::default() };
        let out = crate::canvas::offset(&style.outline(vec2(56.0, 56.0)), 4.0);
        for p in &out {
            let reach = p.distance(vec2(28.0, 28.0));
            assert!((reach - 32.0).abs() < 0.3, "{p} is {reach} from the middle");
        }
    }

    #[test]
    fn every_shape_stays_in_its_box() {
        let size = vec2(200.0, 100.0);
        let shapes = [
            (Shape::Box, 1.0),
            (Shape::Cut(20.0), 0.96),
            (Shape::Round(500.0), 0.89),
            (Shape::Slant(40.0), 0.8),
            (Shape::Taper(20.0), 0.9),
            (Shape::Arch(30.0), 0.93),
            (Shape::Poly(vec![(0.0, 0.0), (1.0, 0.0), (0.5, 1.0)]), 0.5),
            (Shape::Nut, 0.41),
        ];
        for (shape, covers) in shapes {
            let points = Style { shape: Some(shape.clone()), ..Style::default() }.outline(size);
            for p in &points {
                assert!(p.cmpge(Vec2::splat(-0.01)).all() && p.cmple(size + 0.01).all(), "{shape:?}: {p}");
            }
            let share = area(&points).abs() / 2.0 / (size.x * size.y);
            assert!((share - covers).abs() < 0.02, "{shape:?} covers {share}");
        }
    }
}
