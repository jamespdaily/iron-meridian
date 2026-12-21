//! A computer opponent. It issues commands like a player does, decided only
//! from the world, so every peer computes the same ones.

use crate::{Command, Order, PlayerId, TICK_RATE, World};
use im_core::{FVec2, Fixed};

/// The AI holds its army back this long before the first push.
pub const FIRST_PUSH_TICK: u64 = 30 * TICK_RATE as u64;
/// Ticks between decisions after that.
pub const THINK_INTERVAL: u64 = 5 * TICK_RATE as u64;

/// Pushes every idle unit at the middle of the enemy army.
#[derive(Clone, Copy, Debug)]
pub struct PushAi {
    pub player: PlayerId,
}

impl PushAi {
    pub fn new(player: PlayerId) -> PushAi {
        PushAi { player }
    }

    /// The command to issue this tick, if any.
    pub fn think(&self, world: &World) -> Option<Command> {
        let tick = world.tick();
        if tick < FIRST_PUSH_TICK || !(tick - FIRST_PUSH_TICK).is_multiple_of(THINK_INTERVAL) {
            return None;
        }
        let mut idle = Vec::new();
        let (mut sum, mut enemies) = (FVec2::ZERO, 0);
        for e in world.units() {
            let (Some(owner), Some(p)) = (world.owner(e), world.position(e)) else { continue };
            if owner != self.player {
                sum += p;
                enemies += 1;
                continue;
            }
            let moving = world.mover(e).is_some_and(|m| m.moving);
            let fighting = world.soldier(e).is_some_and(|s| s.target.is_some());
            if !moving && !fighting {
                idle.push(e);
            }
        }
        if idle.is_empty() || enemies == 0 {
            return None;
        }
        let target = sum * (Fixed::ONE / Fixed::from_int(enemies));
        Some(Command { player: self.player, order: Order::AttackMove { units: idle, target } })
    }
}
