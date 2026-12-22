//! Placing buildings, and keeping flow fields right as the map changes.
//!
//! A placed building blocks its ground at once, so every flow field may now
//! run through it. Rebuilding them all in one tick would stall the game, so
//! they are marked stale and rebuilt one a tick, lowest id first. Units on
//! a stale field still can't enter the building; at worst they slide along
//! its wall for a second or so until their field catches up.

use super::{BuildingKind, FieldId, World};
use crate::PlayerId;
use crate::nav::FlowField;
use im_core::{FVec2, Fixed};
use im_ecs::Entity;

/// A new building must stand within this distance of one its owner has.
pub const BUILD_RADIUS: Fixed = Fixed::from_int(32);
/// Flow fields rebuilt each tick after the map changes.
pub const FIELD_REBUILDS_PER_TICK: usize = 1;
/// Clear ground kept around units, doors, rally points and deposits.
const CLEARANCE: Fixed = Fixed::from_int(2);

/// Why a building can't go somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Players can't build this kind.
    NotBuildable,
    NotEnoughFuel,
    /// A cliff, another building or the map edge is in the way.
    Blocked,
    /// Too far from the player's other buildings.
    TooFar,
    /// A unit, a door, a rally point or a deposit is in the way.
    Occupied,
}

impl Refusal {
    pub fn reason(self) -> &'static str {
        match self {
            Refusal::NotBuildable => "Can't build that",
            Refusal::NotEnoughFuel => "Not enough fuel",
            Refusal::Blocked => "Needs clear, level ground",
            Refusal::TooFar => "Too far from your buildings",
            Refusal::Occupied => "Something is in the way",
        }
    }
}

impl World {
    /// Whether `player` could place a `kind` near `at` now, and where its
    /// footprint would be centred. The same check decides the order, so a
    /// client can show it before the player commits.
    pub fn can_place(&self, player: PlayerId, kind: BuildingKind, at: FVec2) -> Result<FVec2, Refusal> {
        let cost = kind.cost().ok_or(Refusal::NotBuildable)?;
        let ((i0, j0), centre) = self.footprint_at(kind, at);
        let n = kind.footprint();
        let cells = self.nav.cells();
        // The outermost cells are beyond where units may go.
        let inside = i0 > 0 && j0 > 0 && i0 + n < cells && j0 + n < cells;
        let clear = (j0..j0 + n).all(|j| (i0..i0 + n).all(|i| !self.nav.is_blocked(j * cells + i)));
        if !inside || !clear {
            return Err(Refusal::Blocked);
        }
        let near = self
            .buildings
            .iter()
            .any(|(_, b)| b.owner == player && (b.centre - centre).length_squared() <= BUILD_RADIUS * BUILD_RADIUS);
        if !near {
            return Err(Refusal::TooFar);
        }
        let half = self.nav_cell_size() * Fixed::from_ratio(n as i32, 2) + CLEARANCE;
        let covers = |p: FVec2| (p.x - centre.x).abs() < half && (p.y - centre.y).abs() < half;
        let occupied = self.positions.iter().any(|(_, p)| covers(*p))
            || self.buildings.iter().any(|(_, b)| covers(b.dock) || covers(b.rally))
            || self.deposits.iter().any(|(_, d)| covers(d.at));
        if occupied {
            return Err(Refusal::Occupied);
        }
        if self.fuel[player as usize] < cost {
            return Err(Refusal::NotEnoughFuel);
        }
        Ok(centre)
    }

    /// Carries out a build order, ignoring one [`World::can_place`] refuses.
    pub(super) fn build(&mut self, player: PlayerId, kind: BuildingKind, at: FVec2) {
        let (Ok(_), Some(cost)) = (self.can_place(player, kind, at), kind.cost()) else { return };
        self.fuel[player as usize] -= cost;
        let (origin, centre) = self.block_footprint(kind, at);
        self.stale_fields = self.fields.keys().copied().collect();
        self.finish_building(player, kind, origin, centre, 0);
    }

    /// Advances every site by a tick.
    pub(super) fn construct(&mut self) {
        for (_, b) in self.buildings.iter_mut() {
            if !b.is_complete() {
                b.built += 1;
            }
        }
    }

    /// Rebuilds the next few stale flow fields on the current map.
    pub(super) fn refresh_fields(&mut self) {
        for _ in 0..FIELD_REBUILDS_PER_TICK {
            let Some(id) = self.stale_fields.pop_first() else { return };
            // A field dropped since it was marked needs no rebuilding.
            if let Some(field) = self.fields.get_mut(&id) {
                *field = FlowField::build(&self.nav, field.goal());
            }
        }
    }

    /// Flow fields still waiting to be rebuilt after a map change.
    pub fn stale_field_ids(&self) -> impl Iterator<Item = FieldId> + '_ {
        self.stale_fields.iter().copied()
    }

    /// An open spot for a `kind` near `player`'s HQ, closest rings first; for
    /// the AI, which has no eyes to pick one.
    pub fn find_site(&self, player: PlayerId, kind: BuildingKind) -> Option<FVec2> {
        const DIAGONAL: Fixed = Fixed::from_ratio(7, 10);
        let (one, zero) = (Fixed::ONE, Fixed::ZERO);
        let directions = [
            (one, zero),
            (DIAGONAL, DIAGONAL),
            (zero, one),
            (-DIAGONAL, DIAGONAL),
            (-one, zero),
            (-DIAGONAL, -DIAGONAL),
            (zero, -one),
            (DIAGONAL, -DIAGONAL),
        ];
        let hq: Entity = self
            .entities
            .iter()
            .find(|e| self.buildings.get(*e).is_some_and(|b| b.owner == player && b.kind == BuildingKind::Hq))?;
        let home = self.buildings.get(hq)?.centre;
        (3..=8).map(|ring| Fixed::from_int(ring * 4)).find_map(|radius| {
            directions
                .iter()
                .map(|&(x, y)| home + FVec2::new(x, y) * radius)
                .find(|&at| matches!(self.can_place(player, kind, at), Ok(_) | Err(Refusal::NotEnoughFuel)))
        })
    }
}
