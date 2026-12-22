//! What the player sees and hears happen: shots, explosions, wrecks, smoke, and
//! marks on the ground. All of it is worked out from the simulation's snapshots a
//! tick at a time, and none of it feeds back.

mod particles;

use crate::models::{self, TRUCK_EXHAUST};
use crate::pose::{Pose, Poses};
use crate::scene::{self, Look, Standing, TerrainView, building_floor};
use glam::{Affine3A, Quat, Vec2, Vec3};
use im_audio::{Cue, Hum, Sound, Source};
use im_ecs::Entity;
use im_render::{DrawList, Mark};
use im_sim::{BuildingKind, BuildingView, Snapshot, UnitKind, UnitView};
use particles::Particles;

/// Seconds a wreck lies there, a fallen man, and the ruin of a building.
const WRECK_LIFE: f32 = 26.0;
const BODY_LIFE: f32 = 14.0;
const RUIN_LIFE: f32 = 45.0;
/// How high rubble stands against the building it was.
const RUBBLE: f32 = 0.085;
/// Seconds at the end over which a wreck sinks out of sight.
const SINKING: f32 = 4.0;
/// Seconds a building takes to come down.
const COLLAPSE: f32 = 2.6;
/// Laid over wrecks: soot.
const CHARRED: [f32; 4] = [0.012, 0.011, 0.010, 0.86];

/// A dead unit, lying where it fell.
struct Wreck {
    unit: UnitView,
    pose: Pose,
    age: f32,
}

struct Ruin {
    building: BuildingView,
    age: f32,
}

/// Something due to happen shortly.
enum Event {
    Bullet { at: Vec3, hard: bool },
    Burst { at: Vec3, size: f32 },
}

#[derive(Default)]
pub struct Effects {
    air: Particles,
    wrecks: Vec<Wreck>,
    ruins: Vec<Ruin>,
    /// Seconds until each event.
    due: Vec<(f32, Event)>,
    marks: Vec<Mark>,
    /// What was to be heard, until someone takes it.
    pub cues: Vec<Cue>,
    /// What is making a steady noise as of the last tick.
    pub sources: Vec<Source>,
}

fn find(units: &[UnitView], e: Entity) -> Option<&UnitView> {
    let i = units.binary_search_by_key(&e.index(), |u| u.entity.index()).ok()?;
    (units[i].entity == e).then_some(&units[i])
}

fn flat(p: [f32; 3]) -> Vec2 {
    Vec2::new(p[0], p[2])
}

/// Where a unit's origin is: on the ground, facing `heading`.
fn footing(terrain: &TerrainView, u: &UnitView, heading: f32) -> Affine3A {
    let (foot, slope) = scene::footing(terrain, flat(u.position), u.size);
    Affine3A::from_rotation_translation(slope * Quat::from_rotation_y(heading), foot)
}

/// What is left of a unit `age` seconds after it died at `foot`: a man goes over
/// on his back or his face and lies along the ground, and a vehicle stays put
/// and burns.
fn remains(w: &Wreck, age: f32, foot: Vec3, terrain: &TerrainView) -> Look {
    let look = Look::of(&w.unit);
    if w.unit.kind != UnitKind::Rifleman {
        return Look { tint: CHARRED, ..look };
    }
    let limp = (age / 0.45).min(1.0);
    // His pack props him up when he lands on it.
    let (way, lift) = if w.unit.entity.index().is_multiple_of(2) { (1.0, 0.16) } else { (-1.0, 0.24) };
    let heading = Quat::from_rotation_y(w.pose.heading);
    let middle = heading * Vec3::Z * way * 0.8;
    let (lies, slope) = scene::footing(terrain, flat(w.unit.position) + Vec2::new(middle.x, middle.z), 1.6);
    // How much higher than where he stood his boots end up.
    let lift = lift + lies.y - (slope * middle).y - terrain.height_at(flat(w.unit.position));
    let over = Quat::IDENTITY.slerp(slope, limp) * Quat::from_axis_angle(heading * Vec3::X, way * limp * limp * 1.5);
    let moved = Affine3A::from_translation(foot + Vec3::Y * lift * limp)
        * Affine3A::from_quat(over)
        * Affine3A::from_translation(-foot);
    Look { limp, moved, ..look }
}

impl Effects {
    /// Adds what the tick from `prev` to `cur`, `dt` seconds long, gave rise
    /// to. `poses` must already have been moved on to `cur`.
    pub fn advance(&mut self, prev: &Snapshot, cur: &Snapshot, poses: &Poses, terrain: &TerrainView, dt: f32) {
        self.sources.clear();
        self.shots(cur, poses, terrain);
        self.deaths(prev, cur, poses, terrain);
        self.events(terrain, dt);
        for unit in &cur.units {
            self.unit(unit, &poses.at(unit.entity, 0.0), &poses.at(unit.entity, 1.0), cur.tick, terrain);
        }
        for building in &cur.buildings {
            self.building(building, cur.tick, terrain);
        }
        self.dead(cur, terrain, dt);
        // Last, so what is new starts now, with the recoil, and not a tick late.
        self.air.advance(dt);
    }

    fn shots(&mut self, cur: &Snapshot, poses: &Poses, terrain: &TerrainView) {
        for shot in &cur.shots {
            // Whoever fired may have died the same tick.
            let Some(by) = find(&cur.units, shot.by) else { continue };
            let pose = poses.at(shot.by, 1.0);
            let target = Vec3::from(shot.to);
            let shell = by.kind == UnitKind::Tank;
            let muzzle = scene::spot(terrain, by, &pose, "muzzle").unwrap_or(Vec3::from(shot.from));
            let scatter = Vec3::new(self.air.roll() - 0.5, self.air.roll() * 0.4, self.air.roll() - 0.5);
            let hit = target + scatter * if shell { 1.0 } else { 1.4 };
            let ahead = (hit - muzzle).normalize_or(Vec3::Z);
            let flight = self.air.tracer(muzzle, hit, shell);
            if shell {
                self.sound(Sound::Cannon, muzzle, 1.0);
                self.air.cannon_shot(muzzle, ahead, terrain.height_at(Vec2::new(muzzle.x, muzzle.z)));
                self.due.push((flight, Event::Burst { at: hit, size: 0.75 }));
            } else {
                self.sound(Sound::Rifle, muzzle, 1.0);
                self.air.rifle_shot(muzzle, ahead);
                let hard = near_metal(cur, target);
                self.due.push((flight, Event::Bullet { at: hit, hard }));
            }
        }
    }

    fn deaths(&mut self, prev: &Snapshot, cur: &Snapshot, poses: &Poses, terrain: &TerrainView) {
        for unit in prev.units.iter().filter(|u| find(&cur.units, u.entity).is_none()) {
            let mut pose = poses.last_of(unit.entity);
            let at = Vec3::from(unit.position);
            match unit.kind {
                UnitKind::Rifleman => {}
                UnitKind::Tank | UnitKind::Truck => {
                    // The turret is thrown askew, and fuel burns.
                    pose.aim += (self.air.roll() - 0.5) * 1.6;
                    let size = if unit.kind == UnitKind::Tank { 1.5 } else { 1.8 };
                    self.due.push((0.0, Event::Burst { at, size }));
                    let again = 0.3 + self.air.roll() * 0.5;
                    self.due.push((again, Event::Burst { at: at + Vec3::Y * 0.6, size: 0.9 }));
                }
            }
            self.wrecks.push(Wreck { unit: *unit, pose, age: 0.0 });
        }
        for b in prev.buildings.iter().filter(|b| !cur.buildings.iter().any(|c| c.entity == b.entity)) {
            let floor = building_floor(terrain, b);
            for i in 0..9 {
                let (x, z) = ((self.air.roll() - 0.5) * b.size, (self.air.roll() - 0.5) * b.size);
                let y = self.air.roll() * models::building_height(b.kind) * 0.8;
                let when = i as f32 * COLLAPSE / 9.0;
                let size = 1.2 + self.air.roll() * 1.3;
                self.due.push((when, Event::Burst { at: floor + Vec3::new(x, y, z), size }));
            }
            self.sound(Sound::Collapse, floor, 1.0);
            self.scorch(flat(b.centre), b.size * 0.95, 1.0);
            self.ruins.push(Ruin { building: b.clone(), age: 0.0 });
        }
    }

    fn events(&mut self, terrain: &TerrainView, dt: f32) {
        let mut now = Vec::new();
        self.due.retain_mut(|(left, event)| {
            *left -= dt;
            if *left <= 0.0 {
                now.push(std::mem::replace(event, Event::Bullet { at: Vec3::ZERO, hard: false }));
            }
            *left > 0.0
        });
        for event in now {
            match event {
                Event::Bullet { at, hard } => {
                    self.sound(if hard { Sound::Metal } else { Sound::Dirt }, at, 1.0);
                    self.air.bullet_strike(at, hard);
                }
                Event::Burst { at, size } => {
                    self.sound(Sound::Explosion, at, size / 1.5);
                    self.air.explosion(at, size);
                    let ground = Vec2::new(at.x, at.z);
                    if at.y - terrain.height_at(ground) < 2.0 * size {
                        self.scorch(ground, size * 2.1, 0.85);
                    }
                }
            }
        }
    }

    fn sound(&mut self, sound: Sound, at: Vec3, level: f32) {
        self.cues.push(Cue { sound, at, level });
    }

    fn hum(&mut self, hum: Hum, at: Vec3, level: f32) {
        self.sources.push(Source { hum, at, level });
    }

    fn scorch(&mut self, at: Vec2, radius: f32, strength: f32) {
        let (heading, seed) = (self.air.roll() * 6.0, self.air.roll());
        self.marks.push(Mark { centre: at.to_array(), half: [radius; 2], heading, strength, seed, track: 0.0 });
    }

    /// Exhaust, dust, tracks, and smoke if it is badly hurt.
    fn unit(&mut self, unit: &UnitView, before: &Pose, now: &Pose, tick: u64, terrain: &TerrainView) {
        let place = footing(terrain, unit, now.heading);
        let (exhausts, track) = match unit.kind {
            UnitKind::Rifleman => return,
            UnitKind::Tank => {
                let pipes = ["exhaust.l", "exhaust.r"].into_iter().filter_map(|p| scene::spot(terrain, unit, now, p));
                (pipes.collect(), (0.94, 0.20, 0.55))
            }
            UnitKind::Truck => (TRUCK_EXHAUST.map(|p| place.transform_point3(p)).to_vec(), (0.66, 0.13, 0.32)),
        };
        let gone = now.travel - before.travel;
        let working = gone > 0.0;
        let engine = if unit.kind == UnitKind::Tank { Hum::Tank } else { Hum::Truck };
        self.hum(engine, place.translation.into(), if working { 1.0 } else { 0.4 });
        if working && unit.kind == UnitKind::Tank {
            self.hum(Hum::Tracks, place.translation.into(), 1.0);
        }
        for pipe in exhausts {
            if self.air.roll() < if working { 0.4 } else { 0.07 } {
                self.air.exhaust(pipe, working);
            }
        }
        if working {
            let (gauge, half_width, strength) = track;
            let at = flat(unit.position);
            let across = Vec2::new(now.heading.cos(), -now.heading.sin());
            for side in [gauge, -gauge] {
                let half = [half_width, gone * 0.5 + 0.12];
                let centre = (at + across * side).to_array();
                self.marks.push(Mark { centre, half, heading: now.heading, strength, seed: 0.0, track: 1.0 });
                if self.air.roll() < 0.22 {
                    self.air.wake(place.transform_point3(Vec3::new(side, 0.15, -1.1)));
                }
            }
        }
        if unit.health < 0.5 && (tick + unit.entity.index() as u64).is_multiple_of(5) {
            self.air.smoulder(place.transform_point3(Vec3::new(0.0, 1.2, -0.8)));
        }
        if unit.health < 0.25 {
            self.air.fire(place.transform_point3(Vec3::new(0.0, 1.1, -0.9)), 0.7, 0.6);
        }
    }

    /// Chimneys, the refinery's flare, dust while it goes up, and fires as it comes down.
    fn building(&mut self, b: &BuildingView, tick: u64, terrain: &TerrainView) {
        let place = scene::building_place(building_floor(terrain, b), b.faces_east);
        if b.built < 1.0 {
            if tick.is_multiple_of(3) {
                self.air.settling(place.translation.into(), b.size);
            }
            return;
        }
        for (i, &mouth) in models::chimneys(b.kind).iter().enumerate() {
            if (tick + 3 * i as u64 + b.entity.index() as u64).is_multiple_of(6) {
                self.air.chimney(place.transform_point3(mouth));
            }
        }
        if b.kind != BuildingKind::Hq {
            self.hum(Hum::Works, place.translation.into(), 1.0);
        }
        if b.kind == BuildingKind::Refinery {
            let flare = place.transform_point3(models::FLARE);
            self.air.fire(flare, 0.5, 0.55);
        }
        if b.health < 0.6 {
            self.hum(Hum::Fire, place.translation.into(), 1.0);
            let roof = Vec3::new(1.4, models::building_height(b.kind) * 0.85, 0.8);
            self.air.fire(place.transform_point3(roof), 1.3, 1.0);
        }
        if b.health < 0.3 {
            self.air.fire(place.transform_point3(Vec3::new(-1.8, 2.4, 2.6)), 1.6, 1.0);
        }
    }

    /// Wrecks and ruins burn for a while, then go.
    fn dead(&mut self, cur: &Snapshot, terrain: &TerrainView, dt: f32) {
        for w in &mut self.wrecks {
            w.age += dt;
            if w.unit.kind != UnitKind::Rifleman && w.age < WRECK_LIFE * 0.6 {
                let at = footing(terrain, &w.unit, w.pose.heading).transform_point3(Vec3::new(0.1, 1.1, -0.5));
                let left = 1.0 - w.age / WRECK_LIFE;
                self.air.fire(at, 1.0, left);
                self.sources.push(Source { hum: Hum::Fire, at, level: 0.6 * left });
            }
        }
        self.wrecks.retain(|w| w.age < wreck_life(w.unit.kind));
        for r in &mut self.ruins {
            r.age += dt;
            let floor = building_floor(terrain, &r.building);
            if r.age < COLLAPSE {
                for _ in 0..3 {
                    self.air.settling(floor, r.building.size);
                }
            }
            let left = 1.0 - 1.6 * r.age / RUIN_LIFE;
            if left > 0.0 {
                self.sources.push(Source { hum: Hum::Fire, at: floor, level: 1.4 * left });
            }
            for (x, z) in [(-1.8, 1.0), (1.2, -1.6), (1.9, 2.0)] {
                let at = Vec3::new(floor.x + x, floor.y + 0.4, floor.z + z);
                self.air.fire(at, 1.4, left);
            }
        }
        // Building over a ruin clears it.
        let built_over = |r: &Ruin| {
            let apart = |b: &BuildingView| (flat(b.centre) - flat(r.building.centre)).abs().max_element();
            cur.buildings.iter().any(|b| apart(b) < (b.size + r.building.size) / 2.0)
        };
        self.ruins.retain(|r| r.age < RUIN_LIFE && !built_over(r));
    }

    /// Adds everything to the frame, `ago` seconds before the last tick.
    pub fn draw(&mut self, terrain: &TerrainView, ago: f32, out: &mut DrawList) {
        self.air.draw(ago, &mut out.particles, &mut out.lights);
        out.marks.append(&mut self.marks);
        for w in &self.wrecks {
            let age = (w.age - ago).max(0.0);
            let (foot, slope) = scene::footing(terrain, flat(w.unit.position), w.unit.size);
            let sunk = (age - wreck_life(w.unit.kind) + SINKING).max(0.0) / SINKING;
            let foot = foot - Vec3::Y * sunk * 2.2;
            let look = remains(w, age, foot, terrain);
            scene::draw_unit(w.unit.kind, foot, slope, &w.pose, &look, out);
        }
        for r in &self.ruins {
            let b = &r.building;
            let age = (r.age - ago).max(0.0);
            let down = (age / COLLAPSE).min(1.0).powi(2);
            let floor = building_floor(terrain, b);
            let sunk = (age - RUIN_LIFE + SINKING).max(0.0) / SINKING;
            let mut stand = |at: Vec3, height: f32, soot: f32| {
                let standing = Standing {
                    kind: b.kind,
                    at,
                    faces_east: b.faces_east,
                    built: b.built,
                    height,
                    team: scene::owner_color(b.owner),
                    tint: [CHARRED[0], CHARRED[1], CHARRED[2], CHARRED[3] * soot],
                    seed: scene::seed(b.entity),
                };
                scene::draw_building(&standing, 0.0, out);
            };
            // The building goes down into its own rubble.
            if down < 1.0 {
                stand(floor - Vec3::Y * down * models::building_full_height(b.kind), 1.0, 0.4 + 0.6 * down);
            }
            if down > 0.4 {
                stand(floor - Vec3::Y * 1.5 * sunk, RUBBLE, 0.94);
            }
        }
    }

    pub fn particle_count(&self) -> usize {
        self.air.len()
    }
}

fn wreck_life(kind: UnitKind) -> f32 {
    if kind == UnitKind::Rifleman { BODY_LIFE } else { WRECK_LIFE }
}

/// Whether a shot at `target` strikes a vehicle or a building rather than a man.
fn near_metal(cur: &Snapshot, target: Vec3) -> bool {
    let at = Vec2::new(target.x, target.z);
    let close = |p: [f32; 3]| flat(p).distance_squared(at) < 0.25;
    cur.buildings.iter().any(|b| close(b.centre))
        || cur.units.iter().any(|u| u.kind != UnitKind::Rifleman && close(u.position))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Figure;
    use im_sim::ShotView;

    fn unit(i: u32, kind: UnitKind, x: f32) -> UnitView {
        UnitView {
            entity: Entity::from_parts(i, 0),
            position: [x, 0.5, 20.0],
            kind,
            size: 2.4,
            owner: 0,
            health: 1.0,
            cargo: 0,
        }
    }

    fn snapshot(tick: u64, units: &[UnitView]) -> Snapshot {
        Snapshot { tick, units: units.to_vec(), ..Snapshot::default() }
    }

    struct Scene {
        effects: Effects,
        poses: Poses,
        terrain: TerrainView,
        last: Snapshot,
    }

    impl Scene {
        fn new(start: Snapshot) -> Scene {
            let (effects, terrain) = (Effects::default(), TerrainView::level(0.0, 32, 2.0));
            let mut s = Scene { effects, poses: Poses::default(), terrain, last: start.clone() };
            s.step(start);
            s
        }

        fn step(&mut self, next: Snapshot) {
            self.poses.advance(&self.last, &next, Vec2::splat(32.0));
            self.effects.advance(&self.last, &next, &self.poses, &self.terrain, 0.05);
            self.last = next;
        }

        fn draw(&mut self) -> DrawList {
            let mut out = DrawList::default();
            self.effects.draw(&self.terrain, 0.0, &mut out);
            out
        }
    }

    #[test]
    fn a_tank_that_dies_leaves_a_burning_wreck_and_a_scorch_then_is_gone() {
        let mut s = Scene::new(snapshot(0, &[unit(3, UnitKind::Tank, 20.0)]));
        assert!(s.draw().is_empty());
        for tick in 1..20 {
            s.step(snapshot(tick, &[]));
        }
        let out = s.draw();
        let wreck: Vec<_> = out.figures(Figure::Foreman as u32).collect();
        assert_eq!((out.len(), wreck.len()), (1, 1));
        assert_eq!(wreck[0].tint, CHARRED);
        assert!(out.particles.iter().any(|p| p.heat > 0.0) && !out.lights.is_empty());
        assert!(out.marks.iter().any(|m| m.track == 0.0));
        for tick in 20..20 + (WRECK_LIFE * 20.0) as u64 {
            s.step(snapshot(tick, &[]));
        }
        assert!(s.draw().is_empty());
    }

    #[test]
    fn marks_are_handed_over_once() {
        let mut s = Scene::new(snapshot(0, &[unit(3, UnitKind::Tank, 20.0)]));
        s.step(snapshot(1, &[unit(3, UnitKind::Tank, 20.3)]));
        let marks = s.draw().marks;
        assert_eq!(marks.len(), 2, "one track a side");
        assert!((marks[0].centre[1] - marks[1].centre[1]).abs() > 0.5, "driving east, they lie north and south");
        assert!(s.draw().marks.is_empty());
    }

    #[test]
    fn a_shot_leaves_the_muzzle_and_strikes_a_moment_later() {
        let units = [unit(1, UnitKind::Tank, 10.0), unit(2, UnitKind::Tank, 30.0)];
        let mut s = Scene::new(snapshot(0, &units));
        let mut firing = snapshot(1, &units);
        firing.shots.push(ShotView { by: units[0].entity, from: [10.0, 0.6, 20.0], to: [30.0, 0.6, 20.0] });
        s.step(firing);
        assert!(s.draw().marks.is_empty(), "the shell is still on its way");
        let light = s.draw().lights[0].position;
        assert!(light[0] > 11.5 && light[1] > 1.0, "the flash is at the muzzle: {light:?}");
        for tick in 2..6 {
            s.step(snapshot(tick, &units));
        }
        assert!(s.draw().marks.iter().any(|m| (m.centre[0] - 30.0).abs() < 1.0), "it burst at the target");
        let heard: Vec<_> = s.effects.cues.iter().map(|c| (c.sound, c.at.x > 20.0)).collect();
        assert_eq!(heard, [(Sound::Cannon, false), (Sound::Explosion, true)]);
    }

    #[test]
    fn a_man_falls_down_and_lies_along_the_ground() {
        // One falls on his face, the next on his back.
        for (index, rise) in [(4, Vec2::ZERO), (4, Vec2::new(0.3, -0.4)), (5, Vec2::new(0.0, 0.5)), (5, Vec2::X * -0.5)]
        {
            let mut s = Scene::new(snapshot(0, &[unit(index, UnitKind::Rifleman, 20.0)]));
            s.terrain = TerrainView::sloping(rise, 32, 2.0);
            for tick in 1..15 {
                s.step(snapshot(tick, &[]));
            }
            assert_eq!(s.draw().figures(Figure::Rifleman as u32).count(), 1);
            let w = &s.effects.wrecks[0];
            let foot = Vec3::new(20.0, s.terrain.height_at(Vec2::splat(20.0)), 20.0);
            let clear = |joint: &str, age: f32| {
                let look = remains(w, age, foot, &s.terrain);
                let (figure, bones) = scene::posed(w.unit.kind, foot, Quat::IDENTITY, &w.pose, &look).unwrap();
                let at = bones[figure.skeleton().bone(joint)].transform_point3(figure.skeleton().joint(joint));
                at.y - s.terrain.height_at(flat(at.to_array()))
            };
            assert!(clear("head", 0.0) > 1.2, "he starts on his feet");
            for joint in ["head", "pelvis", "foot.l", "foot.r"] {
                let up = clear(joint, 1.0);
                assert!((0.0..0.45).contains(&up), "man {index}'s {joint} is {up} m up on a slope of {rise}");
            }
        }
    }

    #[test]
    fn a_fallen_building_leaves_rubble_until_something_is_built_there() {
        let building = |i: u32, x: f32| BuildingView {
            entity: Entity::from_parts(i, 0),
            kind: BuildingKind::Factory,
            owner: 0,
            centre: [x, 0.0, 20.0],
            size: 8.0,
            queue: Vec::new(),
            progress: 0.0,
            built: 1.0,
            rally: [0.0; 3],
            faces_east: true,
            crude: 0,
            health: 1.0,
        };
        let with = |tick: u64, buildings: Vec<BuildingView>| Snapshot { tick, buildings, ..Snapshot::default() };
        let mut s = Scene::new(with(0, vec![building(7, 20.0)]));
        for tick in 1..100 {
            s.step(with(tick, vec![building(8, 40.0)]));
        }
        let rubble = s.draw().by_model()[models::Model::Factory as usize].clone();
        assert_eq!(rubble.len(), 1);
        assert!(rubble[0].rows[1][1] < 0.2, "nearly flat");
        s.step(with(100, vec![building(8, 40.0), building(9, 24.0)]));
        assert!(s.draw().is_empty());
    }
}
