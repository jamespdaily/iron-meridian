//! How units hold themselves: which way they face, where turrets point,
//! recoil and stride. None of it affects the simulation, which has no
//! headings; it is worked out from how units move and what they shoot.

use glam::Vec2;
use im_ecs::Entity;
use im_sim::{Snapshot, UnitKind, UnitView};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

/// Metres in one tick below which a unit is being jostled rather than moving.
const MOVING: f32 = 0.06;
/// Ticks a turret stays on its target after a shot.
const HOLD_AIM: u32 = 50;
/// Seconds in a tick.
const TICK: f32 = 0.05;
/// How much of its recoil a gun keeps each tick.
const RECOIL_LEFT: f32 = 0.72;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    /// Radians about the vertical; 0 faces +z and a quarter turn faces +x.
    pub heading: f32,
    /// Which way its weapon points, the same way round.
    pub aim: f32,
    /// 1 as it fires, falling to 0.
    pub recoil: f32,
    /// Metres walked or driven so far.
    pub travel: f32,
    /// 0 standing to 1 in full stride.
    pub stride: f32,
    /// 0 with its weapon at rest to 1 with it up and aimed.
    pub ready: f32,
    /// Seconds since it was first seen.
    pub age: f32,
}

struct Track {
    prev: Pose,
    cur: Pose,
    hold_aim: u32,
    /// The last tick the unit was seen; older ones are dropped.
    tick: u64,
}

#[derive(Default)]
pub struct Poses {
    tracks: HashMap<Entity, Track>,
    /// How units that died in the last tick stood.
    lost: HashMap<Entity, Pose>,
}

/// The heading that looks along `d`, given as (x, z).
pub fn heading_of(d: Vec2) -> f32 {
    d.x.atan2(d.y)
}

/// The shortest turn from `a` to `b`.
fn turn_between(a: f32, b: f32) -> f32 {
    (b - a + PI).rem_euclid(TAU) - PI
}

fn turn_towards(a: f32, b: f32, most: f32) -> f32 {
    a + turn_between(a, b).clamp(-most, most)
}

fn ground(p: [f32; 3]) -> Vec2 {
    Vec2::new(p[0], p[2])
}

/// Radians a tick a body and a weapon can turn.
fn turn_rates(kind: UnitKind) -> (f32, f32) {
    match kind {
        UnitKind::Rifleman => (0.6, 0.6),
        UnitKind::Tank => (0.16, 0.2),
        UnitKind::Truck => (0.22, 0.22),
    }
}

impl Poses {
    /// Moves every pose on by the tick that led from `prev` to `cur`. Units
    /// seen for the first time face `middle`, the map's centre.
    pub fn advance(&mut self, prev: &Snapshot, cur: &Snapshot, middle: Vec2) {
        let mut old = prev.units.iter().peekable();
        for unit in &cur.units {
            while old.next_if(|o| o.entity.index() < unit.entity.index()).is_some() {}
            let from = old.peek().filter(|o| o.entity == unit.entity).map_or(unit.position, |o| o.position);
            self.advance_unit(unit, ground(unit.position) - ground(from), middle, cur.tick);
        }
        for shot in &cur.shots {
            if let Some(track) = self.tracks.get_mut(&shot.by) {
                track.cur.recoil = 1.0;
                track.cur.ready = track.cur.ready.max(0.85);
                track.hold_aim = HOLD_AIM;
                track.cur.aim = heading_of(ground(shot.to) - ground(shot.from));
            }
        }
        self.lost.clear();
        self.tracks.retain(|e, t| {
            let alive = t.tick == cur.tick;
            if !alive {
                self.lost.insert(*e, t.cur);
            }
            alive
        });
    }

    fn advance_unit(&mut self, unit: &UnitView, moved: Vec2, middle: Vec2, tick: u64) {
        let track = self.tracks.entry(unit.entity).or_insert_with(|| {
            let heading = heading_of(middle - ground(unit.position));
            let pose = Pose { heading, aim: heading, ..Pose::default() };
            Track { prev: pose, cur: pose, hold_aim: 0, tick }
        });
        track.tick = tick;
        track.prev = track.cur;
        track.hold_aim = track.hold_aim.saturating_sub(1);
        let (body, weapon) = turn_rates(unit.kind);
        let pose = &mut track.cur;
        let distance = moved.length();
        let moving = distance > MOVING;
        if moving {
            pose.heading = turn_towards(pose.heading, heading_of(moved), body);
            pose.travel += distance;
        } else if track.hold_aim > 0 && unit.kind == UnitKind::Rifleman {
            // A man turns his whole body to shoot.
            pose.heading = turn_towards(pose.heading, pose.aim, body);
        }
        if track.hold_aim == 0 {
            pose.aim = turn_towards(pose.aim, pose.heading, weapon);
        }
        pose.stride += (if moving { 1.0 } else { 0.0 } - pose.stride) * 0.35;
        pose.ready += (if track.hold_aim > 0 { 1.0 } else { 0.0 } - pose.ready) * 0.3;
        pose.age += TICK;
        pose.recoil *= RECOIL_LEFT;
    }

    /// How a unit that died in the last tick stood.
    pub fn last_of(&self, unit: Entity) -> Pose {
        self.lost.get(&unit).copied().unwrap_or_default()
    }

    /// A unit's pose `alpha` (0 to 1) of the way through the current tick.
    pub fn at(&self, unit: Entity, alpha: f32) -> Pose {
        let Some(Track { prev, cur, .. }) = self.tracks.get(&unit) else { return Pose::default() };
        let mix = |a: f32, b: f32| a + (b - a) * alpha;
        Pose {
            heading: prev.heading + turn_between(prev.heading, cur.heading) * alpha,
            aim: prev.aim + turn_between(prev.aim, cur.aim) * alpha,
            // A shot kicks at once; only the return is smooth.
            recoil: if cur.recoil > prev.recoil { cur.recoil } else { mix(prev.recoil, cur.recoil) },
            travel: mix(prev.travel, cur.travel),
            stride: mix(prev.stride, cur.stride),
            ready: mix(prev.ready, cur.ready),
            age: mix(prev.age, cur.age),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_sim::ShotView;
    use std::f32::consts::FRAC_PI_2;

    fn tank(tick: u64, x: f32, z: f32) -> Snapshot {
        let unit = UnitView {
            entity: Entity::from_parts(3, 0),
            position: [x, 1.0, z],
            size: 2.4,
            kind: UnitKind::Tank,
            owner: 0,
            health: 1.0,
            cargo: 0,
        };
        Snapshot { tick, units: vec![unit], ..Snapshot::default() }
    }

    fn pose(p: &Poses) -> Pose {
        p.at(Entity::from_parts(3, 0), 1.0)
    }

    #[test]
    fn a_new_unit_faces_the_middle_then_turns_the_way_it_drives() {
        let mut p = Poses::default();
        let mut last = tank(0, 10.0, 10.0);
        p.advance(&last, &last, Vec2::new(10.0, 50.0));
        assert!(pose(&p).heading.abs() < 1e-5, "+z, towards the middle");
        for tick in 1..40 {
            let next = tank(tick, 10.0 + tick as f32 * 0.2, 10.0);
            p.advance(&last, &next, Vec2::ZERO);
            last = next;
        }
        let end = pose(&p);
        assert!((end.heading - FRAC_PI_2).abs() < 1e-4, "+x is a quarter turn: {}", end.heading);
        assert!((end.travel - 39.0 * 0.2).abs() < 1e-3);
        assert!(end.stride > 0.99);
    }

    #[test]
    fn a_nudge_does_not_turn_it() {
        let mut p = Poses::default();
        let (a, b) = (tank(0, 10.0, 10.0), tank(1, 10.03, 10.0));
        p.advance(&a, &a, Vec2::new(10.0, 50.0));
        p.advance(&a, &b, Vec2::ZERO);
        assert_eq!((pose(&p).heading, pose(&p).travel), (0.0, 0.0));
    }

    #[test]
    fn a_shot_points_the_gun_and_kicks_then_the_gun_comes_back() {
        let mut p = Poses::default();
        let still = tank(0, 10.0, 10.0);
        p.advance(&still, &still, Vec2::new(10.0, 50.0));
        let mut firing = tank(1, 10.0, 10.0);
        let by = firing.units[0].entity;
        firing.shots.push(ShotView { by, from: [10.0, 1.0, 10.0], to: [4.0, 1.0, 10.0] });
        p.advance(&still, &firing, Vec2::ZERO);
        let fired = pose(&p);
        assert!((fired.aim + FRAC_PI_2).abs() < 1e-5, "towards -x: {}", fired.aim);
        assert_eq!((fired.recoil, fired.heading), (1.0, 0.0), "a tank's hull stays put");
        assert_eq!(p.at(by, 0.0).recoil, 1.0, "the kick is not eased in");
        for tick in 2..100 {
            p.advance(&still, &tank(tick, 10.0, 10.0), Vec2::ZERO);
        }
        assert!(pose(&p).recoil < 1e-3 && pose(&p).aim.abs() < 1e-3);
    }

    #[test]
    fn turns_take_the_short_way_round() {
        assert!((turn_between(3.0, -3.0) - (TAU - 6.0)).abs() < 1e-5);
        assert!((turn_towards(3.1, -3.1, 1.0) - (3.1 + TAU - 6.2)).abs() < 1e-5);
    }

    #[test]
    fn dead_units_are_forgotten() {
        let mut p = Poses::default();
        let a = tank(0, 1.0, 1.0);
        p.advance(&a, &a, Vec2::ZERO);
        p.advance(&a, &Snapshot { tick: 1, ..Snapshot::default() }, Vec2::ZERO);
        assert!(p.tracks.is_empty());
    }
}
