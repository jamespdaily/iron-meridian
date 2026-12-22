//! The simulated world and its tick.

mod construction;
mod economy;
mod territory;

pub use construction::{BUILD_RADIUS, FIELD_REBUILDS_PER_TICK, Refusal};
pub use economy::faces_east;
pub use economy::{
    Building, BuildingKind, CARGO, DEPOSIT_CRUDE, Deposit, Harvester, Job, LOAD_TICKS, QUEUE_LIMIT, Queued, REACH,
    START_FUEL, START_TRUCKS, UnitKind, UnitStats,
};
pub use territory::{
    BASE_SUPPLY, CAPTURE_RADIUS, CAPTURE_TICKS, COMMAND_INTERVAL, CapturePoint, START_COMMAND, SUPPLY_PER_POINT,
};

use crate::grid::CellIndex;
use crate::nav::{FlowField, NavGrid, UNREACHABLE};
use crate::{Command, Order, PlayerId, TICK_DT, Terrain};
use im_core::{FVec2, Fixed, Pcg32, StateHasher};
use im_ecs::{Entities, Entity, Storage};
use std::collections::{BTreeMap, BTreeSet};

/// Players in a match. Two for now: the local player and one opponent.
pub const PLAYERS: PlayerId = 2;

#[derive(Clone, Debug)]
pub struct SimConfig {
    pub seed: u64,
    pub units_per_player: u32,
    /// Tanks standing in front of each army.
    pub tanks_per_player: u32,
    pub terrain_cells: u32,
    pub cell_size: Fixed,
    /// Give each player a base (buildings, trucks, fuel) and put deposits on the map.
    pub bases: bool,
}

impl Default for SimConfig {
    /// A 512 m map with two armies of 500: the Phase 2 test scene.
    fn default() -> Self {
        SimConfig {
            seed: 1,
            units_per_player: 500,
            tanks_per_player: 0,
            terrain_cells: 256,
            cell_size: Fixed::from_int(2),
            bases: false,
        }
    }
}

impl SimConfig {
    /// A match: a base and a small army each on a 512 m map.
    pub fn skirmish() -> SimConfig {
        SimConfig { units_per_player: 8, bases: true, ..SimConfig::default() }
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
    /// Fight enemies met on the way instead of walking past them.
    pub attack_move: bool,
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

/// A unit's health and gun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Soldier {
    pub health: i32,
    /// Ticks until the gun can fire again.
    pub cooldown: u16,
    pub target: Option<Entity>,
    /// The target was given by an Attack order: chase it anywhere until it dies.
    pub ordered: bool,
    /// What the unit is doing about its target this tick.
    pub stance: Stance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stance {
    /// No target in reach: movement carries on as ordered.
    Free,
    /// Target in range: stand and shoot.
    Firing,
    /// Target out of range: close in on its position.
    Chasing(FVec2),
}

/// A shot fired this tick, for drawing. Hits land the tick they are fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    pub by: Entity,
    pub from: FVec2,
    pub to: FVec2,
}

/// The rifleman's stats, which the starting armies are made of.
pub const MAX_HEALTH: i32 = UnitKind::Rifleman.stats().health;
pub const DAMAGE: i32 = UnitKind::Rifleman.stats().damage;
pub const WEAPON_RANGE: Fixed = UnitKind::Rifleman.stats().range;
/// Ticks between shots: one a second.
pub const COOLDOWN: u16 = UnitKind::Rifleman.stats().cooldown;
/// How far an attack-moving unit looks for enemies to fight.
pub const ACQUIRE_RANGE: Fixed = Fixed::from_int(20);
/// Cell size of the grid used to find nearby enemies.
const SEARCH_CELL: Fixed = Fixed::from_int(8);

/// Units are kept this far from the map edge.
const EDGE_MARGIN: Fixed = Fixed::from_int(4);
/// Gap between tanks in a starting army, and how far in front of it they stand.
const TANK_SPACING: Fixed = Fixed::from_int(6);
const TANKS_AHEAD: Fixed = Fixed::from_int(24);
/// Gap between units in a starting army.
const SPAWN_SPACING: Fixed = Fixed::from_ratio(5, 2);
/// Gap between units in a move formation of units no bigger than a rifleman.
const FORMATION_SPACING: Fixed = Fixed::from_int(2);
/// Units push each other apart until this much clear ground is left between them.
const SEPARATION_GAP: Fixed = Fixed::from_ratio(1, 5);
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
/// Terrains tried for a match before settling for one that isn't connected,
/// and the step between their seeds. About one in thirty needs a second try.
const TERRAIN_ATTEMPTS: u64 = 16;
const TERRAIN_RETRY: u64 = 0x9e37_79b9_7f4a_7c15;
const MIN_SPEED: Fixed = Fixed::from_int(3);
const MAX_SPEED: Fixed = Fixed::from_int(8);

pub struct World {
    tick: u64,
    rng: Pcg32,
    terrain: Terrain,
    nav: NavGrid,
    fields: BTreeMap<FieldId, FlowField>,
    next_field: FieldId,
    /// Fields built before the map last changed, waiting to be rebuilt.
    stale_fields: BTreeSet<FieldId>,
    entities: Entities,
    positions: Storage<FVec2>,
    movers: Storage<Mover>,
    owners: Storage<PlayerId>,
    soldiers: Storage<Soldier>,
    kinds: Storage<UnitKind>,
    harvesters: Storage<Harvester>,
    /// Buildings have an owner but no position or mover: they are not units.
    buildings: Storage<Building>,
    deposits: Storage<Deposit>,
    points: Storage<CapturePoint>,
    fuel: [i32; PLAYERS as usize],
    command: [i32; PLAYERS as usize],
    /// Players have bases, so losing the headquarters loses the match.
    bases: bool,
    /// Shots fired on the last tick.
    shots: Vec<Shot>,
    scratch: Scratch,
}

/// Working space rebuilt every tick, kept to avoid reallocating. Not part of
/// the world's state.
struct Scratch {
    /// Live units with positions, in index order, and their positions.
    units: Vec<Entity>,
    points: Vec<FVec2>,
    pushes: Vec<FVec2>,
    /// Units by nav cell, for separation.
    crowd: CellIndex,
    /// Units by coarser cells, for finding enemies.
    search: CellIndex,
}

impl World {
    pub fn new(config: &SimConfig) -> World {
        let generate = |attempt: u64| {
            let seed = config.seed.wrapping_add(attempt.wrapping_mul(TERRAIN_RETRY));
            World::with_terrain(config, Terrain::generate(seed, config.terrain_cells, config.cell_size))
        };
        // Cliffs sometimes cut a base or a deposit off, which can leave a match
        // nobody can win. Try other terrain until everything connects.
        let mut world = generate(0);
        for attempt in 1..TERRAIN_ATTEMPTS {
            if world.is_connected() {
                break;
            }
            world = generate(attempt);
        }
        world
    }

    /// Whether armies can walk between everything that matters in a match:
    /// every unit, building, deposit and capture point. True without bases.
    pub fn is_connected(&self) -> bool {
        let Some(hq) = self.hq(0).and_then(|e| self.buildings.get(e)) else { return true };
        let Some(field) = self.fields.get(&hq.dock_field) else { return true };
        let reached = |p: FVec2| field.cost(self.nav.cell_at(p)) != UNREACHABLE;
        self.positions.iter().all(|(_, p)| reached(*p))
            && self.buildings.iter().all(|(_, b)| reached(b.dock) && reached(b.rally))
            && self.deposits.iter().all(|(_, d)| reached(d.at))
            && self.points.iter().all(|(_, p)| reached(p.at))
    }

    /// A world on the given terrain; `config`'s terrain fields are ignored.
    pub fn with_terrain(config: &SimConfig, terrain: Terrain) -> World {
        let nav = NavGrid::new(&terrain);
        let size = terrain.size();
        let search_side = (size / SEARCH_CELL).floor_int() as u32 + 1;
        let scratch = Scratch {
            units: Vec::new(),
            points: Vec::new(),
            pushes: Vec::new(),
            crowd: CellIndex::new(terrain.cells(), terrain.cell_size()),
            search: CellIndex::new(search_side, SEARCH_CELL),
        };
        let mut world = World {
            tick: 0,
            rng: Pcg32::from_seed(config.seed),
            terrain,
            nav,
            fields: BTreeMap::new(),
            next_field: 0,
            stale_fields: BTreeSet::new(),
            entities: Entities::new(),
            positions: Storage::new(),
            movers: Storage::new(),
            owners: Storage::new(),
            soldiers: Storage::new(),
            kinds: Storage::new(),
            harvesters: Storage::new(),
            buildings: Storage::new(),
            deposits: Storage::new(),
            points: Storage::new(),
            fuel: [0; PLAYERS as usize],
            command: [0; PLAYERS as usize],
            bases: config.bases,
            shots: Vec::new(),
            scratch,
        };
        if config.bases {
            world.place_bases();
        }
        for player in 0..PLAYERS {
            // Armies face each other across the map: player 0 in the west, player 1 in the east.
            let x = if player == 0 { size * Fixed::from_ratio(1, 5) } else { size * Fixed::from_ratio(4, 5) };
            let centre = FVec2::new(x, size * Fixed::HALF);
            let count = config.units_per_player as usize;
            for slot in 0..count {
                let jitter =
                    FVec2::new(world.rng.range(-Fixed::HALF, Fixed::HALF), world.rng.range(-Fixed::HALF, Fixed::HALF));
                let at =
                    world.walkable_spot(world.clamp_to_map(centre + grid_offset(slot, count, SPAWN_SPACING) + jitter));
                // The test scene mixes speeds to exercise group pace; a match uses the unit's own.
                let speed =
                    if config.bases { UnitKind::Rifleman.stats().speed } else { world.rng.range(MIN_SPEED, MAX_SPEED) };
                world.spawn_unit(player, UnitKind::Rifleman, at, speed);
            }
            let ahead = if player == 0 { TANKS_AHEAD } else { -TANKS_AHEAD };
            let count = config.tanks_per_player as usize;
            for slot in 0..count {
                let at = centre + FVec2::new(ahead, Fixed::ZERO) + grid_offset(slot, count, TANK_SPACING);
                let at = world.walkable_spot(world.clamp_to_map(at));
                world.spawn_unit(player, UnitKind::Tank, at, UnitKind::Tank.stats().speed);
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

    /// Live units in index order. Buildings and deposits are not units.
    pub fn units(&self) -> Vec<Entity> {
        self.entities.iter().filter(|e| self.positions.contains(*e)).collect()
    }

    pub fn is_alive(&self, e: Entity) -> bool {
        self.entities.is_alive(e)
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

    pub fn soldier(&self, e: Entity) -> Option<Soldier> {
        self.soldiers.get(e).copied()
    }

    pub fn kind(&self, e: Entity) -> Option<UnitKind> {
        self.kinds.get(e).copied()
    }

    pub fn harvester(&self, e: Entity) -> Option<Harvester> {
        self.harvesters.get(e).copied()
    }

    pub fn building(&self, e: Entity) -> Option<&Building> {
        self.buildings.get(e)
    }

    /// `player`'s buildings in index order.
    pub fn buildings_of(&self, player: PlayerId) -> Vec<Entity> {
        self.entities.iter().filter(|e| self.buildings.get(*e).is_some_and(|b| b.owner == player)).collect()
    }

    /// Deposits with crude left, in index order.
    pub fn deposits(&self) -> Vec<(Entity, Deposit)> {
        self.entities.iter().filter_map(|e| Some((e, *self.deposits.get(e)?))).collect()
    }

    pub fn fuel(&self, player: PlayerId) -> i32 {
        self.fuel[player as usize]
    }

    /// Shots fired on the last tick.
    pub fn shots(&self) -> &[Shot] {
        &self.shots
    }

    /// Live units `player` owns, trucks included.
    pub fn army_size(&self, player: PlayerId) -> usize {
        self.soldiers.iter().filter(|(e, _)| self.owners.get(*e) == Some(&player)).count()
    }

    /// Whether `player` is still in the match: its headquarters stands or, in
    /// a battle without bases, it has units left.
    pub fn is_standing(&self, player: PlayerId) -> bool {
        if self.bases { self.hq(player).is_some() } else { self.army_size(player) > 0 }
    }

    /// The last player standing, once every other is beaten.
    pub fn winner(&self) -> Option<PlayerId> {
        let mut standing = (0..PLAYERS).filter(|p| self.is_standing(*p));
        match (standing.next(), standing.next()) {
            (Some(p), None) => Some(p),
            _ => None,
        }
    }

    /// Whether the match is decided. With no [`World::winner`] it is a draw:
    /// the last two fell on the same tick.
    pub fn is_over(&self) -> bool {
        (0..PLAYERS).filter(|p| self.is_standing(*p)).count() < 2
    }

    /// Advances one tick: applies `commands` in order, then runs the systems.
    pub fn step(&mut self, commands: &[Command]) {
        for command in commands {
            self.apply(command);
        }
        self.refresh_fields();
        self.construct();
        self.fight();
        self.run_points();
        self.run_economy();
        self.move_units();
        self.separate();
        self.tick += 1;
    }

    fn apply(&mut self, command: &Command) {
        // Units that died after the order was issued, and units the player does
        // not own, are skipped: the first is normal under lockstep, the second
        // would be a cheat or a bug.
        if self.apply_production(command.player, &command.order) {
            return;
        }
        let owned = |world: &World, units: &[Entity]| -> Vec<Entity> {
            let mine = |e: &Entity| world.owners.get(*e) == Some(&command.player) && world.movers.contains(*e);
            units.iter().copied().filter(mine).collect()
        };
        match &command.order {
            Order::MoveTo { units, target } | Order::AttackMove { units, target } => {
                let units = owned(self, units);
                self.take_manual_control(&units);
                self.order_move(&units, *target, matches!(command.order, Order::AttackMove { .. }));
            }
            Order::Stop { units } => {
                let units = owned(self, units);
                self.take_manual_control(&units);
                for e in units {
                    let here = self.positions.get(e).copied();
                    if let (Some(mover), Some(here)) = (self.movers.get_mut(e), here) {
                        *mover = Mover {
                            target: here,
                            moving: false,
                            attack_move: false,
                            field: None,
                            direct: false,
                            ..*mover
                        };
                    }
                    self.drop_target(e);
                }
                self.drop_unused_fields();
            }
            Order::Attack { units, target } => {
                let enemy = self.owners.get(*target).is_some_and(|o| *o != command.player);
                let building = self.buildings.get(*target).map(|b| b.dock);
                if !enemy || (building.is_none() && !self.soldiers.contains(*target)) {
                    return;
                }
                let armed = |e: &Entity| self.kinds.get(*e).is_some_and(|k| k.armed());
                let units: Vec<Entity> = owned(self, units).into_iter().filter(armed).collect();
                // A building can be far off behind cliffs, but it stays put, so
                // walk there by flow field instead of chasing in a straight line.
                if let Some(door) = building {
                    self.order_move(&units, door, true);
                }
                for e in units {
                    if building.is_none()
                        && let Some(mover) = self.movers.get_mut(e)
                    {
                        *mover = Mover { moving: false, attack_move: false, field: None, direct: false, ..*mover };
                    }
                    if let Some(s) = self.soldiers.get_mut(e) {
                        *s = Soldier { target: Some(*target), ordered: true, ..*s };
                    }
                }
                self.drop_unused_fields();
            }
            Order::Produce { .. } | Order::CancelProduction { .. } | Order::SetRally { .. } | Order::Build { .. } => {
                unreachable!("handled by apply_production")
            }
        }
    }

    fn drop_target(&mut self, e: Entity) {
        if let Some(s) = self.soldiers.get_mut(e) {
            *s = Soldier { target: None, ordered: false, stance: Stance::Free, ..*s };
        }
    }

    fn order_move(&mut self, units: &[Entity], target: FVec2, attack_move: bool) {
        if units.is_empty() {
            return;
        }
        let target = self.walkable_spot(self.clamp_to_map(target));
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
        let spacing = formation_spacing(units.iter().filter_map(|e| self.kinds.get(*e)).copied());
        for (slot, e) in units.iter().enumerate() {
            let offset = grid_offset(slot, units.len(), spacing);
            let spot = self.formation_spot(target, offset);
            let Some(&here) = self.positions.get(*e) else { continue };
            let direct = self.nav.line_clear(here, spot);
            if let Some(mover) = self.movers.get_mut(*e) {
                *mover = Mover {
                    target: spot,
                    pace,
                    moving: true,
                    attack_move,
                    field: Some(id),
                    direct,
                    closest: Fixed::MAX,
                    stalled: 0,
                    ..*mover
                };
            }
            // A new order replaces any fight the unit was in.
            self.drop_target(*e);
        }
        self.fields.insert(id, field);
        self.drop_unused_fields();
    }

    fn drop_unused_fields(&mut self) {
        let mut used: Vec<FieldId> = self.movers.iter().filter_map(|(_, m)| m.field).collect();
        used.extend(self.pinned_fields());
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

    /// Lists live units and their positions in index order into the scratch space.
    fn gather_units(&mut self) {
        let World { entities, positions, scratch, .. } = self;
        scratch.units.clear();
        scratch.points.clear();
        for e in entities.iter() {
            if let Some(p) = positions.get(e) {
                scratch.units.push(e);
                scratch.points.push(*p);
            }
        }
    }

    /// Picks targets, fires, and removes the dead. Every unit decides from the
    /// same positions and all hits land together, so the order units are
    /// visited in never decides who wins a duel.
    fn fight(&mut self) {
        self.gather_units();
        let half_cell = self.nav_cell_size() * Fixed::HALF;
        let World {
            entities,
            positions,
            owners,
            movers,
            soldiers,
            kinds,
            harvesters,
            buildings,
            nav,
            shots,
            scratch,
            ..
        } = self;
        // Buildings are hit, and ranges to them measured, at the nearest point of their walls.
        let wall = |b: &Building, from: FVec2| {
            let half = half_cell * Fixed::from_int(b.kind.footprint() as i32);
            from.clamp(b.centre - FVec2::new(half, half), b.centre + FVec2::new(half, half))
        };
        let Scratch { units, points, search, .. } = scratch;
        search.rebuild(points);
        shots.clear();
        let mut hits: Vec<(Entity, i32)> = Vec::new();
        for (k, &e) in units.iter().enumerate() {
            let Some(s) = soldiers.get_mut(e) else { continue };
            let stats = kinds.get(e).map_or(UnitKind::Rifleman, |k| *k).stats();
            if stats.damage == 0 {
                continue;
            }
            let range = stats.range;
            let pos = points[k];
            let me = owners.get(e).copied();
            let mover = movers.get(e).copied();
            let attack_move = mover.is_some_and(|m| m.moving && m.attack_move);
            let idle = mover.is_none_or(|m| !m.moving);
            // Idle units shoot what comes into range; attack-moving units look further.
            let reach = if attack_move { ACQUIRE_RANGE.max(range) } else { range };
            let aim = |t: Entity| positions.get(t).copied().or_else(|| Some(wall(buildings.get(t)?, pos)));
            if let Some(t) = s.target {
                let keep = match (aim(t), owners.get(t)) {
                    (Some(tp), Some(o)) if Some(*o) != me && entities.is_alive(t) => {
                        s.ordered || (tp - pos).length_squared() <= reach * reach
                    }
                    _ => false,
                };
                if !keep {
                    s.target = None;
                    s.ordered = false;
                }
            }
            // Beyond gun range, only fight what can be walked straight to:
            // chasing an enemy up on a cliff would pin the unit below it.
            let reachable = |tp: FVec2| (tp - pos).length_squared() <= range * range || nav.line_clear(pos, tp);
            if !s.ordered && s.target.and_then(aim).is_some_and(|tp| !reachable(tp)) {
                s.target = None;
            }
            // Shooting a building never keeps a unit from an enemy that shoots back.
            let sieging = s.target.is_some_and(|t| buildings.contains(t));
            if (s.target.is_none() || (sieging && !s.ordered)) && (attack_move || idle) {
                let enemy = search
                    .near(pos, reach)
                    .map(|i| i as usize)
                    .filter(|&i| owners.get(units[i]).copied() != me)
                    .map(|i| ((points[i] - pos).length_squared(), units[i]))
                    .filter(|(d2, _)| *d2 <= reach * reach)
                    .min()
                    .map(|(_, t)| t)
                    .filter(|t| aim(*t).is_some_and(reachable));
                // Buildings only once in range: they stay put, so there is no chase.
                let building = || {
                    let in_range = |b: &Building| (wall(b, pos) - pos).length_squared();
                    buildings
                        .iter()
                        .filter(|(_, b)| Some(b.owner) != me)
                        .map(|(e, b)| (in_range(b), e))
                        .filter(|(d2, _)| *d2 <= range * range)
                        .min()
                        .map(|(_, t)| t)
                };
                s.target = enemy.or(s.target).or_else(building);
            }
            s.cooldown = s.cooldown.saturating_sub(1);
            s.stance = match s.target.and_then(|t| Some((t, aim(t)?))) {
                None => Stance::Free,
                Some((t, tp)) if (tp - pos).length_squared() <= range * range => {
                    if s.cooldown == 0 {
                        s.cooldown = stats.cooldown;
                        shots.push(Shot { by: e, from: pos, to: tp });
                        hits.push((t, if buildings.contains(t) { stats.siege } else { stats.damage }));
                    }
                    Stance::Firing
                }
                // On the way to a building it was told to destroy: keep to the path.
                Some((t, _)) if s.ordered && attack_move && buildings.contains(t) => Stance::Free,
                Some((_, tp)) if s.ordered || attack_move => Stance::Chasing(tp),
                Some(_) => {
                    s.target = None;
                    Stance::Free
                }
            };
        }
        for (t, damage) in hits {
            if let Some(s) = soldiers.get_mut(t) {
                s.health -= damage;
            } else if let Some(b) = buildings.get_mut(t) {
                b.health -= damage;
            }
        }
        let ruins: Vec<Entity> = entities.iter().filter(|e| buildings.get(*e).is_some_and(|b| b.health <= 0)).collect();
        let dead: Vec<Entity> =
            units.iter().copied().filter(|e| soldiers.get(*e).is_some_and(|s| s.health <= 0)).collect();
        for e in &dead {
            entities.despawn(*e);
            positions.remove(*e);
            movers.remove(*e);
            owners.remove(*e);
            soldiers.remove(*e);
            kinds.remove(*e);
            harvesters.remove(*e);
        }
        for e in ruins {
            self.destroy_building(e);
        }
        if !dead.is_empty() {
            self.drop_unused_fields();
        }
    }

    /// Moves each unit one tick: closing on its target if it is chasing one,
    /// holding still while firing, and otherwise along its ordered way, straight
    /// at its slot when the line is clear and down its flow field when not.
    fn move_units(&mut self) {
        let bounds = self.bounds();
        let World { movers, positions, soldiers, nav, fields, stale_fields, tick, .. } = self;
        let mut finished = false;
        for (e, mover) in movers.iter_mut() {
            let Some(pos) = positions.get_mut(e) else { continue };
            match soldiers.get(e).map(|s| s.stance) {
                Some(Stance::Firing) => continue,
                Some(Stance::Chasing(at)) => {
                    let to = at - *pos;
                    let d = to.length();
                    if d > Fixed::ZERO {
                        let step = (mover.speed * TICK_DT).min(d);
                        *pos = slide(nav, bounds, *pos, to * (step / d));
                    }
                    // Progress towards the slot starts afresh after the chase.
                    mover.closest = Fixed::MAX;
                    continue;
                }
                _ => {}
            }
            if !mover.moving {
                continue;
            }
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
                *mover = Mover { moving: false, attack_move: false, field: None, direct: false, ..*mover };
                finished = true;
                continue;
            }
            let cell = nav.cell_at(*pos);
            let field = mover.field.and_then(|id| fields.get(&id));
            let current = mover.field.is_some_and(|id| !stale_fields.contains(&id));
            if current && field.is_some_and(|f| f.cost(cell) == UNREACHABLE) {
                // Cut off from the target, for instance in another valley from the
                // rest of the group: give up.
                *mover = Mover { moving: false, attack_move: false, field: None, direct: false, ..*mover };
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

    /// Pushes apart units closer than their sizes allow, so crowds spread out
    /// instead of stacking and vehicles don't drive through each other. Every
    /// pair is visited once, in index order.
    /// Returns whether any unit moved.
    fn separate(&mut self) -> bool {
        self.gather_units();
        let bounds = self.bounds();
        let World { positions, kinds, nav, scratch, .. } = self;
        let Scratch { units, points, pushes, crowd, .. } = scratch;
        let sizes: Vec<Fixed> =
            units.iter().map(|e| kinds.get(*e).copied().unwrap_or(UnitKind::Rifleman).stats().size).collect();
        let largest = sizes.iter().copied().max().unwrap_or(Fixed::ZERO);
        crowd.rebuild(points);
        pushes.clear();
        pushes.resize(points.len(), FVec2::ZERO);
        for a in 0..points.len() {
            let pa = points[a];
            for b in crowd.near(pa, separation(sizes[a], largest)) {
                let b = b as usize;
                if b <= a {
                    continue;
                }
                let d = points[b] - pa;
                let d2 = d.length_squared();
                let apart = separation(sizes[a], sizes[b]);
                if d2 >= apart * apart {
                    continue;
                }
                let dist = d2.sqrt();
                // Two units on the same spot split east–west.
                let normal =
                    if dist > Fixed::ZERO { d * (Fixed::ONE / dist) } else { FVec2::new(Fixed::ONE, Fixed::ZERO) };
                let push = normal * ((apart - dist) * SEPARATION_PUSH);
                pushes[a] = pushes[a] - push;
                pushes[b] += push;
            }
        }
        let mut moved = false;
        for (k, e) in units.iter().enumerate() {
            if pushes[k] != FVec2::ZERO
                && let Some(pos) = positions.get_mut(*e)
            {
                let p = points[k];
                *pos = slide(nav, bounds, p, pushes[k]);
                moved |= *pos != p;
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
        for amount in self.fuel.iter().chain(&self.command) {
            h.write_u32(*amount as u32);
        }
        h.write_u32(self.stale_fields.len() as u32);
        for id in &self.stale_fields {
            h.write_u32(*id);
        }
        let write_entity = |h: &mut StateHasher, e: Option<Entity>| match e {
            Some(e) => {
                h.write_u32(e.index());
                h.write_u32(e.generation());
            }
            None => h.write_u32(u32::MAX),
        };
        for e in self.entities.iter() {
            write_entity(&mut h, Some(e));
            if let Some(p) = self.positions.get(e) {
                h.write_fvec2(*p);
            }
            if let Some(m) = self.movers.get(e) {
                h.write_fvec2(m.target);
                h.write_fixed(m.speed);
                h.write_fixed(m.pace);
                h.write_u8(m.moving as u8);
                h.write_u8(m.attack_move as u8);
                h.write_u32(m.field.unwrap_or(FieldId::MAX));
                h.write_u8(m.direct as u8);
                h.write_fixed(m.closest);
                h.write_u32(m.stalled as u32);
            }
            if let Some(o) = self.owners.get(e) {
                h.write_u8(*o);
            }
            if let Some(s) = self.soldiers.get(e) {
                h.write_u32(s.health as u32);
                h.write_u32(s.cooldown as u32);
                write_entity(&mut h, s.target);
                h.write_u8(s.ordered as u8);
                match s.stance {
                    Stance::Free => h.write_u8(0),
                    Stance::Firing => h.write_u8(1),
                    Stance::Chasing(p) => {
                        h.write_u8(2);
                        h.write_fvec2(p);
                    }
                }
            }
            if let Some(k) = self.kinds.get(e) {
                h.write_u8(*k as u8);
            }
            if let Some(t) = self.harvesters.get(e) {
                h.write_u32(t.cargo as u32);
                write_entity(&mut h, t.last);
                match t.job {
                    Job::Manual => h.write_u8(0),
                    Job::Seek => h.write_u8(1),
                    Job::ToDeposit(d) => {
                        h.write_u8(2);
                        write_entity(&mut h, Some(d));
                    }
                    Job::Loading(d, ticks) => {
                        h.write_u8(3);
                        write_entity(&mut h, Some(d));
                        h.write_u32(ticks as u32);
                    }
                    Job::ToDock(b) => {
                        h.write_u8(4);
                        write_entity(&mut h, Some(b));
                    }
                }
            }
            if let Some(b) = self.buildings.get(e) {
                h.write_u8(b.kind as u8);
                h.write_fvec2(b.centre);
                h.write_fvec2(b.dock);
                h.write_u32(b.dock_field);
                h.write_fvec2(b.rally);
                h.write_u32(b.rally_field);
                h.write_u32(b.queue.len() as u32);
                for q in &b.queue {
                    h.write_u32(q.number);
                    h.write_u8(q.kind as u8);
                }
                h.write_u32(b.next_number);
                h.write_u32(b.progress);
                h.write_u32(b.crude as u32);
                h.write_u32(b.refine_timer);
                h.write_u32(b.built);
                h.write_u32(b.health as u32);
            }
            if let Some(p) = self.points.get(e) {
                h.write_fvec2(p.at);
                h.write_u8(p.side.unwrap_or(PlayerId::MAX));
                h.write_u32(p.grip);
                h.write_u8(p.held as u8);
            }
            if let Some(d) = self.deposits.get(e) {
                h.write_fvec2(d.at);
                h.write_u32(d.crude as u32);
                h.write_u32(d.field);
            }
        }
        h.finish()
    }

    /// What the renderer needs from this tick, with units in index order.
    pub fn snapshot(&self, out: &mut Snapshot) {
        out.tick = self.tick;
        out.units.clear();
        out.buildings.clear();
        out.deposits.clear();
        out.points.clear();
        let ground = |p: FVec2| [p.x.to_f32(), self.terrain.height_at(p).to_f32(), p.y.to_f32()];
        let lift = |p: FVec2, by: f32| {
            let [x, y, z] = ground(p);
            [x, y + by, z]
        };
        for e in self.entities.iter() {
            if let Some(p) = self.positions.get(e) {
                let kind = self.kinds.get(e).copied().unwrap_or(UnitKind::Rifleman);
                let stats = kind.stats();
                let health = self.soldiers.get(e).map_or(1.0, |s| s.health as f32 / stats.health as f32);
                out.units.push(UnitView {
                    entity: e,
                    kind,
                    position: lift(*p, stats.size.to_f32() / 2.0),
                    size: stats.size.to_f32(),
                    owner: self.owners.get(e).copied().unwrap_or(0),
                    health,
                    cargo: self.harvesters.get(e).map_or(0, |h| h.cargo),
                });
            } else if let Some(b) = self.buildings.get(e) {
                let head = b.queue.first().map_or(1, |q| q.kind.stats().build_ticks);
                out.buildings.push(BuildingView {
                    entity: e,
                    kind: b.kind,
                    owner: b.owner,
                    centre: ground(b.centre),
                    size: (self.terrain.cell_size() * Fixed::from_int(b.kind.footprint() as i32)).to_f32(),
                    queue: b.queue.clone(),
                    progress: b.progress as f32 / head as f32,
                    built: (b.built as f32 / b.kind.build_ticks() as f32).min(1.0),
                    rally: ground(b.rally),
                    faces_east: faces_east(b.owner),
                    crude: b.crude,
                    health: b.health as f32 / b.kind.health_when(b.built) as f32,
                });
            } else if let Some(p) = self.points.get(e) {
                out.points.push(PointView {
                    entity: e,
                    position: ground(p.at),
                    owner: p.owner(),
                    side: p.side,
                    grip: p.grip as f32 / CAPTURE_TICKS as f32,
                });
            } else if let Some(d) = self.deposits.get(e) {
                out.deposits.push(DepositView { entity: e, position: ground(d.at), crude: d.crude });
            }
        }
        out.shots.clear();
        out.shots.extend(self.shots.iter().map(|s| ShotView {
            by: s.by,
            from: lift(s.from, 0.6),
            to: lift(s.to, 0.6),
        }));
        for p in 0..PLAYERS {
            out.fuel[p as usize] = self.fuel[p as usize];
            out.command[p as usize] = self.command[p as usize];
            out.supply[p as usize] = self.supply_used(p);
            out.supply_cap[p as usize] = self.supply_cap(p);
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

/// How far apart the centres of two units of these sizes stay.
fn separation(a: Fixed, b: Fixed) -> Fixed {
    (a + b) * Fixed::HALF + SEPARATION_GAP
}

/// Slots far enough apart that separation never pushes anyone off theirs.
fn formation_spacing(kinds: impl Iterator<Item = UnitKind>) -> Fixed {
    let largest = kinds.map(|k| k.stats().size).max().unwrap_or(Fixed::ZERO);
    FORMATION_SPACING.max(separation(largest, largest) + Fixed::from_ratio(2, 5))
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
    pub kind: UnitKind,
    pub size: f32,
    pub owner: PlayerId,
    /// Remaining health, 0 to 1.
    pub health: f32,
    /// Crude on board a truck.
    pub cargo: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuildingView {
    pub entity: Entity,
    pub kind: BuildingKind,
    pub owner: PlayerId,
    /// Footprint centre on the ground.
    pub centre: [f32; 3],
    /// Footprint side, metres.
    pub size: f32,
    pub queue: Vec<Queued>,
    /// How far along the first unit in the queue is, 0 to 1.
    pub progress: f32,
    /// How far along the building's own construction is; 1 once it works.
    pub built: f32,
    pub rally: [f32; 3],
    /// Whether its door faces east (+x); otherwise it faces west.
    pub faces_east: bool,
    pub crude: i32,
    /// Remaining health, 0 to 1 of what it would have undamaged.
    pub health: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointView {
    pub entity: Entity,
    pub position: [f32; 3],
    /// Who holds it.
    pub owner: Option<PlayerId>,
    /// Whose grip it is, held or not yet.
    pub side: Option<PlayerId>,
    /// How firm that grip is, 0 to 1.
    pub grip: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepositView {
    pub entity: Entity,
    pub position: [f32; 3],
    pub crude: i32,
}

/// A shot fired this tick, muzzle to target, in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShotView {
    pub by: Entity,
    pub from: [f32; 3],
    pub to: [f32; 3],
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub tick: u64,
    pub units: Vec<UnitView>,
    pub buildings: Vec<BuildingView>,
    pub deposits: Vec<DepositView>,
    pub points: Vec<PointView>,
    pub shots: Vec<ShotView>,
    pub fuel: [i32; PLAYERS as usize],
    pub command: [i32; PLAYERS as usize],
    /// Supply in use per player, and the most it may use.
    pub supply: [u32; PLAYERS as usize],
    pub supply_cap: [u32; PLAYERS as usize],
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
    fn formations_leave_room_for_their_biggest_unit() {
        use UnitKind::{Rifleman, Tank};
        assert_eq!(formation_spacing([Rifleman, Rifleman].into_iter()), FORMATION_SPACING);
        let mixed = formation_spacing([Rifleman, Tank].into_iter());
        let tank = Tank.stats().size;
        assert!(mixed > separation(tank, tank), "{mixed:?}");
        assert_eq!(separation(Rifleman.stats().size, Rifleman.stats().size), Fixed::from_ratio(7, 5));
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
