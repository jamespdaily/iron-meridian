//! A computer opponent. It issues commands like a player does, decided only
//! from the world, so every peer computes the same ones.

use crate::{BuildingKind, Command, Order, PlayerId, TICK_RATE, UnitKind, World};
use im_core::{FVec2, Fixed};

/// The AI holds its army back this long before the first push.
pub const FIRST_PUSH_TICK: u64 = 30 * TICK_RATE as u64;
/// Ticks between push decisions after that.
pub const THINK_INTERVAL: u64 = 5 * TICK_RATE as u64;
/// Ticks between spending decisions.
pub const SPEND_INTERVAL: u64 = 2 * TICK_RATE as u64;
/// Idle fighters it waits for before pushing, unless its whole army is idle.
pub const PUSH_GROUP: usize = 8;
/// Trucks it keeps.
pub const TRUCKS_WANTED: usize = 5;
/// Units it keeps queued at each factory.
const FACTORY_QUEUE: usize = 2;
/// Buildings it adds, in order, each once it has this many fighters to hold
/// the ground: the count of that kind it wants, and the fighters needed.
const EXPANSION: [(BuildingKind, usize, usize); 2] = [(BuildingKind::Refinery, 2, 8), (BuildingKind::Factory, 2, 14)];
/// Riflemen per tank it aims for.
const RIFLEMEN_PER_TANK: usize = 3;

/// Keeps its trucks and factories busy, expands once it has an army to hold
/// the ground, and pushes idle fighters at the middle of the enemy army once
/// enough have gathered.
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
            orders.extend(self.push(world));
        }
        orders.into_iter().map(|order| Command { player: self.player, order }).collect()
    }

    fn spend(&self, world: &World, orders: &mut Vec<Order>) {
        let mut fuel = world.fuel(self.player);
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
                let cost = kind.stats().cost;
                let affordable = fuel >= cost;
                if affordable {
                    fuel -= cost;
                    orders.push(Order::Produce { building: b, kind });
                }
                affordable
            };
            match building.kind {
                BuildingKind::Hq if building.queue.is_empty() && trucks < TRUCKS_WANTED => {
                    buy(UnitKind::Truck, orders);
                }
                BuildingKind::Factory if !saving && building.is_complete() && building.queue.len() < FACTORY_QUEUE => {
                    let queued_tanks = building.queue.iter().filter(|k| **k == UnitKind::Tank).count();
                    let want_tank = (tanks + queued_tanks) * RIFLEMEN_PER_TANK < riflemen;
                    if !(want_tank && buy(UnitKind::Tank, orders)) {
                        buy(UnitKind::Rifleman, orders);
                    }
                }
                _ => {}
            }
        }
    }

    fn push(&self, world: &World) -> Option<Order> {
        let mut idle = Vec::new();
        let mut fighters = 0;
        let (mut sum, mut enemies) = (FVec2::ZERO, 0);
        for e in world.units() {
            let (Some(owner), Some(p)) = (world.owner(e), world.position(e)) else { continue };
            if owner != self.player {
                sum += p;
                enemies += 1;
                continue;
            }
            if !world.kind(e).is_some_and(|k| k.armed()) {
                continue;
            }
            fighters += 1;
            let moving = world.mover(e).is_some_and(|m| m.moving);
            let fighting = world.soldier(e).is_some_and(|s| s.target.is_some());
            if !moving && !fighting {
                idle.push(e);
            }
        }
        if idle.is_empty() || enemies == 0 || (idle.len() < PUSH_GROUP && idle.len() < fighters) {
            return None;
        }
        let target = sum * (Fixed::ONE / Fixed::from_int(enemies));
        Some(Order::AttackMove { units: idle, target })
    }
}
