//! The Diesel Bloc economy: trucks haul crude from deposits to refineries,
//! refineries turn it into fuel, and fuel buys units from production queues.
//!
//! Refining is the bottleneck by design: a refinery works through its crude
//! at a fixed rate, so a player who adds trucks without refineries stockpiles
//! crude instead of fuel. Slow to start, then it snowballs.

use super::{FieldId, Mover, START_COMMAND, Soldier, Stance, World};
use crate::nav::{FlowField, UNREACHABLE};
use crate::{Order, PlayerId, TICK_DT};
use im_core::{FVec2, Fixed};
use im_ecs::Entity;

/// What a unit is. Stats are placeholders until units come from data files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnitKind {
    Rifleman,
    Tank,
    Truck,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitStats {
    pub health: i32,
    /// Damage per shot; zero for unarmed units.
    pub damage: i32,
    /// Damage per shot against buildings.
    pub siege: i32,
    pub range: Fixed,
    /// Ticks between shots.
    pub cooldown: u16,
    /// Top speed, metres per second.
    pub speed: Fixed,
    /// How wide it is, metres: how close others can stand and how big it is to click.
    pub size: Fixed,
    /// Fuel to queue one.
    pub cost: i32,
    /// Command Points to queue one.
    pub command: i32,
    /// Ticks to build one.
    pub build_ticks: u32,
    /// Share of the supply cap one takes.
    pub supply: u32,
}

impl UnitKind {
    pub const ALL: [UnitKind; 3] = [UnitKind::Rifleman, UnitKind::Tank, UnitKind::Truck];

    pub const fn stats(self) -> UnitStats {
        match self {
            UnitKind::Rifleman => UnitStats {
                health: 100,
                damage: 10,
                siege: 5,
                range: Fixed::from_int(12),
                cooldown: 20,
                speed: Fixed::from_int(5),
                size: Fixed::from_ratio(6, 5),
                cost: 50,
                command: 0,
                build_ticks: 6 * 20,
                supply: 1,
            },
            UnitKind::Tank => UnitStats {
                health: 400,
                damage: 40,
                siege: 80,
                range: Fixed::from_int(16),
                cooldown: 50,
                speed: Fixed::from_int(4),
                size: Fixed::from_ratio(12, 5),
                cost: 150,
                command: 20,
                build_ticks: 12 * 20,
                supply: 3,
            },
            UnitKind::Truck => UnitStats {
                health: 150,
                damage: 0,
                siege: 0,
                range: Fixed::ZERO,
                cooldown: 0,
                speed: Fixed::from_int(6),
                size: Fixed::from_ratio(14, 5),
                cost: 75,
                command: 0,
                build_ticks: 8 * 20,
                supply: 1,
            },
        }
    }

    pub fn armed(self) -> bool {
        self.stats().damage > 0
    }

    pub fn name(self) -> &'static str {
        match self {
            UnitKind::Rifleman => "Rifleman",
            UnitKind::Tank => "Tank",
            UnitKind::Truck => "Truck",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BuildingKind {
    /// Headquarters: builds trucks and refines slowly.
    Hq,
    /// Refines crude into fuel, twice as fast as the HQ.
    Refinery,
    /// Builds combat units.
    Factory,
}

impl BuildingKind {
    /// Side of the square footprint, in nav cells.
    pub const fn footprint(self) -> u32 {
        match self {
            BuildingKind::Hq => 5,
            BuildingKind::Refinery | BuildingKind::Factory => 4,
        }
    }

    pub fn produces(self) -> &'static [UnitKind] {
        match self {
            BuildingKind::Hq => &[UnitKind::Truck],
            BuildingKind::Factory => &[UnitKind::Rifleman, UnitKind::Tank],
            BuildingKind::Refinery => &[],
        }
    }

    /// Ticks to refine one crude into one fuel, if this building refines.
    pub const fn refine_ticks(self) -> Option<u32> {
        match self {
            BuildingKind::Hq => Some(10),
            BuildingKind::Refinery => Some(5),
            BuildingKind::Factory => None,
        }
    }

    /// Fuel to build one, if players can build it. Each side has one HQ.
    pub const fn cost(self) -> Option<i32> {
        match self {
            BuildingKind::Hq => None,
            BuildingKind::Refinery => Some(200),
            BuildingKind::Factory => Some(250),
        }
    }

    /// Damage one takes before it is destroyed.
    pub const fn health(self) -> i32 {
        match self {
            BuildingKind::Hq => 3000,
            BuildingKind::Refinery => 1200,
            BuildingKind::Factory => 1500,
        }
    }

    /// Ticks to build one.
    pub const fn build_ticks(self) -> u32 {
        match self {
            BuildingKind::Hq => 60 * 20,
            BuildingKind::Refinery => 20 * 20,
            BuildingKind::Factory => 25 * 20,
        }
    }

    /// Undamaged health after `built` ticks of construction.
    pub fn health_when(self, built: u32) -> i32 {
        let (full, ticks) = (self.health(), self.build_ticks());
        full / 10 + (full - full / 10) * built.min(ticks) as i32 / ticks as i32
    }

    pub fn name(self) -> &'static str {
        match self {
            BuildingKind::Hq => "Headquarters",
            BuildingKind::Refinery => "Refinery",
            BuildingKind::Factory => "Factory",
        }
    }
}

/// Which way a player's doors face: at the enemy, who starts across the map.
pub fn faces_east(player: PlayerId) -> bool {
    player == 0
}

/// A unit waiting to be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Queued {
    /// Its own for as long as the building stands, wherever it is in the queue.
    pub number: u32,
    pub kind: UnitKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Building {
    pub kind: BuildingKind,
    pub owner: PlayerId,
    /// Centre of the footprint.
    pub centre: FVec2,
    /// First footprint cell (lowest x and y) and the footprint's side, in cells.
    pub origin: (u32, u32),
    /// Where trucks unload and new units appear: walkable ground by the door.
    pub dock: FVec2,
    pub dock_field: FieldId,
    /// Where new units go.
    pub rally: FVec2,
    pub rally_field: FieldId,
    /// Units waiting to be built, the one in progress first.
    pub queue: Vec<Queued>,
    /// The number the next unit queued gets.
    pub next_number: u32,
    /// Ticks spent on the first unit in the queue.
    pub progress: u32,
    /// Crude waiting to be refined.
    pub crude: i32,
    /// Ticks until the next crude is refined.
    pub refine_timer: u32,
    /// Ticks of construction done; the building works once this reaches its build time.
    pub built: u32,
    pub health: i32,
}

impl Building {
    pub fn is_complete(&self) -> bool {
        self.built >= self.kind.build_ticks()
    }

    /// Advances construction by a tick. A site starts at a tenth of its health
    /// and gains the rest evenly as it goes up, keeping any damage taken.
    pub(super) fn raise(&mut self) {
        let before = self.kind.health_when(self.built);
        self.built += 1;
        self.health += self.kind.health_when(self.built) - before;
    }
}

/// A crude oil field. It is gone once emptied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deposit {
    pub at: FVec2,
    pub crude: i32,
    /// Leads trucks to `at`.
    pub field: FieldId,
}

/// A truck's hauling loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Harvester {
    pub job: Job,
    /// Crude on board.
    pub cargo: i32,
    /// The deposit it last loaded from; it goes back there while it lasts.
    pub last: Option<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// Following a player's order; goes back to work once it stops.
    Manual,
    /// Choosing where to go next.
    Seek,
    ToDeposit(Entity),
    /// Filling up; ticks left.
    Loading(Entity, u16),
    ToDock(Entity),
}

/// Crude a truck carries per trip.
pub const CARGO: i32 = 20;
/// Ticks to fill a truck.
pub const LOAD_TICKS: u16 = 60;
/// How close a truck must stand to a deposit to load, or to a dock to unload.
/// More than the stall rule's three metres, so a truck crowded out of the
/// exact spot still counts as there.
pub const REACH: Fixed = Fixed::from_int(5);
/// Most units a building's queue holds.
pub const QUEUE_LIMIT: usize = 5;
/// Fuel each player starts with.
pub const START_FUEL: i32 = 300;
/// Crude in each deposit.
pub const DEPOSIT_CRUDE: i32 = 4000;
/// Trucks each player starts with.
pub const START_TRUCKS: u32 = 3;
/// How far in front of a building's door new units gather by default.
const RALLY_DISTANCE: Fixed = Fixed::from_int(10);

impl World {
    /// Places each player's buildings and trucks and the map's deposits.
    /// Player 0's base is in the west facing east; player 1's mirrors it.
    pub(super) fn place_bases(&mut self) {
        let size = self.terrain.size();
        let mirror = |p: FVec2, player: PlayerId| if player == 0 { p } else { FVec2::new(size - p.x, p.y) };
        let mid = size * Fixed::HALF;
        let anchor = FVec2::new(size * Fixed::from_ratio(1, 10), mid);
        let layout = [
            (BuildingKind::Hq, FVec2::ZERO),
            (BuildingKind::Refinery, FVec2::from_ints(0, -18)),
            (BuildingKind::Factory, FVec2::from_ints(0, 18)),
        ];
        // Footprints first, so every field is built on the final grid.
        let mut sites = Vec::new();
        for player in 0..crate::PLAYERS {
            for (kind, offset) in layout {
                sites.push((player, kind, self.block_footprint(kind, mirror(anchor + offset, player))));
            }
        }
        let mut deposits = Vec::new();
        for player in 0..crate::PLAYERS {
            for dy in [-28, 28] {
                deposits.push(mirror(anchor + FVec2::from_ints(18, dy), player));
            }
        }
        deposits.push(FVec2::new(mid, size * Fixed::from_ratio(1, 4)));
        deposits.push(FVec2::new(mid, size * Fixed::from_ratio(3, 4)));
        for at in deposits {
            let at = self.walkable_spot(self.clamp_to_map(at));
            let field = self.pinned_field(at);
            let e = self.entities.spawn();
            self.deposits.insert(e, Deposit { at, crude: DEPOSIT_CRUDE, field });
        }
        for (player, kind, (origin, centre)) in sites {
            let e = self.finish_building(player, kind, origin, centre, kind.build_ticks());
            let dock = self.buildings.get(e).map_or(centre, |b| b.dock);
            if kind == BuildingKind::Hq {
                for k in 0..START_TRUCKS as i32 {
                    let at = self.walkable_spot(self.clamp_to_map(dock + FVec2::from_ints(0, 3 * (k - 1))));
                    self.spawn_unit(player, UnitKind::Truck, at, UnitKind::Truck.stats().speed);
                }
            }
        }
        self.fuel.fill(START_FUEL);
        self.command.fill(START_COMMAND);
        self.place_points();
    }

    /// Adds a building on an already blocked footprint, with its door facing
    /// the enemy side, its rally point beyond the door, and their fields.
    /// `built` is its construction so far, in ticks.
    pub(super) fn finish_building(
        &mut self,
        player: PlayerId,
        kind: BuildingKind,
        origin: (u32, u32),
        centre: FVec2,
        built: u32,
    ) -> Entity {
        let facing = if faces_east(player) { Fixed::ONE } else { -Fixed::ONE };
        let reach = self.nav_cell_size() * Fixed::from_ratio(kind.footprint() as i32, 2) + Fixed::from_int(2);
        let dock = self.walkable_spot(self.clamp_to_map(centre + FVec2::new(facing * reach, Fixed::ZERO)));
        let rally = self.walkable_spot(self.clamp_to_map(dock + FVec2::new(facing * RALLY_DISTANCE, Fixed::ZERO)));
        // Nobody can use a site until it is finished, so its fields wait in the
        // rebuild queue instead of holding up this tick.
        let field = if built < kind.build_ticks() { World::queued_field } else { World::pinned_field };
        let dock_field = field(self, dock);
        let rally_field = field(self, rally);
        let e = self.entities.spawn();
        self.owners.insert(e, player);
        self.buildings.insert(
            e,
            Building {
                kind,
                owner: player,
                centre,
                origin,
                dock,
                dock_field,
                rally,
                rally_field,
                queue: Vec::new(),
                next_number: 0,
                progress: 0,
                crude: 0,
                refine_timer: 0,
                built,
                health: kind.health_when(built),
            },
        );
        e
    }

    pub(super) fn nav_cell_size(&self) -> Fixed {
        self.terrain.cell_size()
    }

    /// The footprint a `kind` placed near `at` would take: its first cell and
    /// its exact centre. Footprints snap to whole cells and stay on the map.
    pub fn footprint_at(&self, kind: BuildingKind, at: FVec2) -> ((u32, u32), FVec2) {
        let n = kind.footprint();
        let cells = self.nav.cells();
        let c = self.nav.cell_at(at);
        let (ci, cj) = (c % cells, c / cells);
        let i0 = ci.saturating_sub(n / 2).min(cells - n);
        let j0 = cj.saturating_sub(n / 2).min(cells - n);
        let cs = self.nav_cell_size();
        let half = cs * Fixed::from_ratio(n as i32, 2);
        let centre = FVec2::new(cs * Fixed::from_int(i0 as i32) + half, cs * Fixed::from_int(j0 as i32) + half);
        ((i0, j0), centre)
    }

    /// Blocks the footprint of a `kind` placed near `at`; see [`World::footprint_at`].
    pub(super) fn block_footprint(&mut self, kind: BuildingKind, at: FVec2) -> ((u32, u32), FVec2) {
        let ((i0, j0), centre) = self.footprint_at(kind, at);
        let (n, cells) = (kind.footprint(), self.nav.cells());
        for j in j0..j0 + n {
            for i in i0..i0 + n {
                self.nav.block(j * cells + i);
            }
        }
        ((i0, j0), centre)
    }

    /// A flow field to `at` that lives as long as whatever holds its id.
    pub(super) fn pinned_field(&mut self, at: FVec2) -> FieldId {
        let id = self.next_field;
        self.next_field += 1;
        self.fields.insert(id, FlowField::build(&self.nav, self.nav.cell_at(at)));
        id
    }

    /// Like [`World::pinned_field`], but computed over the next ticks by
    /// [`World::refresh_fields`]; until then it leads nowhere.
    fn queued_field(&mut self, at: FVec2) -> FieldId {
        let id = self.next_field;
        self.next_field += 1;
        self.fields.insert(id, FlowField::unbuilt(&self.nav, self.nav.cell_at(at)));
        self.stale_fields.insert(id);
        id
    }

    /// Field ids held by buildings and deposits, which must not be dropped.
    pub(super) fn pinned_fields(&self) -> impl Iterator<Item = FieldId> + '_ {
        let buildings = self.buildings.iter().flat_map(|(_, b)| [b.dock_field, b.rally_field]);
        buildings.chain(self.deposits.iter().map(|(_, d)| d.field))
    }

    /// Adds a unit with full health and a staggered first shot.
    pub(super) fn spawn_unit(&mut self, player: PlayerId, kind: UnitKind, at: FVec2, speed: Fixed) -> Entity {
        let stats = kind.stats();
        let cooldown = self.rng.below(stats.cooldown.max(1) as u32) as u16;
        let e = self.entities.spawn();
        self.positions.insert(e, at);
        self.movers.insert(
            e,
            Mover {
                target: at,
                speed,
                pace: speed,
                moving: false,
                attack_move: false,
                field: None,
                direct: false,
                closest: Fixed::ZERO,
                stalled: 0,
            },
        );
        self.owners.insert(e, player);
        self.kinds.insert(e, kind);
        self.soldiers
            .insert(e, Soldier { health: stats.health, cooldown, target: None, ordered: false, stance: Stance::Free });
        if kind == UnitKind::Truck {
            self.harvesters.insert(e, Harvester { job: Job::Seek, cargo: 0, last: None });
        }
        e
    }

    /// Production orders. Returns false for an order that isn't about production.
    pub(super) fn apply_production(&mut self, player: PlayerId, order: &Order) -> bool {
        let own = |world: &World, b: Entity| world.buildings.get(b).is_some_and(|b| b.owner == player);
        match order {
            Order::Produce { building, kind } => {
                if !own(self, *building) {
                    return true;
                }
                let stats = kind.stats();
                let (fuel, command) = (&mut self.fuel[player as usize], &mut self.command[player as usize]);
                let affordable = *fuel >= stats.cost && *command >= stats.command;
                let Some(b) = self.buildings.get_mut(*building) else { return true };
                let open = b.built >= b.kind.build_ticks();
                if open && b.kind.produces().contains(kind) && b.queue.len() < QUEUE_LIMIT && affordable {
                    *fuel -= stats.cost;
                    *command -= stats.command;
                    b.queue.push(Queued { number: b.next_number, kind: *kind });
                    b.next_number += 1;
                }
            }
            Order::CancelProduction { building, number } => {
                if !own(self, *building) {
                    return true;
                }
                let Some(b) = self.buildings.get_mut(*building) else { return true };
                let place = match number {
                    Some(n) => b.queue.iter().position(|q| q.number == *n),
                    None => b.queue.len().checked_sub(1),
                };
                if let Some(i) = place {
                    let stats = b.queue.remove(i).kind.stats();
                    self.fuel[player as usize] += stats.cost;
                    self.command[player as usize] += stats.command;
                    if i == 0 {
                        b.progress = 0;
                    }
                }
            }
            Order::Build { kind, at } => self.build(player, *kind, *at),
            Order::SetRally { building, target } => {
                if !own(self, *building) {
                    return true;
                }
                let rally = self.walkable_spot(self.clamp_to_map(*target));
                let field = self.pinned_field(rally);
                if let Some(b) = self.buildings.get_mut(*building) {
                    b.rally = rally;
                    b.rally_field = field;
                }
                self.drop_unused_fields();
            }
            _ => return false,
        }
        true
    }

    /// A player's order moved these trucks: they stop hauling until they stop moving.
    pub(super) fn take_manual_control(&mut self, units: &[Entity]) {
        for e in units {
            if let Some(h) = self.harvesters.get_mut(*e) {
                *h = Harvester { job: Job::Manual, last: None, ..*h };
            }
        }
    }

    /// Runs every truck's hauling loop, refines crude and advances production.
    pub(super) fn run_economy(&mut self) {
        let trucks: Vec<Entity> = self.harvesters.iter().map(|(e, _)| e).collect();
        for e in trucks {
            self.run_truck(e);
        }
        self.refine();
        self.produce();
    }

    fn run_truck(&mut self, e: Entity) {
        let (Some(&pos), Some(&mover), Some(&owner), Some(&h)) =
            (self.positions.get(e), self.movers.get(e), self.owners.get(e), self.harvesters.get(e))
        else {
            return;
        };
        let mut h = h;
        let near = |a: FVec2, b: FVec2| (a - b).length_squared() <= REACH * REACH;
        h.job = match h.job {
            Job::Manual if mover.moving => Job::Manual,
            Job::Manual | Job::Seek => self.next_job(e, owner, pos, &mut h),
            Job::ToDeposit(d) => match self.deposits.get(d).copied() {
                Some(dep) if !mover.moving && near(pos, dep.at) => Job::Loading(d, LOAD_TICKS),
                Some(_) if mover.moving => Job::ToDeposit(d),
                _ => Job::Seek,
            },
            Job::Loading(d, t) if t > 1 => Job::Loading(d, t - 1),
            Job::Loading(d, _) => {
                if let Some(dep) = self.deposits.get_mut(d) {
                    let take = (CARGO - h.cargo).min(dep.crude);
                    dep.crude -= take;
                    h.cargo += take;
                    h.last = Some(d);
                    if dep.crude == 0 {
                        self.deposits.remove(d);
                        self.entities.despawn(d);
                        self.drop_unused_fields();
                    }
                }
                Job::Seek
            }
            Job::ToDock(b) => match self.buildings.get(b) {
                Some(bld) if bld.owner == owner && !mover.moving && near(pos, bld.dock) => {
                    let cargo = h.cargo;
                    if let Some(bld) = self.buildings.get_mut(b) {
                        bld.crude += cargo;
                    }
                    h.cargo = 0;
                    Job::Seek
                }
                Some(bld) if bld.owner == owner && mover.moving => Job::ToDock(b),
                _ => Job::Seek,
            },
        };
        if let Some(slot) = self.harvesters.get_mut(e) {
            *slot = h;
        }
    }

    /// Where a truck goes next: unload when full, else back to its deposit
    /// or the nearest one it can reach; unload a part load if the map is dry.
    fn next_job(&mut self, e: Entity, owner: PlayerId, pos: FVec2, h: &mut Harvester) -> Job {
        let cell = self.nav.cell_at(pos);
        let reaches =
            |world: &World, field: FieldId| world.fields.get(&field).is_some_and(|f| f.cost(cell) != UNREACHABLE);
        let deposit = || -> Option<(Entity, FVec2, FieldId)> {
            let usable = |d: Entity| self.deposits.get(d).filter(|dep| dep.crude > 0 && reaches(self, dep.field));
            if let Some(d) = h.last
                && let Some(dep) = usable(d)
            {
                return Some((d, dep.at, dep.field));
            }
            self.deposits
                .iter()
                .filter(|(d, _)| usable(*d).is_some())
                .map(|(d, dep)| ((dep.at - pos).length_squared(), d, dep.at, dep.field))
                .min_by_key(|(d2, d, ..)| (*d2, d.index()))
                .map(|(_, d, at, field)| (d, at, field))
        };
        let full = h.cargo >= CARGO;
        let target = if full { None } else { deposit() };
        if let Some((d, at, field)) = target {
            self.send(e, at, field);
            return Job::ToDeposit(d);
        }
        if h.cargo > 0 {
            // The building that would finish refining this load soonest: the
            // drive there plus the crude already waiting, both in ticks.
            let speed = self.movers.get(e).map_or(Fixed::ONE, |m| m.speed);
            let dock = self
                .buildings
                .iter()
                .filter(|(_, b)| b.owner == owner && b.is_complete() && reaches(self, b.dock_field))
                .filter_map(|(b, bld)| {
                    let rate = bld.kind.refine_ticks()?;
                    let drive = (bld.dock - pos).length() / (speed * TICK_DT);
                    let backlog = Fixed::from_int(((bld.crude + h.cargo) as u32 * rate) as i32);
                    Some((drive + backlog, b, bld.dock, bld.dock_field))
                })
                .min_by_key(|(t, b, ..)| (*t, b.index()));
            if let Some((_, b, at, field)) = dock {
                self.send(e, at, field);
                return Job::ToDock(b);
            }
        }
        Job::Seek
    }

    /// Starts `e` walking alone to `at` along an existing field.
    fn send(&mut self, e: Entity, at: FVec2, field: FieldId) {
        let Some(&here) = self.positions.get(e) else { return };
        let direct = self.nav.line_clear(here, at);
        if let Some(m) = self.movers.get_mut(e) {
            *m = Mover {
                target: at,
                pace: m.speed,
                moving: true,
                attack_move: false,
                field: Some(field),
                direct,
                closest: Fixed::MAX,
                stalled: 0,
                ..*m
            };
        }
    }

    fn refine(&mut self) {
        let World { buildings, fuel, .. } = self;
        for (_, b) in buildings.iter_mut() {
            let Some(rate) = b.kind.refine_ticks() else { continue };
            if b.crude == 0 || !b.is_complete() {
                continue;
            }
            b.refine_timer = b.refine_timer.saturating_sub(1);
            if b.refine_timer == 0 {
                b.crude -= 1;
                fuel[b.owner as usize] += 1;
                b.refine_timer = rate;
            }
        }
    }

    /// Supply in use by `player`'s units.
    pub fn supply_used(&self, player: PlayerId) -> u32 {
        self.kinds.iter().filter(|(e, _)| self.owners.get(*e) == Some(&player)).map(|(_, k)| k.stats().supply).sum()
    }

    /// Advances each queue; a finished unit waits at full progress while its
    /// owner is at the supply cap.
    fn produce(&mut self) {
        let mut used: Vec<u32> = (0..crate::PLAYERS).map(|p| self.supply_used(p)).collect();
        let cap: Vec<u32> = (0..crate::PLAYERS).map(|p| self.supply_cap(p)).collect();
        let sites: Vec<Entity> = self.buildings.iter().filter(|(_, b)| !b.queue.is_empty()).map(|(e, _)| e).collect();
        for site in sites {
            let Some(b) = self.buildings.get_mut(site) else { continue };
            let kind = b.queue[0].kind;
            let stats = kind.stats();
            if b.progress < stats.build_ticks {
                b.progress += 1;
            }
            let owner = b.owner as usize;
            if b.progress < stats.build_ticks || used[owner] + stats.supply > cap[owner] {
                continue;
            }
            b.queue.remove(0);
            b.progress = 0;
            let (dock, rally, rally_field) = (b.dock, b.rally, b.rally_field);
            used[owner] += stats.supply;
            let e = self.spawn_unit(owner as PlayerId, kind, dock, stats.speed);
            if kind == UnitKind::Truck {
                continue; // goes straight to work
            }
            self.send(e, rally, rally_field);
            if let Some(m) = self.movers.get_mut(e) {
                m.attack_move = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SimConfig, Terrain};

    fn flat_world() -> World {
        let cells = 64;
        let side = (cells + 1) * (cells + 1);
        let config = SimConfig {
            seed: 2,
            units_per_player: 0,
            tanks_per_player: 0,
            terrain_cells: cells,
            cell_size: Fixed::from_int(2),
            bases: true,
        };
        World::with_terrain(&config, Terrain::from_heights(cells, Fixed::from_int(2), vec![Fixed::ZERO; side as usize]))
    }

    #[test]
    fn an_emptied_deposit_disappears_and_trucks_move_on() {
        let mut w = flat_world();
        let drained: Vec<Entity> = w.deposits.iter().map(|(e, _)| e).take(4).collect();
        for d in &drained {
            w.deposits.get_mut(*d).unwrap().crude = CARGO + 5;
        }
        let fields = w.field_count();
        for _ in 0..120 * 20 {
            w.step(&[]);
        }
        for d in &drained {
            assert!(!w.entities.is_alive(*d), "deposit {d:?} still there");
        }
        assert_eq!(w.deposits.len(), 2);
        assert_eq!(w.field_count(), fields - 4, "their fields were dropped");
        let working =
            w.harvesters.iter().filter(|(_, h)| matches!(h.job, Job::ToDeposit(_) | Job::Loading(..))).count();
        assert!(working > 0, "trucks found the deposits that are left");
    }

    #[test]
    fn a_refinery_turns_one_crude_into_one_fuel_at_its_rate() {
        let mut w = flat_world();
        w.harvesters = im_ecs::Storage::new(); // no deliveries
        let refinery = w.buildings.iter().find(|(_, b)| b.owner == 0 && b.kind == BuildingKind::Refinery).unwrap().0;
        w.buildings.get_mut(refinery).unwrap().crude = 100;
        let rate = BuildingKind::Refinery.refine_ticks().unwrap();
        for _ in 0..rate * 10 {
            w.step(&[]);
        }
        assert_eq!(w.fuel(0), START_FUEL + 10);
        assert_eq!(w.buildings.get(refinery).unwrap().crude, 90);
    }
}
