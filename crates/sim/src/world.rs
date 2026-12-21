//! The simulated world and its tick.

use crate::nav::{FlowField, NavGrid, UNREACHABLE};
use crate::{Command, Order, PlayerId, TICK_DT, Terrain};
use im_core::{FVec2, Fixed, Pcg32, StateHasher};
use im_ecs::{Entities, Entity, Storage};
use std::collections::BTreeMap;

/// Players in a match. Two for now: the local player and one opponent.
pub const PLAYERS: PlayerId = 2;

#[derive(Clone, Debug)]
pub struct SimConfig {
    pub seed: u64,
    pub units_per_player: u32,
    pub terrain_cells: u32,
    pub cell_size: Fixed,
}

impl Default for SimConfig {
    /// A 512 m map with two armies of 500: the Phase 2 test scene.
    fn default() -> Self {
        SimConfig { seed: 1, units_per_player: 500, terrain_cells: 256, cell_size: Fixed::from_int(2) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mover {
    pub target: FVec2,
    /// Top speed, metres per second.
    pub speed: Fixed,
    /// Speed for the current order: the group's slowest member, so a
    /// formation arrives together instead of stringing out.
    pub pace: Fixed,
    /// False once the unit has arrived or been stopped.
    pub moving: bool,
    /// The flow field leading to `target`, shared by the units given the same order.
    pub field: Option<FieldId>,
    /// Whether the straight line to `target` was clear when last checked.
    pub direct: bool,
    /// Closest the unit has come to `target` on this order, and ticks since it got closer.
    pub closest: Fixed,
    pub stalled: u16,
}

/// Names a flow field in the world. Ids are never reused within a match.
pub type FieldId = u32;

/// Units are kept this far from the map edge.
const EDGE_MARGIN: Fixed = Fixed::from_int(4);
/// Gap between units in a starting army.
const SPAWN_SPACING: Fixed = Fixed::from_ratio(5, 2);
/// Gap between units in a move formation.
const FORMATION_SPACING: Fixed = Fixed::from_int(2);
/// Edge length of a unit's placeholder cube.
const UNIT_SIZE: f32 = 1.2;
/// Units closer than this push each other apart.
const SEPARATION: Fixed = Fixed::from_ratio(7, 5);
/// Fraction of an overlap each unit of a pair moves away per tick. Below one
/// half, so crowds settle over a few ticks instead of jittering.
const SEPARATION_PUSH: Fixed = Fixed::from_ratio(1, 4);
/// Ticks between a moving unit's checks for a straight path to its target.
/// Units take turns by index, so a big order spreads its checks out.
const LINE_CHECK_INTERVAL: u64 = 10;
/// Most separation passes run on a new world before the first tick.
const SETTLE_PASSES: u32 = 200;
/// A unit this close to its target that has stopped getting closer for
/// `STALL_TICKS` counts as arrived: someone is standing on its spot.
const NEAR_ENOUGH: Fixed = Fixed::from_int(3);
const STALL_TICKS: u16 = 20;
const MIN_SPEED: Fixed = Fixed::from_int(3);
const MAX_SPEED: Fixed = Fixed::from_int(8);

pub struct World {
    tick: u64,
    rng: Pcg32,
    terrain: Terrain,
    nav: NavGrid,
    fields: BTreeMap<FieldId, FlowField>,
    next_field: FieldId,
    entities: Entities,
    positions: Storage<FVec2>,
    movers: Storage<Mover>,
    owners: Storage<PlayerId>,
    /// Scratch space for separation, kept to avoid reallocating every tick.
    scratch: Separation,
}

#[derive(Default)]
struct Separation {
    units: Vec<(Entity, FVec2)>,
    /// Units sorted by the nav cell they stand in: cell `c` holds
    /// `order[start[c]..start[c + 1]]`.
    start: Vec<u32>,
    order: Vec<u32>,
    pushes: Vec<FVec2>,
}

impl World {
    pub fn new(config: &SimConfig) -> World {
        let terrain = Terrain::generate(config.seed, config.terrain_cells, config.cell_size);
        World::with_terrain(config, terrain)
    }

    /// A world on the given terrain; `config`'s terrain fields are ignored.
    pub fn with_terrain(config: &SimConfig, terrain: Terrain) -> World {
        let nav = NavGrid::new(&terrain);
        let mut world = World {
            tick: 0,
            rng: Pcg32::from_seed(config.seed),
            terrain,
            nav,
            fields: BTreeMap::new(),
            next_field: 0,
            scratch: Separation::default(),
            entities: Entities::new(),
            positions: Storage::new(),
            movers: Storage::new(),
            owners: Storage::new(),
        };
        let size = world.terrain.size();
        for player in 0..PLAYERS {
            // Armies face each other across the map: player 0 in the west, player 1 in the east.
            let x = if player == 0 { size * Fixed::from_ratio(1, 5) } else { size * Fixed::from_ratio(4, 5) };
            let centre = FVec2::new(x, size * Fixed::HALF);
            let count = config.units_per_player as usize;
            for slot in 0..count {
                let e = world.entities.spawn();
                let jitter =
                    FVec2::new(world.rng.range(-Fixed::HALF, Fixed::HALF), world.rng.range(-Fixed::HALF, Fixed::HALF));
                let at =
                    world.walkable_spot(world.clamp_to_map(centre + grid_offset(slot, count, SPAWN_SPACING) + jitter));
                let speed = world.rng.range(MIN_SPEED, MAX_SPEED);
                world.positions.insert(e, at);
                world.movers.insert(
                    e,
                    Mover {
                        target: at,
                        speed,
                        pace: speed,
                        moving: false,
                        field: None,
                        direct: false,
                        closest: Fixed::ZERO,
                        stalled: 0,
                    },
                );
                world.owners.insert(e, player);
            }
        }
        // Spawns moved off cliffs can land on top of each other; let them
        // spread out now so nothing shuffles once the match starts.
        for _ in 0..SETTLE_PASSES {
            if !world.separate() {
                break;
            }
        }
        world
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn terrain(&self) -> &Terrain {
        &self.terrain
    }

    pub fn nav(&self) -> &NavGrid {
        &self.nav
    }

    /// Flow fields still in use by some unit.
    pub fn field_count(&self) -> usize {
        self.fields.len()
    }

    /// Live units in index order.
    pub fn units(&self) -> Vec<Entity> {
        self.entities.iter().collect()
    }

    pub fn position(&self, e: Entity) -> Option<FVec2> {
        self.positions.get(e).copied()
    }

    pub fn mover(&self, e: Entity) -> Option<Mover> {
        self.movers.get(e).copied()
    }

    pub fn owner(&self, e: Entity) -> Option<PlayerId> {
        self.owners.get(e).copied()
    }

    /// Advances one tick: applies `commands` in order, then runs the systems.
    pub fn step(&mut self, commands: &[Command]) {
        for command in commands {
            self.apply(command);
        }
        self.move_units();
        self.separate();
        self.tick += 1;
    }

    fn apply(&mut self, command: &Command) {
        // Units that died after the order was issued, and units the player does
        // not own, are skipped: the first is normal under lockstep, the second
        // would be a cheat or a bug.
        let owned = |world: &World, units: &[Entity]| -> Vec<Entity> {
            units.iter().copied().filter(|e| world.owners.get(*e) == Some(&command.player)).collect()
        };
        match &command.order {
            Order::MoveTo { units, target } => {
                let units = owned(self, units);
                if units.is_empty() {
                    return;
                }
                let target = self.walkable_spot(self.clamp_to_map(*target));
                let mut field = FlowField::build(&self.nav, self.nav.cell_at(target));
                // If the target can't be reached from where the group's first unit
                // stands (a sealed plateau, say), go to the nearest place that can.
                let lead = units.iter().find_map(|e| self.positions.get(*e)).map(|p| self.nav.cell_at(*p));
                let target = match lead {
                    Some(lead) if field.cost(lead) == UNREACHABLE => {
                        let from_lead = FlowField::build(&self.nav, lead);
                        let reachable = |c: u32| from_lead.cost(c) != UNREACHABLE;
                        match self.nav.nearest(self.nav.cell_at(target), reachable) {
                            Some(c) => {
                                field = FlowField::build(&self.nav, c);
                                self.nav.centre(c)
                            }
                            None => target,
                        }
                    }
                    _ => target,
                };
                let id = self.next_field;
                self.next_field += 1;
                let pace = units.iter().filter_map(|e| self.movers.get(*e)).map(|m| m.speed).min().unwrap_or(MIN_SPEED);
                for (slot, e) in units.iter().enumerate() {
                    let offset = grid_offset(slot, units.len(), FORMATION_SPACING);
                    let spot = self.formation_spot(target, offset);
                    let Some(&here) = self.positions.get(*e) else { continue };
                    let direct = self.nav.line_clear(here, spot);
                    if let Some(mover) = self.movers.get_mut(*e) {
                        *mover = Mover {
                            target: spot,
                            pace,
                            moving: true,
                            field: Some(id),
                            direct,
                            closest: Fixed::MAX,
                            stalled: 0,
                            ..*mover
                        };
                    }
                }
                self.fields.insert(id, field);
                self.drop_unused_fields();
            }
            Order::Stop { units } => {
                for e in owned(self, units) {
                    let here = self.positions.get(e).copied();
                    if let (Some(mover), Some(here)) = (self.movers.get_mut(e), here) {
                        *mover = Mover { target: here, moving: false, field: None, direct: false, ..*mover };
                    }
                }
                self.drop_unused_fields();
            }
        }
    }

    fn drop_unused_fields(&mut self) {
        let mut used: Vec<FieldId> = self.movers.iter().filter_map(|(_, m)| m.field).collect();
        used.sort_unstable();
        used.dedup();
        self.fields.retain(|id, _| used.binary_search(id).is_ok());
    }

    /// Where a formation slot `offset` from `target` goes. Units find their
    /// way to `target` by flow field and walk the last stretch straight, so a
    /// slot needs a clear straight line from `target`; one behind a cliff is
    /// pulled in towards `target` until it has one.
    fn formation_spot(&self, target: FVec2, offset: FVec2) -> FVec2 {
        const SHRINK: [i32; 4] = [4, 3, 2, 1];
        SHRINK
            .iter()
            .map(|&q| self.clamp_to_map(target + offset * Fixed::from_ratio(q, 4)))
            .find(|&spot| self.nav.line_clear(target, spot))
            .unwrap_or(target)
    }

    /// `p` if a unit can stand there, else the centre of the nearest cell it can.
    fn walkable_spot(&self, p: FVec2) -> FVec2 {
        let cell = self.nav.cell_at(p);
        if !self.nav.is_blocked(cell) {
            return p;
        }
        self.nav.nearest_walkable(cell).map_or(p, |c| self.nav.centre(c))
    }

    /// Moves each moving unit one tick along its way: straight at its target
    /// when the line is clear, otherwise down its flow field.
    fn move_units(&mut self) {
        let bounds = self.bounds();
        let World { movers, positions, nav, fields, tick, .. } = self;
        let mut finished = false;
        for (e, mover) in movers.iter_mut() {
            if !mover.moving {
                continue;
            }
            let Some(pos) = positions.get_mut(e) else { continue };
            let step = mover.pace * TICK_DT;
            let distance = (mover.target - *pos).length();
            if distance < mover.closest {
                mover.closest = distance;
                mover.stalled = 0;
            } else {
                mover.stalled = mover.stalled.saturating_add(1);
            }
            let blocked_in = distance < NEAR_ENOUGH && mover.stalled >= STALL_TICKS;
            if distance <= step || blocked_in {
                if nav.is_walkable(mover.target) {
                    *pos = mover.target;
                }
                *mover = Mover { moving: false, field: None, direct: false, ..*mover };
                finished = true;
                continue;
            }
            let cell = nav.cell_at(*pos);
            let field = mover.field.and_then(|id| fields.get(&id));
            if field.is_some_and(|f| f.cost(cell) == UNREACHABLE) {
                // Cut off from the target, for instance in another valley from the
                // rest of the group: give up.
                *mover = Mover { moving: false, field: None, direct: false, ..*mover };
                finished = true;
                continue;
            }
            if (*tick + e.index() as u64).is_multiple_of(LINE_CHECK_INTERVAL) {
                mover.direct = nav.line_clear(*pos, mover.target);
            }
            let aim = if mover.direct {
                mover.target
            } else {
                match field {
                    // Aim at the next cell, keeping the unit's offset within its
                    // cell, so a crowd walks parallel lanes instead of one file. Near
                    // a cliff the offset could clip it, so aim at the centre instead.
                    Some(field) => field.next(nav, cell).map_or(mover.target, |n| {
                        let lane = nav.centre(n) + (*pos - nav.centre(cell));
                        if nav.is_walkable(lane) { lane } else { nav.centre(n) }
                    }),
                    None => mover.target,
                }
            };
            let to_aim = aim - *pos;
            let d = to_aim.length();
            if d > Fixed::ZERO {
                *pos = slide(nav, bounds, *pos, to_aim * (step.min(d) / d));
            }
        }
        if finished {
            self.drop_unused_fields();
        }
    }

    /// Pushes apart units standing closer than `SEPARATION`, so crowds spread
    /// out instead of stacking. Every pair is visited once, in index order.
    /// Returns whether any unit moved.
    fn separate(&mut self) -> bool {
        let bounds = self.bounds();
        let World { entities, positions, nav, scratch, .. } = self;
        let s = scratch;
        s.units.clear();
        s.units.extend(entities.iter().filter_map(|e| Some((e, *positions.get(e)?))));
        let cells = nav.len();
        s.start.clear();
        s.start.resize(cells + 1, 0);
        for (_, p) in &s.units {
            s.start[nav.cell_at(*p) as usize + 1] += 1;
        }
        for c in 0..cells {
            s.start[c + 1] += s.start[c];
        }
        s.order.clear();
        s.order.resize(s.units.len(), 0);
        let mut fill = s.start.clone();
        for (i, (_, p)) in s.units.iter().enumerate() {
            let c = nav.cell_at(*p) as usize;
            s.order[fill[c] as usize] = i as u32;
            fill[c] += 1;
        }
        s.pushes.clear();
        s.pushes.resize(s.units.len(), FVec2::ZERO);
        let n = nav.cells() as i64;
        let min_d2 = SEPARATION * SEPARATION;
        for a in 0..s.units.len() {
            let pa = s.units[a].1;
            let ca = nav.cell_at(pa) as i64;
            let (ci, cj) = (ca % n, ca / n);
            for j in (cj - 1).max(0)..=(cj + 1).min(n - 1) {
                for i in (ci - 1).max(0)..=(ci + 1).min(n - 1) {
                    let c = (j * n + i) as usize;
                    for &b in &s.order[s.start[c] as usize..s.start[c + 1] as usize] {
                        let b = b as usize;
                        if b <= a {
                            continue;
                        }
                        let d = s.units[b].1 - pa;
                        let d2 = d.length_squared();
                        if d2 >= min_d2 {
                            continue;
                        }
                        let dist = d2.sqrt();
                        // Two units on the same spot split east–west.
                        let normal = if dist > Fixed::ZERO {
                            d * (Fixed::ONE / dist)
                        } else {
                            FVec2::new(Fixed::ONE, Fixed::ZERO)
                        };
                        let push = normal * ((SEPARATION - dist) * SEPARATION_PUSH);
                        s.pushes[a] = s.pushes[a] - push;
                        s.pushes[b] += push;
                    }
                }
            }
        }
        let mut moved = false;
        for (i, (e, p)) in s.units.iter().enumerate() {
            if s.pushes[i] != FVec2::ZERO
                && let Some(pos) = positions.get_mut(*e)
            {
                *pos = slide(nav, bounds, *p, s.pushes[i]);
                moved |= *pos != *p;
            }
        }
        moved
    }

    fn bounds(&self) -> (FVec2, FVec2) {
        let far = self.terrain.size() - EDGE_MARGIN;
        (FVec2::new(EDGE_MARGIN, EDGE_MARGIN), FVec2::new(far, far))
    }

    fn clamp_to_map(&self, p: FVec2) -> FVec2 {
        let (lo, hi) = self.bounds();
        p.clamp(lo, hi)
    }

    /// A hash of everything that can change. Peers compare it each tick to detect desyncs.
    pub fn state_hash(&self) -> u64 {
        let mut h = StateHasher::new();
        h.write_u64(self.tick);
        let (state, inc) = self.rng.raw_state();
        h.write_u64(state);
        h.write_u64(inc);
        // Fields are rebuilt from their orders, so their ids say all that matters.
        h.write_u32(self.next_field);
        h.write_u64(self.entities.len() as u64);
        for e in self.entities.iter() {
            h.write_u32(e.index());
            h.write_u32(e.generation());
            if let Some(p) = self.positions.get(e) {
                h.write_fvec2(*p);
            }
            if let Some(m) = self.movers.get(e) {
                h.write_fvec2(m.target);
                h.write_fixed(m.speed);
                h.write_fixed(m.pace);
                h.write_u8(m.moving as u8);
                h.write_u32(m.field.unwrap_or(FieldId::MAX));
                h.write_u8(m.direct as u8);
                h.write_fixed(m.closest);
                h.write_u32(m.stalled as u32);
            }
            if let Some(o) = self.owners.get(e) {
                h.write_u8(*o);
            }
        }
        h.finish()
    }

    /// What the renderer needs from this tick, with units in index order.
    pub fn snapshot(&self, out: &mut Snapshot) {
        out.tick = self.tick;
        out.units.clear();
        for e in self.entities.iter() {
            let Some(p) = self.positions.get(e) else { continue };
            let ground = self.terrain.height_at(*p).to_f32();
            out.units.push(UnitView {
                entity: e,
                position: [p.x.to_f32(), ground + UNIT_SIZE / 2.0, p.y.to_f32()],
                size: UNIT_SIZE,
                owner: self.owners.get(e).copied().unwrap_or(0),
            });
        }
    }
}

/// `pos` moved by `delta`, kept on the map and off blocked cells. If the full
/// move is blocked it tries each axis alone, so units slide along cliffs.
fn slide(nav: &NavGrid, bounds: (FVec2, FVec2), pos: FVec2, delta: FVec2) -> FVec2 {
    let full = (pos + delta).clamp(bounds.0, bounds.1);
    [full, FVec2::new(full.x, pos.y), FVec2::new(pos.x, full.y)]
        .into_iter()
        .find(|p| nav.is_walkable(*p))
        .unwrap_or(pos)
}

/// Offset of slot `slot` of `count` in a square grid of `spacing` centred on the origin.
fn grid_offset(slot: usize, count: usize, spacing: Fixed) -> FVec2 {
    let columns = (Fixed::from_int(count as i32).sqrt().floor_int() as usize).max(1);
    let columns = if columns * columns < count { columns + 1 } else { columns };
    let (col, row) = ((slot % columns) as i32, (slot / columns) as i32);
    let rows = count.div_ceil(columns) as i32;
    let half = |n: i32| Fixed::from_ratio(n - 1, 2);
    FVec2::new((Fixed::from_int(col) - half(columns as i32)) * spacing, (Fixed::from_int(row) - half(rows)) * spacing)
}

/// One unit as the renderer sees it. Floats are for display only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitView {
    pub entity: Entity,
    /// Centre of the unit in world space: `x` east, `y` up, `z` south.
    pub position: [f32; 3],
    pub size: f32,
    pub owner: PlayerId,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub tick: u64,
    pub units: Vec<UnitView>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formation_is_centred_and_spaced() {
        let offsets: Vec<FVec2> = (0..4).map(|s| grid_offset(s, 4, FORMATION_SPACING)).collect();
        assert_eq!(
            offsets,
            vec![FVec2::from_ints(-1, -1), FVec2::from_ints(1, -1), FVec2::from_ints(-1, 1), FVec2::from_ints(1, 1)]
        );
        assert_eq!(grid_offset(0, 1, FORMATION_SPACING), FVec2::ZERO);
    }

    #[test]
    fn formation_slots_are_distinct_for_awkward_counts() {
        for count in [2, 3, 5, 7, 10, 99] {
            let mut seen: Vec<FVec2> = (0..count).map(|s| grid_offset(s, count, FORMATION_SPACING)).collect();
            seen.sort_by_key(|v| (v.x, v.y));
            seen.dedup();
            assert_eq!(seen.len(), count, "count {count}");
        }
    }
}
