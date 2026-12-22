//! The map in its nut, drawn into the "map" node.

use crate::camera::RtsCamera;
use crate::scene::TerrainView;
use glam::{Vec2, vec2};
use im_sim::{PlayerId, Snapshot, TERRACE_STEP};
use im_ui::{Canvas, Color, regular};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

/// The node's side, units. The rest are measured in it.
const SIDE: f32 = 340.0;
const OUTER: f32 = 166.0;
const INNER: f32 = 136.0;
/// Samples along each side of the map that the contours are traced from.
const GRID: usize = 96;

const SOOT: u32 = 0x17160f;
const SULPHUR: u32 = 0xf2c511;
const NEWSPRINT: u32 = 0xefe6cc;
const OLIVE: u32 = 0x6f7440;
const ENEMY: u32 = 0xd4321a;

/// From the middle to a flat side of the inner nut: also half the map's side.
fn reach() -> f32 {
    INNER * (PI / 8.0).cos()
}

pub struct Minimap {
    /// Lines along the cliffs, in the node's units, cut to the nut.
    contours: Vec<Vec<Vec2>>,
    /// The side of the map, metres.
    size: f32,
}

/// The directions the nut's sides face.
fn sides() -> impl Iterator<Item = Vec2> {
    (0..8).map(|i| Vec2::from_angle(i as f32 / 8.0 * TAU))
}

/// The part of a line inside a nut `reach` from middle to side around the origin.
fn cut(a: Vec2, b: Vec2, reach: f32) -> Option<(Vec2, Vec2)> {
    let (mut from, mut to) = (0.0f32, 1.0f32);
    for side in sides() {
        let (start, along) = (reach - a.dot(side), (b - a).dot(side));
        if along.abs() < 1e-6 {
            if start < 0.0 {
                return None;
            }
        } else if along > 0.0 {
            to = to.min(start / along);
        } else {
            from = from.max(start / along);
        }
    }
    (from < to).then(|| (a.lerp(b, from), a.lerp(b, to)))
}

/// The nearest place inside the nut on the way to its middle.
fn keep_in(p: Vec2, reach: f32) -> Vec2 {
    let furthest = sides().map(|s| p.dot(s)).fold(0.0, f32::max);
    if furthest > reach { p * (reach / furthest) } else { p }
}

/// Lines where `height` over a square crosses `level`, as shares of its side.
fn contour(height: impl Fn(Vec2) -> f32, level: f32) -> Vec<Vec<Vec2>> {
    let spot = |i: usize, j: usize| vec2(i as f32, j as f32) / GRID as f32;
    let over = |i, j| height(spot(i, j)) - level;
    let heights: Vec<f32> = (0..=GRID).flat_map(|j| (0..=GRID).map(move |i| (i, j))).map(|(i, j)| over(i, j)).collect();
    let at = |i: usize, j: usize| heights[j * (GRID + 1) + i];
    // Edges between neighbouring samples: which sample it leaves, and whether it goes down or across.
    type Edge = (usize, usize, bool);
    let crossing = |(i, j, down): Edge| {
        let (i2, j2) = if down { (i, j + 1) } else { (i + 1, j) };
        let (a, b) = (at(i, j), at(i2, j2));
        spot(i, j).lerp(spot(i2, j2), a / (a - b))
    };
    let mut joins: HashMap<Edge, Vec<Edge>> = HashMap::new();
    let mut order = Vec::new();
    for j in 0..GRID {
        for i in 0..GRID {
            let edges: [Edge; 4] = [(i, j, false), (i + 1, j, true), (i, j + 1, false), (i, j, true)];
            let ends = [
                (at(i, j), at(i + 1, j)),
                (at(i + 1, j), at(i + 1, j + 1)),
                (at(i, j + 1), at(i + 1, j + 1)),
                (at(i, j), at(i, j + 1)),
            ];
            let crossed: Vec<Edge> =
                edges.iter().zip(ends).filter(|(_, (a, b))| (*a < 0.0) != (*b < 0.0)).map(|(e, _)| *e).collect();
            for pair in crossed.as_chunks::<2>().0 {
                for (a, b) in [(pair[0], pair[1]), (pair[1], pair[0])] {
                    order.push(a);
                    joins.entry(a).or_default().push(b);
                }
            }
        }
    }
    // Follow each line from an end if it has one.
    order.sort_by_key(|e| joins[e].len());
    let mut lines = Vec::new();
    for start in order {
        let mut line = vec![crossing(start)];
        let mut here = start;
        while let Some(next) = joins.get_mut(&here).and_then(Vec::pop) {
            if let Some(back) = joins.get_mut(&next)
                && let Some(i) = back.iter().position(|e| *e == here)
            {
                back.remove(i);
            }
            line.push(crossing(next));
            here = next;
        }
        // Specks say nothing at this size.
        if line.len() > 8 {
            lines.push(line);
        }
    }
    lines
}

impl Minimap {
    pub fn new(terrain: &TerrainView) -> Minimap {
        let size = terrain.size();
        let height = |p: Vec2| terrain.height_at(p * size);
        let step = TERRACE_STEP.to_f32();
        let mut contours = Vec::new();
        for level in -4..8 {
            // Each shelf is `step` high; its cliff is the last third of that.
            for line in contour(height, (level as f32 + 5.0 / 6.0) * step) {
                let mut kept: Vec<Vec2> = Vec::new();
                for pair in line.windows(2) {
                    let place = |p: Vec2| (p * 2.0 - 1.0) * reach();
                    let Some((a, b)) = cut(place(pair[0]), place(pair[1]), reach()) else { continue };
                    if kept.last().is_none_or(|last| last.distance(a) > 0.01) {
                        contours.push(std::mem::take(&mut kept));
                        kept.push(a);
                    }
                    kept.push(b);
                }
                contours.push(kept);
            }
        }
        contours.retain(|l| l.len() > 1);
        contours.iter_mut().flatten().for_each(|p| *p += SIDE / 2.0);
        Minimap { contours, size }
    }

    /// Where on the map a share of the node is, metres.
    pub fn ground(&self, share: Vec2) -> Vec2 {
        let p = keep_in(share * SIDE - SIDE / 2.0, reach()) / reach();
        (p + 1.0) / 2.0 * self.size
    }

    /// Where a point on the map goes, from the middle of the node.
    fn place(&self, ground: Vec2) -> Vec2 {
        (ground / self.size * 2.0 - 1.0) * reach()
    }

    pub fn draw(&self, canvas: &mut Canvas, cur: &Snapshot, player: PlayerId, camera: &RtsCamera, aspect: f32) {
        let middle = Vec2::splat(SIDE / 2.0);
        let color = |owner: PlayerId| Color::hex(if owner == player { SOOT } else { ENEMY });
        canvas.fill(&regular(middle, OUTER, 8), Color::hex(SOOT));
        canvas.fill(&regular(middle, INNER, 8), Color::hex(NEWSPRINT));
        for line in &self.contours {
            canvas.stroke(line, false, 1.4, Color::hex(OLIVE).fade(0.8));
        }
        let kept = |at: [f32; 3], margin: f32| middle + keep_in(self.place(vec2(at[0], at[2])), reach() - margin);
        for d in &cur.deposits {
            canvas.fill(&regular(kept(d.position, 6.0), 4.0, 4), Color::hex(OLIVE));
        }
        for p in &cur.points {
            let ring = regular(kept(p.position, 13.0), 8.5, 16);
            canvas.stroke(&ring, true, 4.0, p.owner.map_or(Color::hex(OLIVE), color));
        }
        for u in &cur.units {
            let (at, half) = (kept(u.position, 4.0), 1.0 + 0.6 * u.size);
            canvas.block(at - half, at + half, color(u.owner));
        }
        for b in &cur.buildings {
            let (at, half) = (kept(b.centre, 8.0), b.size / 3.2 + 2.0);
            canvas.block(at - half, at + half, color(b.owner));
        }
        // The ground on screen.
        let corner = |x: f32, y: f32| {
            let (origin, dir) = camera.ray(vec2(x, y), aspect);
            let along = (camera.focus_height - origin.y) / dir.y.min(-0.01);
            let ground = origin + dir * along;
            self.place(vec2(ground.x, ground.z))
        };
        let seen = [corner(-1.0, 1.0), corner(1.0, 1.0), corner(1.0, -1.0), corner(-1.0, -1.0)];
        for i in 0..4 {
            if let Some((a, b)) = cut(seen[i], seen[(i + 1) % 4], reach()) {
                canvas.stroke(&[a + middle, b + middle], false, 3.0, Color::hex(SOOT));
            }
        }
        canvas.stroke(&regular(middle, INNER, 8), true, 6.0, Color::hex(SULPHUR));
        for corner in regular(middle, (OUTER + INNER) / 2.0, 8) {
            canvas.fill(&regular(corner, 6.5, 12), Color::hex(OLIVE));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_lands_where_the_map_shows_that_ground() {
        let map = Minimap { contours: Vec::new(), size: 512.0 };
        for ground in [vec2(256.0, 256.0), vec2(40.0, 256.0), vec2(300.0, 440.0)] {
            let share = (map.place(ground) + SIDE / 2.0) / SIDE;
            assert!(map.ground(share).distance(ground) < 0.01, "{ground}");
        }
        // Off the edge of the nut is the ground nearest to it.
        let corner = map.ground(Vec2::ZERO);
        assert!(corner.x > 0.0 && (corner.x - corner.y).abs() < 0.01, "{corner}");
    }

    #[test]
    fn a_round_hill_has_one_closed_line_around_it() {
        let lines = contour(|p| 0.3 - p.distance(Vec2::splat(0.5)), 0.0);
        assert_eq!(lines.len(), 1);
        let line = &lines[0];
        assert!(line[0].distance(line[line.len() - 1]) < 1e-3, "it comes back to where it began");
        assert!(line.iter().all(|p| (p.distance(Vec2::splat(0.5)) - 0.3).abs() < 0.01));
    }

    #[test]
    fn lines_are_cut_at_the_nut() {
        let (a, b) = cut(vec2(-500.0, 0.0), vec2(0.0, 0.0), 100.0).unwrap();
        assert!(a.distance(vec2(-100.0, 0.0)) < 1e-3 && b == Vec2::ZERO);
        assert_eq!(cut(vec2(95.0, 95.0), vec2(200.0, 95.0), 100.0), None, "a corner of the square is outside");
        assert!(keep_in(vec2(300.0, 0.0), 100.0).distance(vec2(100.0, 0.0)) < 1e-3);
    }
}
