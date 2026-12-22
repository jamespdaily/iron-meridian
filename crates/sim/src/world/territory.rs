//! Capture points: ground worth holding.
//!
//! Fighters standing in a point's ring take it if no enemy fighter stands
//! there too. Taking a held point first drains the holder's grip, then builds
//! the taker's, so a point changes hands through neutral. Held points pay
//! Command Points and raise the army-size limit.

use super::{PLAYERS, World};
use crate::PlayerId;
use crate::nav::UNREACHABLE;
use im_core::{FVec2, Fixed};
use im_ecs::Entity;

/// Fighters this close to a point's centre count as standing on it.
pub const CAPTURE_RADIUS: Fixed = Fixed::from_int(10);
/// Ticks of standing alone on a neutral point to take it.
pub const CAPTURE_TICKS: u32 = 10 * 20;
/// Every held point pays one Command Point this often, in ticks.
pub const COMMAND_INTERVAL: u64 = 10 * 20;
/// Command Points each player starts with: enough for two tanks.
pub const START_COMMAND: i32 = 40;
/// Army-size limit with no points held, and what each held point adds.
pub const BASE_SUPPLY: u32 = 30;
pub const SUPPLY_PER_POINT: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapturePoint {
    pub at: FVec2,
    /// Who holds it, or is taking it; `None` once nobody has any grip on it.
    pub side: Option<PlayerId>,
    /// `side`'s grip, up to [`CAPTURE_TICKS`].
    pub grip: u32,
    /// `side` completed the capture, and holds the point until its grip is gone.
    pub held: bool,
}

impl CapturePoint {
    pub fn owner(&self) -> Option<PlayerId> {
        self.side.filter(|_| self.held)
    }

    /// Held at full grip: nothing left to do here.
    pub fn secured_by(&self, player: PlayerId) -> bool {
        self.owner() == Some(player) && self.grip == CAPTURE_TICKS
    }

    /// One tick with `present[p]` saying whether player `p` has fighters here.
    fn advance(&mut self, present: [bool; PLAYERS as usize]) {
        let mut here = (0..PLAYERS).filter(|p| present[*p as usize]);
        match (here.next(), here.next()) {
            (Some(_), Some(_)) => {} // contested: nothing moves
            (Some(p), None) if self.side == Some(p) => self.strengthen(),
            (Some(p), None) if self.side.is_none() => {
                self.side = Some(p);
                self.strengthen();
            }
            (Some(_), None) => self.weaken(),
            // Left alone, a held point recovers and a part capture fades.
            (None, _) if self.held => self.strengthen(),
            (None, _) => self.weaken(),
        }
    }

    fn strengthen(&mut self) {
        self.grip = (self.grip + 1).min(CAPTURE_TICKS);
        self.held |= self.grip == CAPTURE_TICKS;
    }

    fn weaken(&mut self) {
        self.grip = self.grip.saturating_sub(1);
        if self.grip == 0 {
            self.side = None;
            self.held = false;
        }
    }
}

impl World {
    /// Places five points: two on each side and one in the middle, the same
    /// distance from both bases.
    pub(super) fn place_points(&mut self) {
        let size = self.terrain.size();
        let hq = self.hq(0).and_then(|e| self.buildings.get(e));
        let field = hq.and_then(|b| self.fields.get(&b.dock_field)).cloned();
        for (x, y) in [(6, 5), (6, 15), (10, 10), (14, 5), (14, 15)] {
            let at = FVec2::new(size * Fixed::from_ratio(x, 20), size * Fixed::from_ratio(y, 20));
            // Somewhere armies can walk to, not on a sealed plateau.
            let cell = self.nav.cell_at(at);
            let reachable = |c: u32| field.as_ref().is_none_or(|f| f.cost(c) != UNREACHABLE);
            let at = match self.nav.nearest(cell, reachable) {
                Some(c) if c != cell => self.nav.centre(c),
                _ => at,
            };
            let e = self.entities.spawn();
            self.points.insert(e, CapturePoint { at, side: None, grip: 0, held: false });
        }
    }

    /// Moves every point's capture on by a tick and pays its holder.
    pub(super) fn run_points(&mut self) {
        let pay = (self.tick + 1).is_multiple_of(COMMAND_INTERVAL);
        let World { points, positions, kinds, owners, command, .. } = self;
        for (_, point) in points.iter_mut() {
            let mut present = [false; PLAYERS as usize];
            for (e, at) in positions.iter() {
                if (*at - point.at).length_squared() <= CAPTURE_RADIUS * CAPTURE_RADIUS
                    && kinds.get(e).is_some_and(|k| k.armed())
                    && let Some(owner) = owners.get(e)
                {
                    present[*owner as usize] = true;
                }
            }
            point.advance(present);
            if pay && let Some(owner) = point.owner() {
                command[owner as usize] += 1;
            }
        }
    }

    /// Capture points in index order.
    pub fn points(&self) -> Vec<(Entity, CapturePoint)> {
        self.entities.iter().filter_map(|e| Some((e, *self.points.get(e)?))).collect()
    }

    /// Command Points `player` can spend.
    pub fn command_points(&self, player: PlayerId) -> i32 {
        self.command[player as usize]
    }

    /// Most supply `player`'s units may take, from the ground it holds.
    pub fn supply_cap(&self, player: PlayerId) -> u32 {
        let held = self.points.iter().filter(|(_, p)| p.owner() == Some(player)).count() as u32;
        BASE_SUPPLY + held * SUPPLY_PER_POINT
    }
}
