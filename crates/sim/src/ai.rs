//! A computer opponent. It issues commands like a player does, decided only
//! from the world, so every peer computes the same ones.

use crate::{BuildingKind, CAPTURE_RADIUS, Command, Order, PlayerId, TICK_RATE, UnitKind, World};
use im_core::{FVec2, Fixed};
use im_ecs::Entity;

/// The AI holds its army back this long before the first push.
pub const FIRST_PUSH_TICK: u64 = 30 * TICK_RATE as u64;
/// Ticks between push decisions after that.
pub const THINK_INTERVAL: u64 = 5 * TICK_RATE as u64;
/// Ticks between spending decisions.
pub const SPEND_INTERVAL: u64 = 2 * TICK_RATE as u64;
/// Idle fighters it waits for before pushing, unless its whole army is idle.
pub const PUSH_GROUP: usize = 8;
/// Fighters it sends to take each capture point.
pub const CAPTURE_SQUAD: usize = 3;
/// Squads it sends out per decision. Each needs a path worked out, so sending
/// one to every point at once would hold up the tick.
const SQUADS_PER_DECISION: usize = 2;
/// Enemy fighters this close to one of its buildings call the idle army home.
const ALARM_RANGE: Fixed = Fixed::from_int(40);
/// Trucks it keeps.
pub const TRUCKS_WANTED: usize = 5;
/// Units it keeps queued at each factory.
const FACTORY_QUEUE: usize = 2;
/// Buildings it adds, in order, each once it has this many fighters to hold
/// the ground: the count of that kind it wants, and the fighters needed.
const EXPANSION: [(BuildingKind, usize, usize); 2] = [(BuildingKind::Refinery, 2, 8), (BuildingKind::Factory, 2, 14)];
/// Riflemen per tank it aims for.
const RIFLEMEN_PER_TANK: usize = 3;

/// Keeps its trucks and factories busy and expands once it has an army to hold
/// the ground. Idle fighters defend the base first, then take capture points,
/// and once enough are left over they push at the enemy headquarters (or, in
/// a battle without bases, the middle of the enemy army).
#[derive(Clone, Copy, Debug)]
pub struct PushAi {
    pub player: PlayerId,
}

impl PushAi {
    pub fn new(player: PlayerId) -> PushAi {
        PushAi { player }
    }

    /// The commands to issue this tick, in order.
    pub fn think(&self, world: &World) -> Vec<Command> {
        let tick = world.tick();
        let mut orders = Vec::new();
        if tick.is_multiple_of(SPEND_INTERVAL) {
            self.spend(world, &mut orders);
        }
        if tick >= FIRST_PUSH_TICK && (tick - FIRST_PUSH_TICK).is_multiple_of(THINK_INTERVAL) {
            self.lead(world, &mut orders);
        }
        orders.into_iter().map(|order| Command { player: self.player, order }).collect()
    }

    fn spend(&self, world: &World, orders: &mut Vec<Order>) {
        let mut fuel = world.fuel(self.player);
        let mut command = world.command_points(self.player);
        let mine: Vec<UnitKind> = world
            .units()
            .into_iter()
            .filter(|e| world.owner(*e) == Some(self.player))
            .filter_map(|e| world.kind(e))
            .collect();
        let count = |kind: UnitKind| mine.iter().filter(|k| **k == kind).count();
        let (trucks, riflemen, tanks) = (count(UnitKind::Truck), count(UnitKind::Rifleman), count(UnitKind::Tank));
        let bases = world.buildings_of(self.player);
        let have =
            |kind: BuildingKind| bases.iter().filter(|b| world.building(**b).is_some_and(|b| b.kind == kind)).count();
        let next = EXPANSION
            .iter()
            .find(|(kind, wanted, _)| have(*kind) < *wanted)
            .filter(|(_, _, fighters)| riflemen + tanks >= *fighters)
            .and_then(|(kind, ..)| Some((*kind, kind.cost()?, world.find_site(self.player, *kind)?)));
        // Units would eat the income before a building is ever affordable, so
        // the factories wait while it saves for one.
        let saving = next.is_some();
        if let Some((kind, cost, at)) = next
            && fuel >= cost
        {
            fuel -= cost;
            orders.push(Order::Build { kind, at });
        }
        for b in bases {
            let Some(building) = world.building(b) else { continue };
            let mut buy = |kind: UnitKind, orders: &mut Vec<Order>| {
                let stats = kind.stats();
                let affordable = fuel >= stats.cost && command >= stats.command;
                if affordable {
                    fuel -= stats.cost;
                    command -= stats.command;
                    orders.push(Order::Produce { building: b, kind });
                }
                affordable
            };
            match building.kind {
                BuildingKind::Hq if building.queue.is_empty() && trucks < TRUCKS_WANTED => {
                    buy(UnitKind::Truck, orders);
                }
                BuildingKind::Factory if !saving && building.is_complete() && building.queue.len() < FACTORY_QUEUE => {
                    let queued_tanks = building.queue.iter().filter(|q| q.kind == UnitKind::Tank).count();
                    let want_tank = (tanks + queued_tanks) * RIFLEMEN_PER_TANK < riflemen;
                    // Riflemen are cheap enough to eat a tank's fuel before it
                    // adds up, so once a tank is due, wait for it.
                    let tank_due = want_tank && world.command_points(self.player) >= UnitKind::Tank.stats().command;
                    buy(if tank_due { UnitKind::Tank } else { UnitKind::Rifleman }, orders);
                }
                _ => {}
            }
        }
    }

    /// Gives the idle fighters something to do.
    fn lead(&self, world: &World, orders: &mut Vec<Order>) {
        let points = world.points();
        let near = |a: FVec2, b: FVec2, r: Fixed| (a - b).length_squared() <= r * r;
        // Fighters standing on a point that isn't fully theirs yet stay on it.
        let holding =
            |p: FVec2| points.iter().any(|(_, c)| near(p, c.at, CAPTURE_RADIUS) && !c.secured_by(self.player));
        let mut idle: Vec<(Entity, FVec2)> = Vec::new();
        let mut destinations = Vec::new();
        let mut fighters = 0;
        let (mut enemies, mut threats) = (Vec::new(), Vec::new());
        for e in world.units() {
            let (Some(owner), Some(p)) = (world.owner(e), world.position(e)) else { continue };
            let armed = world.kind(e).is_some_and(|k| k.armed());
            if owner != self.player {
                enemies.push(p);
                if armed {
                    threats.push(p);
                }
                continue;
            }
            if !armed {
                continue;
            }
            fighters += 1;
            let mover = world.mover(e).filter(|m| m.moving);
            let fighting = world.soldier(e).is_some_and(|s| s.target.is_some());
            match mover {
                Some(m) => destinations.push(m.target),
                None if holding(p) => destinations.push(p),
                None if !fighting => idle.push((e, p)),
                None => {}
            }
        }
        if idle.is_empty() {
            return;
        }
        let homes: Vec<FVec2> =
            world.buildings_of(self.player).iter().filter_map(|b| Some(world.building(*b)?.centre)).collect();
        if let Some(threat) = threats.iter().find(|t| homes.iter().any(|h| near(**t, *h, ALARM_RANGE))) {
            let units = idle.iter().map(|(e, _)| *e).collect();
            orders.push(Order::AttackMove { units, target: *threat });
            return;
        }
        let home = world.hq(self.player).and_then(|e| world.building(e)).map(|b| b.centre);
        if let Some(home) = home {
            let mut wanted: Vec<FVec2> = points
                .iter()
                .filter(|(_, c)| !c.secured_by(self.player))
                .map(|(_, c)| c.at)
                .filter(|at| !destinations.iter().any(|d| near(*d, *at, CAPTURE_RADIUS)))
                .collect();
            wanted.sort_by_key(|at| (*at - home).length_squared());
            let more = wanted.len() > SQUADS_PER_DECISION;
            for at in wanted.into_iter().take(SQUADS_PER_DECISION) {
                idle.sort_by_key(|(e, p)| ((*p - at).length_squared(), *e));
                let units: Vec<Entity> = idle.drain(..CAPTURE_SQUAD.min(idle.len())).map(|(e, _)| e).collect();
                if units.is_empty() {
                    return;
                }
                orders.push(Order::AttackMove { units, target: at });
            }
            if more {
                return; // the rest are for the points still to be taken
            }
        }
        let enemy_hq =
            (0..crate::PLAYERS).filter(|p| *p != self.player).find_map(|p| Some(world.building(world.hq(p)?)?.dock));
        let whole_army = enemy_hq.is_none() && idle.len() == fighters;
        if idle.is_empty() || (idle.len() < PUSH_GROUP && !whole_army) {
            return;
        }
        let target = match enemy_hq {
            Some(at) => at,
            None if enemies.is_empty() => return,
            None => {
                let sum = enemies.iter().fold(FVec2::ZERO, |s, p| s + *p);
                sum * (Fixed::ONE / Fixed::from_int(enemies.len() as i32))
            }
        };
        // Index order, so formation slots don't depend on the sorting above.
        let mut units: Vec<Entity> = idle.into_iter().map(|(e, _)| e).collect();
        units.sort_unstable();
        orders.push(Order::AttackMove { units, target });
    }
}
