//! Orders. Player input, AI and the network all produce the same commands.

use crate::{BuildingKind, UnitKind};
use im_core::FVec2;
use im_ecs::Entity;
use std::collections::BTreeMap;

/// A player slot. Player 0 is the local player in single-player games.
pub type PlayerId = u8;

/// An order from one player. The simulation applies it only to units that player owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub player: PlayerId,
    pub order: Order,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// Move the units to `target` in a square formation, then hold there,
    /// ignoring enemies on the way.
    MoveTo { units: Vec<Entity>, target: FVec2 },
    /// Halt where they stand, dropping any target.
    Stop { units: Vec<Entity> },
    /// Chase and shoot one enemy unit, or go and shoot one enemy building, until it is gone.
    Attack { units: Vec<Entity>, target: Entity },
    /// Move like `MoveTo`, but fight any enemy met on the way, then carry on.
    AttackMove { units: Vec<Entity>, target: FVec2 },
    /// Queue a unit at a building, paying for it now.
    Produce { building: Entity, kind: UnitKind },
    /// Take the unit with this number off a building's queue, or the last one, refunding it.
    CancelProduction { building: Entity, number: Option<u32> },
    /// Pay for a building and start it at `at`. Construction needs no
    /// worker: the site finishes by itself after the building's build time.
    Build { kind: BuildingKind, at: FVec2 },
    /// Send a building's new units to `target`.
    SetRally { building: Entity, target: FVec2 },
}

/// Commands waiting for the tick they are due on, in issue order.
#[derive(Clone, Debug, Default)]
pub struct CommandSchedule {
    by_tick: BTreeMap<u64, Vec<Command>>,
}

impl CommandSchedule {
    pub fn new() -> CommandSchedule {
        CommandSchedule::default()
    }

    pub fn schedule(&mut self, tick: u64, command: Command) {
        self.by_tick.entry(tick).or_default().push(command);
    }

    /// Removes and returns the commands due on `tick`.
    pub fn take(&mut self, tick: u64) -> Vec<Command> {
        self.by_tick.remove(&tick).unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.by_tick.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_come_out_on_their_tick_in_issue_order() {
        let mut s = CommandSchedule::new();
        let a = Command { player: 0, order: Order::Stop { units: vec![] } };
        let b = Command { player: 1, order: Order::MoveTo { units: vec![], target: FVec2::ZERO } };
        s.schedule(5, a.clone());
        s.schedule(3, b.clone());
        s.schedule(5, b.clone());
        assert_eq!(s.take(4), vec![]);
        assert_eq!(s.take(3), vec![b.clone()]);
        assert_eq!(s.take(5), vec![a, b]);
        assert!(s.is_empty());
    }
}
