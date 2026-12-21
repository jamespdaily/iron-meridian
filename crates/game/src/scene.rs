//! Turns simulation snapshots into what the renderer draws.

use glam::{Vec2, Vec3};
use im_ecs::Entity;
use im_render::{MeshData, UnitInstance, mesh};
use im_sim::{Snapshot, Terrain};

/// Placeholder army colours by owner (linear RGB): olive drab, oxide red.
const OWNER_COLORS: [[f32; 3]; 2] = [[0.09, 0.11, 0.04], [0.3, 0.035, 0.02]];
/// Selected units are drawn in pale brass until there is a proper selection decal.
const SELECTED_COLOR: [f32; 3] = [0.75, 0.6, 0.25];

/// The terrain as floats, for rendering and mouse picking.
pub struct TerrainView {
    heights: Vec<f32>,
    cells: u32,
    cell_size: f32,
}

impl TerrainView {
    pub fn new(terrain: &Terrain) -> TerrainView {
        TerrainView {
            heights: terrain.heights().iter().map(|h| h.to_f32()).collect(),
            cells: terrain.cells(),
            cell_size: terrain.cell_size().to_f32(),
        }
    }

    pub fn mesh(&self) -> MeshData {
        mesh::heightfield(&self.heights, self.cells, self.cell_size)
    }

    pub fn size(&self) -> f32 {
        self.cells as f32 * self.cell_size
    }

    /// Bilinear height; clamped to the map edge.
    pub fn height_at(&self, p: Vec2) -> f32 {
        let g = (p / self.cell_size).clamp(Vec2::ZERO, Vec2::splat(self.cells as f32));
        let i = (g.x.floor() as u32).min(self.cells - 1);
        let j = (g.y.floor() as u32).min(self.cells - 1);
        let f = g - Vec2::new(i as f32, j as f32);
        let side = self.cells + 1;
        let h = |i: u32, j: u32| self.heights[(j * side + i) as usize];
        let top = h(i, j) + (h(i + 1, j) - h(i, j)) * f.x;
        let bottom = h(i, j + 1) + (h(i + 1, j + 1) - h(i, j + 1)) * f.x;
        top + (bottom - top) * f.y
    }

    /// Where a ray first meets the ground, as (x, z), if within `max_distance`.
    pub fn raycast(&self, origin: Vec3, dir: Vec3, max_distance: f32) -> Option<Vec2> {
        let below = |t: f32| {
            let p = origin + dir * t;
            p.y <= self.height_at(Vec2::new(p.x, p.z))
        };
        if below(0.0) {
            return None;
        }
        let step = self.cell_size * 0.5;
        let mut t = 0.0;
        while t < max_distance {
            let next = t + step;
            if below(next) {
                let (mut lo, mut hi) = (t, next);
                for _ in 0..20 {
                    let mid = (lo + hi) / 2.0;
                    if below(mid) { hi = mid } else { lo = mid }
                }
                let p = origin + dir * hi;
                return Some(Vec2::new(p.x, p.z));
            }
            t = next;
        }
        None
    }
}

/// Unit instances blended between the previous and current tick by `alpha` (0..=1).
/// Both snapshots list units in entity-index order.
pub fn interpolate(
    prev: &Snapshot,
    cur: &Snapshot,
    alpha: f32,
    selected: impl Fn(Entity) -> bool,
    out: &mut Vec<UnitInstance>,
) {
    out.clear();
    let mut old = prev.units.iter().peekable();
    for unit in &cur.units {
        while old.next_if(|o| o.entity.index() < unit.entity.index()).is_some() {}
        let from = match old.peek() {
            Some(o) if o.entity == unit.entity => o.position,
            _ => unit.position, // new this tick
        };
        let p = Vec3::from(from).lerp(Vec3::from(unit.position), alpha);
        let c =
            if selected(unit.entity) { SELECTED_COLOR } else { OWNER_COLORS[unit.owner as usize % OWNER_COLORS.len()] };
        out.push(UnitInstance { centre: p.to_array(), size: unit.size, color: [c[0], c[1], c[2], 1.0] });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_core::Fixed;
    use im_sim::{SimConfig, UnitView, World};

    fn view(world: &World) -> TerrainView {
        TerrainView::new(world.terrain())
    }

    fn world() -> World {
        World::new(&SimConfig { seed: 3, units_per_player: 5, terrain_cells: 32, cell_size: Fixed::from_int(2) })
    }

    #[test]
    fn float_heights_match_the_simulation() {
        let w = world();
        let t = view(&w);
        for (x, z) in [(0, 0), (13, 40), (63, 63), (31, 7)] {
            let p = im_core::FVec2::from_ints(x, z);
            let expected = w.terrain().height_at(p).to_f32();
            assert!((t.height_at(Vec2::new(x as f32, z as f32)) - expected).abs() < 1e-3, "({x}, {z})");
        }
    }

    #[test]
    fn straight_down_ray_hits_the_point_below() {
        let w = world();
        let t = view(&w);
        let hit = t.raycast(Vec3::new(20.0, 100.0, 30.0), Vec3::NEG_Y, 500.0).unwrap();
        assert!((hit - Vec2::new(20.0, 30.0)).length() < 1e-3);
    }

    #[test]
    fn slanted_ray_hits_on_the_surface() {
        let w = world();
        let t = view(&w);
        let dir = Vec3::new(1.0, -1.0, 0.5).normalize();
        let hit = t.raycast(Vec3::new(5.0, 40.0, 5.0), dir, 500.0).unwrap();
        // The hit lies on the ray and on the ground.
        let s = (hit.x - 5.0) / dir.x;
        let p = Vec3::new(5.0, 40.0, 5.0) + dir * s;
        assert!((p.y - t.height_at(hit)).abs() < 0.01);
    }

    #[test]
    fn ray_into_the_sky_misses() {
        let w = world();
        assert_eq!(view(&w).raycast(Vec3::new(20.0, 100.0, 30.0), Vec3::Y, 500.0), None);
    }

    fn snapshot(units: &[(u32, f32)]) -> Snapshot {
        Snapshot {
            tick: 0,
            units: units
                .iter()
                .map(|&(i, x)| UnitView {
                    entity: im_ecs::Entity::from_parts(i, 0),
                    position: [x, 0.0, 0.0],
                    size: 1.0,
                    owner: 0,
                    health: 1.0,
                })
                .collect(),
            shots: Vec::new(),
        }
    }

    #[test]
    fn interpolation_blends_matching_units_and_places_new_ones() {
        let prev = snapshot(&[(0, 0.0), (2, 10.0), (3, 20.0)]);
        let cur = snapshot(&[(0, 4.0), (1, 7.0), (3, 30.0)]);
        let mut out = Vec::new();
        interpolate(&prev, &cur, 0.25, |_| false, &mut out);
        let xs: Vec<f32> = out.iter().map(|u| u.centre[0]).collect();
        assert_eq!(xs, vec![1.0, 7.0, 22.5]);
    }

    #[test]
    fn selected_units_stand_out_from_their_army() {
        let cur = snapshot(&[(0, 0.0), (1, 1.0)]);
        let mut out = Vec::new();
        interpolate(&cur, &cur, 1.0, |e| e.index() == 1, &mut out);
        assert_eq!(out[0].color[..3], OWNER_COLORS[0]);
        assert_eq!(out[1].color[..3], SELECTED_COLOR);
    }
}
