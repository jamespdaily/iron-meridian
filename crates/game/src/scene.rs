//! Turns simulation snapshots into what the renderer draws.

use crate::models::{self, Figure, HQ_LAMP, Model, PUMP_PIVOT, soldier};
use crate::pose::{Pose, Poses};
use glam::{Affine3A, Quat, Vec2, Vec3};
use im_ecs::Entity;
use im_render::{DrawList, FigureCopy, MeshData, ModelInstance, mesh};
use im_sim::{BuildingKind, BuildingView, PlayerId, Snapshot, Terrain, UnitKind, UnitView};
use std::f32::consts::FRAC_PI_2;

/// Army colours by owner (linear RGB): olive drab, oxide red.
const OWNER_COLORS: [[f32; 3]; 2] = [[0.080, 0.090, 0.032], [0.135, 0.017, 0.011]];
/// Laid over a selected building, and how strongly.
const SELECTED_TINT: [f32; 4] = [0.9, 0.6, 0.25, 0.035];
/// The building being placed: where it may go, and where it may not.
const GHOST_TINTS: [[f32; 4]; 2] = [[0.08, 0.6, 0.14, 0.75], [0.7, 0.05, 0.03, 0.75]];
/// How far a tank's gun slides back as it fires, in metres.
const GUN_SLIDE: f32 = 0.32;
/// How far along a site looks when work has just begun, so it shows at once.
const SITE_START: f32 = 0.12;
/// The banner of a capture point nobody holds.
const NEUTRAL_COLOR: [f32; 3] = [0.3, 0.3, 0.28];

/// The terrain as floats, for rendering and mouse picking.
pub struct TerrainView {
    heights: Vec<f32>,
    cells: u32,
    cell_size: f32,
    shelf: f32,
}

impl TerrainView {
    pub fn new(terrain: &Terrain) -> TerrainView {
        let heights = terrain.heights().iter().map(|h| h.to_f32()).collect();
        TerrainView::of(heights, terrain.cells(), terrain.cell_size().to_f32())
    }

    fn of(heights: Vec<f32>, cells: u32, cell_size: f32) -> TerrainView {
        let mut sorted = heights.clone();
        let at = sorted.len() * 3 / 4;
        let shelf = *sorted.select_nth_unstable_by(at, f32::total_cmp).1;
        TerrainView { heights, cells, cell_size, shelf }
    }

    /// A height that three quarters of the map lies below.
    pub fn shelf(&self) -> f32 {
        self.shelf
    }

    /// Level ground at `height`.
    #[cfg(test)]
    pub(crate) fn level(height: f32, cells: u32, cell_size: f32) -> TerrainView {
        TerrainView::of(vec![height; ((cells + 1) * (cells + 1)) as usize], cells, cell_size)
    }

    /// Ground that climbs `rise` metres for each metre along x and z.
    #[cfg(test)]
    pub(crate) fn sloping(rise: Vec2, cells: u32, cell_size: f32) -> TerrainView {
        let height = |i: u32, j: u32| rise.dot(Vec2::new(i as f32, j as f32) * cell_size);
        let heights = (0..=cells).flat_map(|j| (0..=cells).map(move |i| height(i, j))).collect();
        TerrainView::of(heights, cells, cell_size)
    }

    pub fn mesh(&self) -> MeshData {
        mesh::heightfield(&self.heights, self.cells, self.cell_size)
    }

    /// Squares along a side.
    pub fn cells(&self) -> u32 {
        self.cells
    }

    /// Metres along a square.
    pub fn cell_size(&self) -> f32 {
        self.cell_size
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

    /// How high a building stands: on the highest ground under its square of
    /// side `size`, so no slope swallows it. Its foundations fill the rest.
    pub fn floor_at(&self, centre: Vec2, size: f32) -> f32 {
        let steps = (size / self.cell_size).ceil().max(1.0) as u32;
        let along = |i: u32| (i as f32 / steps as f32 - 0.5) * size;
        let corners = (0..=steps).flat_map(|j| (0..=steps).map(move |i| Vec2::new(along(i), along(j))));
        corners.map(|c| self.height_at(centre + c)).fold(f32::MIN, f32::max)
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

pub(crate) fn owner_color(owner: PlayerId) -> [f32; 3] {
    OWNER_COLORS[owner as usize % OWNER_COLORS.len()]
}

/// A number that differs between things but stays the same for each.
pub(crate) fn seed(e: Entity) -> f32 {
    (e.index() as f32 * 0.618_034).fract()
}

/// The turn that stands something upright on the slope at `p`, judged over `reach` metres.
fn lean(terrain: &TerrainView, p: Vec2, reach: f32) -> Quat {
    let h = |x: f32, z: f32| terrain.height_at(p + Vec2::new(x, z));
    let normal = Vec3::new(h(-reach, 0.0) - h(reach, 0.0), 2.0 * reach, h(0.0, -reach) - h(0.0, reach));
    Quat::from_rotation_arc(Vec3::Y, normal.normalize())
}

/// Where something `size` metres across standing at `at` touches the ground, and the turn that leans it with the slope.
pub(crate) fn footing(terrain: &TerrainView, at: Vec2, size: f32) -> (Vec3, Quat) {
    (Vec3::new(at.x, terrain.height_at(at), at.y), lean(terrain, at, size / 2.0))
}

/// Draws every unit, blended between the previous and current tick by `alpha`
/// (0..=1), and records where the middle of each is, in the order of
/// `cur.units`. Both snapshots list units in entity-index order.
#[allow(clippy::too_many_arguments)]
pub fn draw_units(
    prev: &Snapshot,
    cur: &Snapshot,
    alpha: f32,
    poses: &Poses,
    terrain: &TerrainView,
    selected: impl Fn(Entity) -> bool,
    out: &mut DrawList,
    centres: &mut Vec<Vec3>,
) {
    centres.clear();
    let mut old = prev.units.iter().peekable();
    for unit in &cur.units {
        while old.next_if(|o| o.entity.index() < unit.entity.index()).is_some() {}
        let from = match old.peek() {
            Some(o) if o.entity == unit.entity => o.position,
            _ => unit.position, // new this tick
        };
        let centre = Vec3::from(from).lerp(Vec3::from(unit.position), alpha);
        centres.push(centre);
        let at = Vec2::new(centre.x, centre.z);
        let (foot, slope) = footing(terrain, at, unit.size);
        let look = Look::of(unit);
        draw_unit(unit.kind, foot, slope, &poses.at(unit.entity, alpha), &look, out);
        if selected(unit.entity) {
            let reach = ring_radius(unit);
            let place =
                Affine3A::from_scale_rotation_translation(Vec3::new(reach, 1.0, reach), slope, foot + Vec3::Y * 0.12);
            out.push(Model::Ring as u32, ModelInstance::new(place, look.team));
        }
    }
}

/// Radius of the ring under a selected unit.
fn ring_radius(unit: &UnitView) -> f32 {
    // A tank is longer than the round space it takes up.
    unit.size * if unit.kind == UnitKind::Tank { 0.86 } else { 0.66 }
}

/// What sets one copy of a unit apart from another.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub team: [f32; 3],
    /// A colour laid over it, and how strongly.
    pub tint: [f32; 4],
    pub seed: f32,
    /// Moves all of it once it is posed.
    pub moved: Affine3A,
    /// 0 for the living to 1 for the dead.
    pub limp: f32,
}

impl Look {
    pub fn of(unit: &UnitView) -> Look {
        let (team, seed) = (owner_color(unit.owner), seed(unit.entity));
        Look { team, tint: [0.0; 4], seed, moved: Affine3A::IDENTITY, limp: 0.0 }
    }
}

/// The figure a unit is drawn as, if it is finished, and where its bones are
/// when it stands at `foot` on ground that leans by `slope`.
pub(crate) fn posed(
    kind: UnitKind,
    foot: Vec3,
    slope: Quat,
    pose: &Pose,
    look: &Look,
) -> Option<(Figure, Vec<Affine3A>)> {
    let turn = Quat::from_rotation_y;
    match kind {
        UnitKind::Tank => {
            // The hull rocks back a little as the gun fires.
            let kick = Quat::from_axis_angle(turn(pose.aim) * Vec3::NEG_X, pose.recoil * 0.035);
            let hull = look.moved * Affine3A::from_rotation_translation(slope * kick * turn(pose.heading), foot);
            let turret = Affine3A::from_quat(turn(pose.aim - pose.heading));
            let gun = Affine3A::from_translation(Vec3::NEG_Z * pose.recoil * GUN_SLIDE);
            let bones = Figure::Foreman.skeleton().pose(hull, pose.travel, &[("turret", turret), ("gun", gun)]);
            Some((Figure::Foreman, bones))
        }
        UnitKind::Rifleman => {
            // Men stand upright whatever the ground does.
            let place = look.moved * Affine3A::from_rotation_translation(turn(pose.heading), foot);
            let bones = soldier::bones(Figure::Rifleman.skeleton(), pose, look.seed, look.limp);
            Some((Figure::Rifleman, bones.into_iter().map(|b| place * b).collect()))
        }
        UnitKind::Truck => None,
    }
}

/// Where a named spot on a unit is, such as its muzzle.
pub(crate) fn spot(terrain: &TerrainView, unit: &UnitView, pose: &Pose, name: &str) -> Option<Vec3> {
    let (foot, slope) = footing(terrain, Vec2::new(unit.position[0], unit.position[2]), unit.size);
    let (figure, bones) = posed(unit.kind, foot, slope, pose, &Look::of(unit))?;
    Some(figure.skeleton().spot(name, &bones))
}

/// One unit standing at `foot` on ground that leans by `slope`.
pub(crate) fn draw_unit(kind: UnitKind, foot: Vec3, slope: Quat, pose: &Pose, look: &Look, out: &mut DrawList) {
    if let Some((figure, bones)) = posed(kind, foot, slope, pose, look) {
        let copy = FigureCopy {
            position: look.moved.transform_point3(foot),
            team: look.team,
            links: figure.skeleton().link().map_or(0.0, |link| pose.travel / link),
            tint: look.tint,
            seed: look.seed,
        };
        out.push_figure(figure as u32, copy, &bones);
        return;
    }
    // Only the truck is left. It rolls over rough ground.
    let sway = Quat::from_rotation_z((pose.travel * 1.9).sin() * 0.022 * pose.stride);
    let turn = slope * Quat::from_rotation_y(pose.heading) * sway;
    let copy = ModelInstance::new(look.moved * Affine3A::from_rotation_translation(turn, foot), look.team);
    let team = [look.team[0], look.team[1], look.team[2], pose.travel];
    out.push(Model::Truck as u32, ModelInstance { team, tint: look.tint, seed: look.seed, ..copy });
}

/// How far a building `built` (0..=1) of the way is still below the ground.
fn building_sink(kind: BuildingKind, built: f32) -> f32 {
    models::building_full_height(kind) * (1.0 - SITE_START) * (1.0 - built)
}

/// The middle of a building's floor, where it is drawn.
pub fn building_floor(terrain: &TerrainView, b: &BuildingView) -> Vec3 {
    let [x, _, z] = b.centre;
    Vec3::new(x, terrain.floor_at(Vec2::new(x, z), b.size), z)
}

/// How far a building's main roof stands above the ground.
fn building_top(kind: BuildingKind, built: f32) -> f32 {
    (models::building_height(kind) - building_sink(kind, built)).max(models::building_full_height(kind) * SITE_START)
}

/// How a building stands, and how it is coloured.
pub(crate) struct Standing {
    pub kind: BuildingKind,
    pub at: Vec3,
    pub faces_east: bool,
    pub built: f32,
    /// Its height against the model's; rubble is nearly flat.
    pub height: f32,
    pub team: [f32; 3],
    pub tint: [f32; 4],
    pub seed: f32,
}

/// Stands a building's model at `at`, with its door towards the enemy.
pub(crate) fn building_place(at: Vec3, faces_east: bool) -> Affine3A {
    Affine3A::from_rotation_translation(Quat::from_rotation_y(if faces_east { FRAC_PI_2 } else { -FRAC_PI_2 }), at)
}

/// `time` in seconds moves the machinery of finished buildings.
pub(crate) fn draw_building(b: &Standing, time: f32, out: &mut DrawList) {
    let base = building_place(b.at - Vec3::Y * building_sink(b.kind, b.built), b.faces_east)
        * Affine3A::from_scale(Vec3::new(1.0, b.height, 1.0));
    let time = if b.built >= 1.0 { time + b.seed * 10.0 } else { 0.0 };
    let mut add = |model: Model, place: Affine3A| {
        let copy = ModelInstance { tint: b.tint, seed: b.seed, ..ModelInstance::new(place, b.team) };
        out.push(model as u32, copy);
    };
    match b.kind {
        BuildingKind::Hq => {
            add(Model::Hq, base);
            let sweep = Quat::from_rotation_y((time * 0.35).sin() * 1.9);
            add(Model::HqLamp, base * Affine3A::from_rotation_translation(sweep, HQ_LAMP));
        }
        BuildingKind::Refinery => {
            add(Model::Refinery, base);
            let nod = Quat::from_rotation_x((time * 1.7).sin() * 0.24);
            add(Model::PumpBeam, base * Affine3A::from_rotation_translation(nod, PUMP_PIVOT));
        }
        BuildingKind::Factory => add(Model::Factory, base),
    }
}

/// A building about to be placed, centred on `at`.
pub fn draw_ghost(
    terrain: &TerrainView,
    kind: BuildingKind,
    at: Vec2,
    faces_east: bool,
    allowed: bool,
    out: &mut DrawList,
) {
    let floor = terrain.floor_at(at, kind.footprint() as f32 * terrain.cell_size);
    let tint = GHOST_TINTS[if allowed { 0 } else { 1 }];
    let ghost = Standing {
        kind,
        at: Vec3::new(at.x, floor, at.y),
        faces_east,
        built: 1.0,
        height: 1.0,
        team: [tint[0], tint[1], tint[2]],
        tint,
        seed: 0.0,
    };
    draw_building(&ghost, 0.0, out);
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

/// Draws buildings, crude deposits and capture points. `time` is in seconds.
pub fn draw_structures(
    cur: &Snapshot,
    terrain: &TerrainView,
    time: f32,
    selected: impl Fn(Entity) -> bool,
    out: &mut DrawList,
) {
    for b in &cur.buildings {
        let standing = Standing {
            kind: b.kind,
            at: building_floor(terrain, b),
            faces_east: b.faces_east,
            built: b.built,
            height: 1.0,
            team: owner_color(b.owner),
            tint: if selected(b.entity) { SELECTED_TINT } else { [0.0; 4] },
            seed: seed(b.entity),
        };
        draw_building(&standing, time, out);
    }
    for d in &cur.deposits {
        let at = Vec3::from(d.position);
        let turn = lean(terrain, Vec2::new(at.x, at.z), 1.5) * Quat::from_rotation_y(seed(d.entity) * 6.0);
        let place = Affine3A::from_rotation_translation(turn, at);
        out.push(Model::Deposit as u32, ModelInstance::new(place, NEUTRAL_COLOR));
    }
    for p in &cur.points {
        // The banner stirs a little.
        let sway = Quat::from_rotation_y(0.8 + (time * 0.9 + p.position[0]).sin() * 0.12);
        let place = Affine3A::from_rotation_translation(sway, p.position.into());
        let color = p.owner.map_or(NEUTRAL_COLOR, owner_color);
        out.push(Model::Mast as u32, ModelInstance { seed: seed(p.entity), ..ModelInstance::new(place, color) });
    }
}

/// The first building a ray meets, as drawn: walls and roof, not just the
/// ground under it. `dir` need not be a unit vector.
pub fn building_hit<'a>(
    terrain: &TerrainView,
    snapshot: &'a Snapshot,
    origin: Vec3,
    dir: Vec3,
) -> Option<&'a BuildingView> {
    let hits = snapshot.buildings.iter().filter_map(|b| {
        let centre = building_floor(terrain, b);
        let half = b.size / 2.0;
        let low = centre - Vec3::new(half, half, half);
        let high = centre + Vec3::new(half, building_top(b.kind, b.built), half);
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
            tanks_per_player: 0,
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

    /// Level ground at y = 2.
    fn flat() -> TerrainView {
        TerrainView::level(2.0, 32, 2.0)
    }

    #[test]
    fn a_building_stands_on_the_highest_ground_under_it() {
        let mut t = flat();
        t.heights[7 * 33 + 3] = 3.5; // (6, 14): the corner of a building at (10, 10)
        assert_eq!(t.floor_at(Vec2::new(10.0, 10.0), 8.0), 3.5);
        assert_eq!(t.floor_at(Vec2::new(12.0, 10.0), 8.0), 2.0, "one cell over, clear of it");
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
            faces_east: owner == 0,
            crude: 0,
            health: 1.0,
        };
        Snapshot { buildings: vec![building(4, 0, 10.0), building(5, 1, 40.0)], ..Snapshot::default() }
    }

    #[test]
    fn a_ray_picks_the_first_building_it_meets() {
        let mut s = base();
        // The factories stand at x = 10 and 40, 8 m wide, their main roofs 5 m above y = 2.
        let hit = |s: &Snapshot, from: Vec3, to: Vec3| building_hit(&flat(), s, from, to - from).map(|b| b.owner);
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

    fn copies(list: &DrawList, model: Model) -> &[ModelInstance] {
        list.by_model().get(model as usize).map_or(&[], |v| v)
    }

    #[test]
    fn buildings_wear_their_owners_colour_and_doors_face_the_enemy() {
        let (mut out, t) = (DrawList::default(), flat());
        draw_structures(&base(), &t, 0.0, |e| e.index() == 5, &mut out);
        let both = copies(&out, Model::Factory);
        assert_eq!(both.len(), 2);
        for (i, b) in both.iter().enumerate() {
            assert_eq!(b.team[..3], OWNER_COLORS[i]);
            // The third column is where the model's front, +z, ends up.
            let front = Vec3::from_array(b.rows.map(|r| r[2]));
            assert!((front - Vec3::X * [1.0, -1.0][i]).length() < 1e-5, "{front}");
        }
        assert_eq!((both[0].tint[3], both[1].tint), (0.0, SELECTED_TINT));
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
        let (mut s, t) = (base(), flat());
        let mut height = |built: f32| {
            s.buildings[0].built = built;
            let mut out = DrawList::default();
            draw_structures(&s, &t, 0.0, |_| false, &mut out);
            copies(&out, Model::Factory)[0].position().y
        };
        let (start, half, done) = (height(0.0), height(0.5), height(1.0));
        assert!(start < half && half < done, "{start} {half} {done}");
        assert_eq!(done, 2.0, "finished, it stands on the ground");
        let full = models::building_full_height(BuildingKind::Factory);
        assert!(start + full > 2.0, "even a new site shows");
    }

    fn draw(prev: &Snapshot, cur: &Snapshot, alpha: f32, selected: impl Fn(Entity) -> bool) -> (DrawList, Vec<Vec3>) {
        let (mut out, mut centres) = (DrawList::default(), Vec::new());
        draw_units(prev, cur, alpha, &Poses::default(), &view(&world()), selected, &mut out, &mut centres);
        (out, centres)
    }

    #[test]
    fn interpolation_blends_matching_units_and_places_new_ones() {
        let prev = snapshot(&[(0, 0.0), (2, 10.0), (3, 20.0)]);
        let cur = snapshot(&[(0, 4.0), (1, 7.0), (3, 30.0)]);
        let (out, centres) = draw(&prev, &cur, 0.25, |_| false);
        assert_eq!(centres.iter().map(|c| c.x).collect::<Vec<_>>(), [1.0, 7.0, 22.5]);
        let drawn: Vec<f32> = out.figures(Figure::Rifleman as u32).map(|f| f.position.x).collect();
        assert_eq!(drawn, [1.0, 7.0, 22.5]);
    }

    #[test]
    fn only_selected_units_get_a_ring() {
        let cur = snapshot(&[(0, 10.0), (1, 14.0)]);
        let (out, _) = draw(&cur, &cur, 1.0, |e| e.index() == 1);
        let rings: Vec<f32> = copies(&out, Model::Ring).iter().map(|i| i.position().x).collect();
        assert_eq!(rings, [14.0]);
    }

    #[test]
    fn a_tanks_gun_follows_its_aim_and_slides_back_when_it_fires() {
        let muzzle = |aim: f32, recoil: f32| {
            let pose = Pose { aim, recoil, ..Pose::default() };
            let look = Look { team: [0.0; 3], tint: [0.0; 4], seed: 0.0, moved: Affine3A::IDENTITY, limp: 0.0 };
            let (figure, bones) = posed(UnitKind::Tank, Vec3::ZERO, Quat::IDENTITY, &pose, &look).unwrap();
            figure.skeleton().spot("muzzle", &bones)
        };
        let (ahead, right) = (muzzle(0.0, 0.0), muzzle(FRAC_PI_2, 0.0));
        assert!(ahead.z > 2.0 && ahead.x.abs() < 1e-3, "{ahead}");
        assert!(right.x > 2.0 && right.z.abs() < 0.5, "{right}");
        assert!(muzzle(0.0, 1.0).z < ahead.z - 0.2);
    }
}
