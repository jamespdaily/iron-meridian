//! Turns simulation snapshots into what the renderer draws.

use glam::{Vec2, Vec3};
use im_ecs::Entity;
use im_render::{MeshData, UnitInstance, mesh};
use im_sim::{BuildingKind, BuildingView, PlayerId, Snapshot, Terrain};

/// Placeholder army colours by owner (linear RGB): olive drab, oxide red.
const OWNER_COLORS: [[f32; 3]; 2] = [[0.09, 0.11, 0.04], [0.3, 0.035, 0.02]];
/// Selected units are drawn in pale brass until there is a proper selection decal.
const SELECTED_COLOR: [f32; 3] = [0.75, 0.6, 0.25];
/// Buildings are a lighter shade of their owner's colour, so they read apart from units.
const BUILDING_TINT: f32 = 2.2;
/// How much of a building's cube sits below the ground, so it reads as low and wide.
const BUILDING_SINK: f32 = 0.35;
/// How far along a site looks when work has just begun, so it shows at once.
const SITE_START: f32 = 0.12;
/// The building being placed: where it may go, and where it may not.
const GHOST_COLORS: [[f32; 3]; 2] = [[0.08, 0.5, 0.12], [0.6, 0.05, 0.03]];
/// Crude deposits: a dark slick of oil.
const DEPOSIT_COLOR: [f32; 3] = [0.012, 0.01, 0.008];
const DEPOSIT_SIZE: f32 = 3.0;
/// The marker at the middle of a capture point nobody holds, and its size.
const NEUTRAL_COLOR: [f32; 3] = [0.3, 0.3, 0.28];
const MARKER_SIZE: f32 = 1.6;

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

/// How far a building's roof stands above its centre on the ground.
fn building_top(size: f32, built: f32) -> f32 {
    size * (1.0 - BUILDING_SINK) * (SITE_START + (1.0 - SITE_START) * built)
}

/// A building's cube, standing `built` (0..=1) of its full height out of the ground.
fn building_cube([x, y, z]: [f32; 3], size: f32, built: f32, c: [f32; 3]) -> UnitInstance {
    let top = building_top(size, built);
    UnitInstance { centre: [x, y + top - size / 2.0, z], size, color: [c[0], c[1], c[2], 1.0] }
}

/// The building the player is about to place, on ground point `at`.
pub fn ghost(kind: BuildingKind, cell_size: f32, at: [f32; 3], allowed: bool) -> UnitInstance {
    let color = GHOST_COLORS[if allowed { 0 } else { 1 }];
    building_cube(at, kind.footprint() as f32 * cell_size, 1.0, color)
}

/// Points around a circle of `radius` metres on the ground, starting north and
/// going clockwise, covering `share` (0..=1) of it.
pub fn ground_arc(terrain: &TerrainView, centre: Vec2, radius: f32, share: f32) -> Vec<Vec3> {
    const STEPS: f32 = 48.0;
    let steps = (STEPS * share).ceil() as u32;
    (0..=steps)
        .map(|k| {
            let turn = (k as f32 / STEPS).min(share) * std::f32::consts::TAU;
            let p = centre + radius * Vec2::new(turn.sin(), -turn.cos());
            Vec3::new(p.x, terrain.height_at(p) + 0.2, p.y)
        })
        .collect()
}

/// Appends buildings, crude deposits and capture point markers after the units.
pub fn push_structures(cur: &Snapshot, selected: impl Fn(Entity) -> bool, out: &mut Vec<UnitInstance>) {
    for b in &cur.buildings {
        let c = if selected(b.entity) {
            SELECTED_COLOR
        } else {
            OWNER_COLORS[b.owner as usize % OWNER_COLORS.len()].map(|v| v * BUILDING_TINT)
        };
        out.push(building_cube(b.centre, b.size, b.built, c));
    }
    for d in &cur.deposits {
        let [x, y, z] = d.position;
        let c = DEPOSIT_COLOR;
        out.push(UnitInstance {
            centre: [x, y - DEPOSIT_SIZE * 0.35, z],
            size: DEPOSIT_SIZE,
            color: [c[0], c[1], c[2], 1.0],
        });
    }
    let shade = |owner: PlayerId| OWNER_COLORS[owner as usize % OWNER_COLORS.len()].map(|v| v * BUILDING_TINT);
    for p in &cur.points {
        let [x, y, z] = p.position;
        let c = p.owner.map_or(NEUTRAL_COLOR, shade);
        let centre = [x, y + MARKER_SIZE / 2.0, z];
        out.push(UnitInstance { centre, size: MARKER_SIZE, color: [c[0], c[1], c[2], 1.0] });
    }
}

/// The first building a ray meets, as drawn: walls and roof, not just the
/// ground under it. `dir` need not be a unit vector.
pub fn building_hit(snapshot: &Snapshot, origin: Vec3, dir: Vec3) -> Option<&BuildingView> {
    let hits = snapshot.buildings.iter().filter_map(|b| {
        let centre = Vec3::from(b.centre);
        let half = b.size / 2.0;
        let low = centre - Vec3::new(half, half, half);
        let high = centre + Vec3::new(half, building_top(b.size, b.built), half);
        // Where the ray is inside all three pairs of faces at once.
        let (a, c) = ((low - origin) / dir, (high - origin) / dir);
        let (enter, leave) = (a.min(c).max_element(), a.max(c).min_element());
        (enter <= leave && leave >= 0.0).then_some((enter, b))
    });
    hits.min_by(|(a, _), (b, _)| a.total_cmp(b)).map(|(_, b)| b)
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
        World::new(&SimConfig {
            seed: 3,
            units_per_player: 5,
            terrain_cells: 32,
            cell_size: Fixed::from_int(2),
            bases: false,
        })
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
                    kind: im_sim::UnitKind::Rifleman,
                    owner: 0,
                    health: 1.0,
                    cargo: 0,
                })
                .collect(),
            ..Snapshot::default()
        }
    }

    fn base() -> Snapshot {
        let building = |i: u32, owner: u8, x: f32| BuildingView {
            entity: im_ecs::Entity::from_parts(i, 0),
            kind: im_sim::BuildingKind::Factory,
            owner,
            centre: [x, 2.0, 10.0],
            size: 8.0,
            queue: Vec::new(),
            progress: 0.0,
            built: 1.0,
            rally: [x, 2.0, 20.0],
            crude: 0,
            health: 1.0,
        };
        Snapshot { buildings: vec![building(4, 0, 10.0), building(5, 1, 40.0)], ..Snapshot::default() }
    }

    #[test]
    fn a_ray_picks_the_first_building_it_meets() {
        let mut s = base();
        // The cubes stand at x = 10 and 40, 8 m wide, their roofs 5.2 m above y = 2.
        let hit = |s: &Snapshot, from: Vec3, to: Vec3| building_hit(s, from, to - from).map(|b| b.owner);
        let above = |x: f32, z: f32| (Vec3::new(x, 50.0, z), Vec3::new(x, 0.0, z));
        let (from, to) = above(13.9, 6.1);
        assert_eq!(hit(&s, from, to), Some(0));
        let (from, to) = above(25.0, 10.0);
        assert_eq!(hit(&s, from, to), None);
        // Over the front edge of the roof, with the ground behind it under the cursor.
        assert_eq!(hit(&s, Vec3::new(10.0, 12.0, 24.0), Vec3::new(10.0, 6.5, 10.0)), Some(0));
        // Along the row, the nearer one; and none behind the camera.
        assert_eq!(hit(&s, Vec3::new(60.0, 4.0, 10.0), Vec3::new(0.0, 4.0, 10.0)), Some(1));
        assert_eq!(hit(&s, Vec3::new(60.0, 4.0, 10.0), Vec3::new(90.0, 4.0, 10.0)), None);
        // A site that has barely risen is as low as it looks.
        s.buildings[0].built = 0.0;
        assert_eq!(hit(&s, Vec3::new(10.0, 6.5, 24.0), Vec3::new(10.0, 6.0, 10.0)), None);
    }

    #[test]
    fn buildings_sit_partly_sunk_in_their_owner_shade() {
        let mut out = Vec::new();
        push_structures(&base(), |e| e.index() == 5, &mut out);
        assert_eq!(out.len(), 2);
        assert!(out[0].centre[1] < 2.0 + 8.0 / 2.0, "sunk into the ground");
        assert_eq!(out[0].color[..3], OWNER_COLORS[0].map(|v| v * BUILDING_TINT));
        assert_eq!(out[1].color[..3], SELECTED_COLOR);
    }

    #[test]
    fn an_arc_covers_its_share_of_the_ring_and_follows_the_ground() {
        let w = world();
        let t = view(&w);
        let centre = Vec2::new(30.0, 30.0);
        let full = ground_arc(&t, centre, 10.0, 1.0);
        assert!((full[0] - full[full.len() - 1]).length() < 1e-3, "a full ring closes");
        let quarter = ground_arc(&t, centre, 10.0, 0.25);
        let end = quarter[quarter.len() - 1];
        assert!((Vec2::new(end.x, end.z) - Vec2::new(40.0, 30.0)).length() < 1e-3, "a quarter turn ends east: {end}");
        for p in full {
            assert!((p.y - 0.2 - t.height_at(Vec2::new(p.x, p.z))).abs() < 1e-4);
        }
    }

    #[test]
    fn a_site_rises_as_it_is_built() {
        let mut s = base();
        let mut top = |built: f32| {
            s.buildings[0].built = built;
            let mut out = Vec::new();
            push_structures(&s, |_| false, &mut out);
            out[0].centre[1] + out[0].size / 2.0
        };
        let (start, half, done) = (top(0.0), top(0.5), top(1.0));
        assert!(2.0 < start && start < half && half < done, "{start} {half} {done}");
        assert!((done - (2.0 + 8.0 * (1.0 - BUILDING_SINK))).abs() < 1e-4);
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
