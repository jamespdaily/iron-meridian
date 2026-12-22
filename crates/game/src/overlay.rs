//! Marks over the world itself: health, capture rings, rally points and the
//! selection. They are drawn as print, like the rest of the Bloc's screen.

use crate::camera::RtsCamera;
use crate::models;
use crate::scene::{TerrainView, building_floor, ground_arc};
use crate::selection::Selection;
use glam::{Vec2, Vec3, vec2};
use im_sim::{BuildingView, CAPTURE_RADIUS, PlayerId, Snapshot};
use im_ui::{Canvas, Color, dashes, regular};

const SOOT: u32 = 0x17160f;
const SULPHUR: u32 = 0xf2c511;
const NEWSPRINT: u32 = 0xefe6cc;
const ENEMY: u32 = 0xe23a1c;
/// Blocks in a health tally.
const UNIT_BLOCKS: u32 = 5;
const BUILDING_BLOCKS: u32 = 15;
/// How far from the camera a tally is at its full size, metres.
const FULL_SIZE: f32 = 45.0;

pub struct Overlay<'a> {
    pub cur: &'a Snapshot,
    /// The middle of each unit as drawn, in the order of `cur.units`.
    pub centres: &'a [Vec3],
    pub terrain: &'a TerrainView,
    pub camera: &'a RtsCamera,
    pub selection: &'a Selection,
    pub player: PlayerId,
    /// The window, pixels.
    pub size: Vec2,
}

impl Overlay<'_> {
    /// Draws into a canvas of the window's pixels.
    pub fn draw(&self, canvas: &mut Canvas) {
        let unit = (self.size.x / 1920.0).min(self.size.y / 1080.0);
        self.rings(canvas, unit);
        let chosen = |b: &&BuildingView| self.selection.contains(b.entity);
        for b in self.cur.buildings.iter().filter(chosen) {
            self.brackets(canvas, b, unit);
            if !b.kind.produces().is_empty() {
                self.rally(canvas, b, unit);
            }
        }
        self.tallies(canvas, unit);
    }

    fn color(&self, owner: PlayerId, own: u32) -> Color {
        Color::hex(if owner == self.player { own } else { ENEMY })
    }

    fn rings(&self, canvas: &mut Canvas, unit: f32) {
        for p in &self.cur.points {
            let centre = vec2(p.position[0], p.position[2]);
            let mut ring = |share: f32, width: f32, color: Color| {
                let arc = ground_arc(self.terrain, centre, CAPTURE_RADIUS.to_f32(), share);
                let points: Vec<Option<Vec2>> = arc.iter().map(|p| self.camera.project(*p, self.size)).collect();
                for part in points.split(Option::is_none) {
                    let part: Vec<Vec2> = part.iter().flatten().copied().collect();
                    canvas.stroke(&part, false, (width + 4.0) * unit, Color::hex(SOOT).fade(0.55));
                    canvas.stroke(&part, false, width * unit, color);
                }
            };
            ring(1.0, 3.0, p.owner.map_or(Color::hex(NEWSPRINT), |o| self.color(o, SULPHUR)));
            // While it changes hands, how firm the current grip is.
            if let Some(side) = p.side.filter(|_| p.grip < 1.0) {
                ring(p.grip, 8.0, self.color(side, SULPHUR));
            }
        }
    }

    /// Health over whatever is hurt or selected.
    fn tallies(&self, canvas: &mut Canvas, unit: f32) {
        let units = self
            .cur
            .units
            .iter()
            .zip(self.centres)
            .map(|(u, at)| (u.entity, u.owner, u.health, *at + Vec3::Y * (0.6 + 0.65 * u.size), UNIT_BLOCKS));
        let buildings = self.cur.buildings.iter().map(|b| {
            let top = building_floor(self.terrain, b) + Vec3::Y * (models::building_height(b.kind) + 2.0);
            (b.entity, b.owner, b.health, top, BUILDING_BLOCKS)
        });
        let eye = self.camera.eye();
        for (entity, owner, health, above, blocks) in units.chain(buildings) {
            if health >= 1.0 && !self.selection.contains(entity) {
                continue;
            }
            let Some(at) = self.camera.project(above, self.size) else { continue };
            if at.cmplt(Vec2::ZERO).any() || at.cmpgt(self.size).any() {
                continue;
            }
            let scale = unit * (FULL_SIZE / eye.distance(above)).clamp(0.3, 1.0);
            tally(canvas, at, scale, blocks, health, self.color(owner, NEWSPRINT));
        }
    }

    /// Corners around a selected building.
    fn brackets(&self, canvas: &mut Canvas, b: &BuildingView, unit: f32) {
        let floor = building_floor(self.terrain, b);
        let (half, top) = (b.size / 2.0, models::building_height(b.kind));
        let corners = (0..8).map(|i| {
            let side = |bit: u32| if i >> bit & 1 == 0 { -half } else { half };
            floor + Vec3::new(side(0), if i >> 2 & 1 == 0 { 0.0 } else { top }, side(1))
        });
        let Some(points) = corners.map(|c| self.camera.project(c, self.size)).collect::<Option<Vec<Vec2>>>() else {
            return;
        };
        let lo = points.iter().copied().fold(Vec2::INFINITY, Vec2::min) - 6.0 * unit;
        let hi = points.iter().copied().fold(Vec2::NEG_INFINITY, Vec2::max) + 6.0 * unit;
        let arm = ((hi - lo).min_element() * 0.22).min(52.0 * unit);
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let at = lo + (hi - lo) * vec2(x, y);
            let corner = [at + vec2(arm * (1.0 - 2.0 * x), 0.0), at, at + vec2(0.0, arm * (1.0 - 2.0 * y))];
            canvas.stroke(&corner, false, 14.0 * unit, Color::hex(SOOT));
            canvas.stroke(&corner, false, 7.0 * unit, Color::hex(SULPHUR));
        }
    }

    /// Hazard tape from a building to where its units gather.
    fn rally(&self, canvas: &mut Canvas, b: &BuildingView, unit: f32) {
        let door = Vec3::from(b.centre) + Vec3::X * b.size * if b.faces_east { 0.5 } else { -0.5 };
        let to = Vec3::from(b.rally) + Vec3::Y * 0.3;
        let (Some(a), Some(b)) = (self.camera.project(door, self.size), self.camera.project(to, self.size)) else {
            return;
        };
        canvas.stroke(&[a, b], false, 12.0 * unit, Color::hex(SOOT));
        for dash in dashes(&[a, b], 26.0 * unit, 12.0 * unit, 0.0) {
            canvas.stroke(&dash, false, 6.0 * unit, Color::hex(SULPHUR));
        }
        canvas.fill(&regular(b, 27.0 * unit, 8), Color::hex(SOOT));
        canvas.fill(&regular(b, 21.0 * unit, 8), Color::hex(SULPHUR));
        for arm in [Vec2::X, Vec2::Y] {
            canvas.stroke(&[b - arm * 12.0 * unit, b + arm * 12.0 * unit], false, 6.0 * unit, Color::hex(SOOT));
        }
    }
}

/// A row of blocks with its middle at `at`, `health` of them lit.
fn tally(canvas: &mut Canvas, at: Vec2, scale: f32, blocks: u32, health: f32, lit: Color) {
    let (step, block, rim) = (13.0 * scale, 10.0 * scale, 3.0 * scale);
    let size = vec2(blocks as f32 * step + rim, block + 2.0 * rim);
    let corner = at - size / 2.0;
    canvas.block(corner, corner + size, Color::hex(SOOT));
    let on = (health.clamp(0.0, 1.0) * blocks as f32).ceil();
    let at = |i: f32| corner + vec2(rim + i * step, rim);
    if step - block < 1.2 {
        // Too small for gaps between them.
        canvas.block(at(0.0), at(on) + vec2(0.0, block), lit);
        return;
    }
    for i in 0..blocks {
        let color = if (i as f32) < on { lit } else { Color::hex(0x4b4a3c) };
        canvas.block(at(i as f32), at(i as f32) + block, color);
    }
}

/// The box being dragged out, from pixel corner `a` to `b`.
pub fn drag_box(canvas: &mut Canvas, a: Vec2, b: Vec2, size: Vec2) {
    let unit = (size.x / 1920.0).min(size.y / 1080.0);
    let corners = [a, vec2(b.x, a.y), b, vec2(a.x, b.y)];
    canvas.fill(&corners, Color::hex(SULPHUR).fade(0.1));
    canvas.stroke(&corners, true, 6.0 * unit, Color::hex(SOOT).fade(0.7));
    canvas.stroke(&corners, true, 2.5 * unit, Color::hex(SULPHUR));
}
