//! What the player is told: something finished, by ear, or a base under attack, by ear and on screen.

use glam::Vec2;
use im_audio::Tone;
use im_sim::{BuildingKind, PlayerId, Snapshot, TICK_RATE, UnitKind};

/// Ticks between one alarm and the next.
const ALARM_REST: u64 = 20 * TICK_RATE as u64;

/// Ticks a warning stays up after the last hit.
const WARNING_TICKS: u64 = 8 * TICK_RATE as u64;

/// Something of the player's is being hit where they may not see it.
#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    pub text: String,
    /// Where on the map, (x, z).
    pub at: Vec2,
    until: u64,
}

/// What a building is called when there is no time to lose.
fn short(kind: BuildingKind) -> &'static str {
    if kind == BuildingKind::Hq { "HQ" } else { kind.name() }
}

#[derive(Default)]
pub struct Notices {
    pub warning: Option<Warning>,
    /// The tick the alarm may next sound.
    alarm_from: u64,
}

impl Notices {
    /// What `player` should hear about the tick from `prev` to `cur`.
    pub fn of(&mut self, prev: &Snapshot, cur: &Snapshot, player: PlayerId) -> Vec<Tone> {
        let mut out = Vec::new();
        let was_there = |i: u32| prev.units.binary_search_by_key(&i, |u| u.entity.index()).is_ok();
        let new_unit = cur.units.iter().any(|u| u.owner == player && !was_there(u.entity.index()));
        let old = |e| prev.buildings.iter().find(|b| b.entity == e);
        let mut own = cur.buildings.iter().filter(|b| b.owner == player);
        let finished = own.clone().any(|b| b.built >= 1.0 && old(b.entity).is_some_and(|o| o.built < 1.0));
        if new_unit || finished {
            out.push(Tone::Ready);
        }
        // Soldiers under fire speak for themselves; a base or a truck may be out of sight.
        let hit = own.find(|b| old(b.entity).is_some_and(|o| b.health < o.health)).map(|b| (short(b.kind), b.centre));
        let hit = hit.or_else(|| {
            let mut trucks = cur.units.iter().filter(|u| u.owner == player && u.kind == UnitKind::Truck);
            let hurt = trucks.find(|u| {
                let old = prev.units.binary_search_by_key(&u.entity.index(), |o| o.entity.index());
                old.is_ok_and(|i| prev.units[i].entity == u.entity && u.health < prev.units[i].health)
            });
            hurt.map(|u| (u.kind.name(), u.position))
        });
        if self.warning.as_ref().is_some_and(|w| w.until <= cur.tick) {
            self.warning = None;
        }
        if let Some((name, at)) = hit {
            // One warning at a time, or two buildings under fire would flicker between them.
            let new = || Warning { text: format!("{name} under attack"), at: Vec2::new(at[0], at[2]), until: 0 };
            self.warning.get_or_insert_with(new).until = cur.tick + WARNING_TICKS;
            if cur.tick >= self.alarm_from {
                self.alarm_from = cur.tick + ALARM_REST;
                out.push(Tone::UnderAttack);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_ecs::Entity;
    use im_sim::UnitView;

    fn truck(i: u32, owner: PlayerId, health: f32) -> UnitView {
        UnitView {
            entity: Entity::from_parts(i, 0),
            position: [0.0; 3],
            kind: UnitKind::Truck,
            size: 2.8,
            owner,
            health,
            cargo: 0,
        }
    }

    fn at(tick: u64, units: &[UnitView]) -> Snapshot {
        Snapshot { tick, units: units.to_vec(), ..Snapshot::default() }
    }

    #[test]
    fn the_alarm_sounds_for_your_own_and_then_rests() {
        let mut n = Notices::default();
        let hurt = |n: &mut Notices, tick: u64, owner| {
            n.of(&at(tick - 1, &[truck(1, owner, 0.9)]), &at(tick, &[truck(1, owner, 0.8)]), 0)
        };
        assert_eq!(hurt(&mut n, 5, 1), []);
        assert_eq!(hurt(&mut n, 6, 0), [Tone::UnderAttack]);
        assert_eq!(hurt(&mut n, 7, 0), []);
        assert_eq!(hurt(&mut n, 6 + ALARM_REST, 0), [Tone::UnderAttack]);
        assert_eq!(n.warning.as_ref().map(|w| w.text.as_str()), Some("Truck under attack"));
        let quiet = at(7 + ALARM_REST + WARNING_TICKS, &[truck(1, 0, 0.8)]);
        n.of(&quiet, &quiet, 0);
        assert_eq!(n.warning, None);
    }

    #[test]
    fn a_new_unit_of_yours_rings_the_bell() {
        let mut n = Notices::default();
        let before = at(1, &[truck(1, 0, 1.0)]);
        assert_eq!(n.of(&before, &at(2, &[truck(1, 0, 1.0), truck(2, 0, 1.0)]), 0), [Tone::Ready]);
        assert_eq!(n.of(&before, &at(2, &[truck(1, 0, 1.0), truck(2, 1, 1.0)]), 0), []);
        assert_eq!(n.of(&before, &at(2, &[]), 0), []);
    }
}
