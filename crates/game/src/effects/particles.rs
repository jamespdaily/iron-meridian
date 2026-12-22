//! Smoke, fire and sparks: how each moves and ages, and what each kind of
//! event throws out.

use glam::Vec3;
use im_core::rng::Pcg32;
use im_render::{Light, Particle};
use std::f32::consts::TAU;

/// Past this many, new smoke is not made.
const MOST: usize = 24_000;
const GRAVITY: f32 = -9.8;
const WIND: Vec3 = Vec3::new(0.9, 0.0, 0.45);

const SOOT: [f32; 3] = [0.035, 0.032, 0.030];
const GREY: [f32; 3] = [0.17, 0.16, 0.15];
const POWDER: [f32; 3] = [0.27, 0.255, 0.235];
const DUST: [f32; 3] = [0.30, 0.235, 0.165];
const HOT: [f32; 3] = [1.0, 0.62, 0.24];

/// Something in the air. Distances are metres and times seconds.
#[derive(Clone, Copy, Debug)]
struct Mote {
    at: Vec3,
    velocity: Vec3,
    /// Upward push, or gravity if negative.
    lift: f32,
    /// How quickly it takes on the wind's speed, per second.
    drag: f32,
    radius: f32,
    /// How much wider it gets, per second; slows as it ages.
    growth: f32,
    turn: f32,
    spin: f32,
    color: [f32; 3],
    opacity: f32,
    heat: f32,
    /// Heat lost per second.
    cooling: f32,
    age: f32,
    life: f32,
    seed: f32,
    /// A bright speck, drawn out along its path by this many seconds' travel.
    streak: Option<f32>,
}

const PUFF: Mote = Mote {
    at: Vec3::ZERO,
    velocity: Vec3::ZERO,
    lift: 0.0,
    drag: 1.5,
    radius: 0.3,
    growth: 0.5,
    turn: 0.0,
    spin: 0.0,
    color: GREY,
    opacity: 0.5,
    heat: 0.0,
    cooling: 0.0,
    age: 0.0,
    life: 1.0,
    seed: 0.0,
    streak: None,
};

/// A light that lasts a moment.
#[derive(Clone, Copy, Debug)]
struct Flash {
    at: Vec3,
    radius: f32,
    color: Vec3,
    age: f32,
    life: f32,
}

pub struct Particles {
    motes: Vec<Mote>,
    flashes: Vec<Flash>,
    rng: Pcg32,
}

impl Default for Particles {
    fn default() -> Particles {
        // Only for looks, so nothing depends on the seed.
        Particles { motes: Vec::new(), flashes: Vec::new(), rng: Pcg32::from_seed(7) }
    }
}

impl Particles {
    pub fn len(&self) -> usize {
        self.motes.len()
    }

    /// A number from 0 to 1.
    pub fn roll(&mut self) -> f32 {
        self.rng.next_u32() as f32 / u32::MAX as f32
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.roll()
    }

    /// A random direction, evenly over the sphere.
    fn direction(&mut self) -> Vec3 {
        let (y, turn) = (self.between(-1.0, 1.0), self.between(0.0, TAU));
        let flat = (1.0 - y * y).sqrt();
        Vec3::new(turn.cos() * flat, y, turn.sin() * flat)
    }

    /// Adds `mote`, turned and shaped at random.
    fn add(&mut self, mote: Mote) {
        if self.motes.len() < MOST {
            let (turn, spin, seed) = (self.between(0.0, TAU), self.between(-0.5, 0.5), self.roll());
            self.motes.push(Mote { turn, spin, seed, ..mote });
        }
    }

    fn flash(&mut self, at: Vec3, radius: f32, color: Vec3, life: f32) {
        self.flashes.push(Flash { at, radius, color, age: 0.0, life });
    }

    /// Moves everything on by `dt` seconds.
    pub fn advance(&mut self, dt: f32) {
        for m in &mut self.motes {
            m.age += dt;
            m.velocity.y += m.lift * dt;
            m.velocity += (WIND - m.velocity) * (m.drag * dt).min(1.0);
            m.at += m.velocity * dt;
            m.radius += m.growth * dt * (1.0 - 0.7 * m.age / m.life);
            m.turn += m.spin * dt;
            m.heat = (m.heat - m.cooling * dt).max(0.0);
        }
        self.motes.retain(|m| m.age < m.life);
        for f in &mut self.flashes {
            f.age += dt;
        }
        self.flashes.retain(|f| f.age < f.life);
    }

    /// Draws everything as it was `ago` seconds before the last [`Self::advance`].
    pub fn draw(&self, ago: f32, particles: &mut Vec<Particle>, lights: &mut Vec<Light>) {
        particles.extend(self.motes.iter().filter(|m| m.age > ago).map(|m| {
            let age = (m.age - ago) / m.life;
            let at = m.at - m.velocity * ago;
            let (reach, glow) = match m.streak {
                Some(seconds) => (m.velocity * seconds, 1.0),
                None => (Vec3::ZERO, 0.0),
            };
            Particle {
                position: at.to_array(),
                radius: m.radius,
                reach: reach.to_array(),
                turn: m.turn - m.spin * ago,
                color: m.color,
                // In quickly, out slowly.
                opacity: m.opacity * (age / 0.06).min(1.0) * (1.0 - age).powf(1.3),
                heat: if m.streak.is_some() { m.heat * (1.0 - age * age) } else { m.heat + m.cooling * ago },
                age,
                seed: m.seed,
                glow,
            }
        }));
        lights.extend(self.flashes.iter().filter(|f| f.age > ago).map(|f| {
            let left = 1.0 - (f.age - ago) / f.life;
            Light::new(f.at.to_array(), f.radius, (f.color * left * left).to_array())
        }));
    }

    /// A flame or lamp that has to be lit again every tick.
    pub fn glow(&mut self, at: Vec3, radius: f32, strength: f32) {
        let flicker = self.between(0.8, 1.1);
        self.flash(at, radius, Vec3::from(HOT) * strength * flicker, 0.1);
    }

    /// The burst of a rifle at `at`, pointing along `ahead`.
    pub fn rifle_shot(&mut self, at: Vec3, ahead: Vec3) {
        self.add(Mote {
            at: at + ahead * 0.12,
            velocity: ahead * 4.0,
            drag: 0.0,
            radius: 0.10,
            growth: 0.0,
            color: HOT,
            opacity: 0.0,
            heat: 26.0,
            life: 0.09,
            streak: Some(0.05),
            ..PUFF
        });
        self.add(Mote {
            at: at + ahead * 0.25,
            velocity: ahead * 1.6,
            color: POWDER,
            opacity: 0.5,
            radius: 0.10,
            growth: 0.55,
            life: 0.8,
            ..PUFF
        });
        self.flash(at, 4.0, Vec3::from(HOT) * 5.0, 0.08);
    }

    /// A tank gun going off.
    pub fn cannon_shot(&mut self, at: Vec3, ahead: Vec3, ground: f32) {
        let side = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
        for i in 0..7 {
            let out = i as f32 / 6.0;
            let spread = self.direction() * 0.12;
            self.add(Mote {
                at: at + ahead * (0.2 + 1.3 * out) + spread,
                velocity: ahead * (9.0 - 5.0 * out),
                drag: 6.0,
                color: SOOT,
                opacity: 0.55,
                radius: 0.38 - 0.2 * out,
                growth: 1.6,
                heat: 1.0 - 0.25 * out,
                cooling: 7.0,
                life: 0.45,
                ..PUFF
            });
        }
        // Out through the muzzle brake to both sides, and slowly ahead.
        for i in 0..10 {
            let way = match i % 3 {
                0 => side * 5.0,
                1 => side * -5.0,
                _ => ahead * 6.0,
            };
            let velocity = way * self.between(0.5, 1.1) + self.direction() * 0.7;
            let life = self.between(0.9, 1.9);
            self.add(Mote {
                at: at + ahead * 0.2,
                velocity,
                lift: 0.25,
                drag: 3.2,
                color: POWDER,
                opacity: 0.42,
                radius: 0.26,
                growth: 1.25,
                life,
                ..PUFF
            });
        }
        // The blast kicks dust off the ground underneath.
        self.dust_ring(Vec3::new(at.x, ground + 0.2, at.z), 1.3, 8);
        self.flash(at + ahead * 0.5, 15.0, Vec3::from(HOT) * 70.0, 0.14);
    }

    /// Something seen flying from `from` to `to`. Returns how long it takes.
    pub fn tracer(&mut self, from: Vec3, to: Vec3, shell: bool) -> f32 {
        let path = to - from;
        let speed = if shell { 190.0 } else { 150.0 };
        let life = (path.length() / speed).max(0.05);
        let (radius, heat) = if shell { (0.10, 34.0) } else { (0.035, 15.0) };
        self.add(Mote {
            at: from,
            velocity: path / life,
            drag: 0.0,
            radius,
            growth: 0.0,
            color: HOT,
            opacity: 0.0,
            heat,
            life: life + 0.05,
            streak: Some(if shell { 0.012 } else { 0.010 }),
            ..PUFF
        });
        life
    }

    fn sparks(&mut self, at: Vec3, count: u32, speed: f32, life: f32) {
        for _ in 0..count {
            let mut velocity = self.direction() * self.between(0.4, 1.0) * speed;
            velocity.y = velocity.y.abs() + speed * 0.25;
            let life = life * self.between(0.5, 1.1);
            self.add(Mote {
                at,
                velocity,
                lift: GRAVITY,
                drag: 0.5,
                radius: 0.035,
                growth: 0.0,
                color: [1.0, 0.45, 0.13],
                opacity: 0.0,
                heat: 24.0,
                life,
                streak: Some(0.025),
                ..PUFF
            });
        }
    }

    /// Dust thrown outwards along the ground.
    fn dust_ring(&mut self, at: Vec3, size: f32, count: u32) {
        for i in 0..count {
            let turn = (i as f32 + self.roll()) / count as f32 * TAU;
            let out = Vec3::new(turn.sin(), 0.12, turn.cos());
            let velocity = out * size * self.between(3.0, 5.5);
            let life = self.between(1.0, 2.0) * size.sqrt();
            self.add(Mote {
                at: at + out * size * 0.4,
                velocity,
                lift: 0.12,
                drag: 2.8,
                color: DUST,
                opacity: 0.34,
                radius: 0.45 * size,
                growth: 0.9 * size,
                life,
                ..PUFF
            });
        }
    }

    /// A bullet striking earth, or metal if `hard`.
    pub fn bullet_strike(&mut self, at: Vec3, hard: bool) {
        if hard {
            self.sparks(at, 3, 5.0, 0.3);
            return;
        }
        let velocity = Vec3::Y * self.between(1.0, 2.2) + self.direction() * 0.5;
        self.add(Mote {
            at,
            velocity,
            lift: -1.5,
            color: DUST,
            opacity: 0.42,
            radius: 0.13,
            growth: 0.6,
            life: 0.7,
            ..PUFF
        });
    }

    /// An explosion; a shell bursting is about 1 and a fuel truck 2.
    pub fn explosion(&mut self, at: Vec3, size: f32) {
        let count = |n: f32| (n * size.sqrt()).ceil() as u32;
        for _ in 0..count(9.0) {
            let way = self.direction();
            let velocity = way * self.between(1.5, 5.0) * size + Vec3::Y * 2.2 * size;
            let life = self.between(0.7, 1.4) * size.sqrt();
            let heat = self.between(0.85, 1.15);
            self.add(Mote {
                at: at + way * 0.35 * size,
                velocity,
                lift: 3.0,
                drag: 3.6,
                color: SOOT,
                opacity: 0.85,
                radius: 0.55 * size,
                growth: 1.5 * size,
                heat,
                cooling: 1.7 / size.sqrt(),
                life,
                ..PUFF
            });
        }
        // Black smoke rolling up after the flash.
        for _ in 0..count(7.0) {
            let way = self.direction();
            let velocity = way * 1.6 * size + Vec3::Y * self.between(2.0, 5.0) * size.sqrt();
            let life = self.between(2.2, 4.2) * size.sqrt();
            self.add(Mote {
                at: at + way * 0.3 * size,
                velocity,
                lift: 0.9,
                drag: 1.4,
                color: SOOT,
                opacity: 0.6,
                radius: 0.5 * size,
                growth: 1.1 * size.sqrt(),
                heat: 0.35,
                cooling: 0.7,
                life,
                ..PUFF
            });
        }
        // Clods and splinters: dark streaks would read as sparks, so they are small puffs that fall.
        for _ in 0..count(8.0) {
            let mut velocity = self.direction() * self.between(4.0, 9.0) * size.sqrt();
            velocity.y = velocity.y.abs() + 3.0;
            let life = self.between(0.7, 1.3);
            self.add(Mote {
                at,
                velocity,
                lift: GRAVITY,
                drag: 0.3,
                color: SOOT,
                opacity: 0.95,
                radius: 0.10 * size.sqrt(),
                growth: 0.06,
                life,
                ..PUFF
            });
        }
        self.sparks(at, count(12.0), 11.0 * size.sqrt(), 0.8);
        self.dust_ring(at, size, count(10.0));
        self.flash(at + Vec3::Y * 0.8, 16.0 * size.sqrt(), Vec3::from(HOT) * 130.0 * size, 0.45);
    }

    /// Fire licking up from `at`, with the smoke it makes. Call every tick it burns; `strength` runs 0 to 1.
    pub fn fire(&mut self, at: Vec3, width: f32, strength: f32) {
        if self.roll() < 0.75 * strength {
            let offset = self.direction() * Vec3::new(width, 0.1, width) * 0.5;
            let rise = self.between(1.2, 2.4);
            self.add(Mote {
                at: at + offset,
                velocity: Vec3::Y * rise,
                lift: 1.5,
                color: SOOT,
                opacity: 0.55,
                radius: 0.32 * width.max(0.6),
                growth: 0.25,
                heat: 0.75,
                cooling: 0.95,
                life: 0.85,
                ..PUFF
            });
        }
        if self.roll() < 0.35 * strength {
            self.smoke(at + Vec3::Y * 0.8, SOOT, 0.42 * width.max(0.6), 0.5, 4.0);
        }
        self.glow(at + Vec3::Y * 0.6, 7.0 * width.max(0.7), 7.0 * strength);
    }

    /// One slow puff going up.
    fn smoke(&mut self, at: Vec3, color: [f32; 3], radius: f32, opacity: f32, life: f32) {
        let velocity = Vec3::Y * self.between(1.4, 2.2) + self.direction() * 0.25;
        let life = life * self.between(0.8, 1.2);
        let growth = radius * 1.1;
        self.add(Mote { at, velocity, lift: 0.35, drag: 0.6, color, opacity, radius, growth, life, ..PUFF });
    }

    pub fn exhaust(&mut self, at: Vec3, working: bool) {
        let (opacity, radius) = if working { (0.34, 0.11) } else { (0.16, 0.08) };
        self.smoke(at, SOOT, radius, opacity, 1.1);
    }

    pub fn chimney(&mut self, at: Vec3) {
        self.smoke(at, [0.055, 0.051, 0.048], 0.55, 0.62, 7.5);
    }

    /// Smoke from something badly damaged.
    pub fn smoulder(&mut self, at: Vec3) {
        self.smoke(at, SOOT, 0.3, 0.42, 2.6);
    }

    /// Dust behind wheels and tracks.
    pub fn wake(&mut self, at: Vec3) {
        let velocity = self.direction() * 0.5 + Vec3::Y * 0.4;
        let life = self.between(1.2, 2.4);
        self.add(Mote {
            at,
            velocity,
            lift: 0.08,
            color: DUST,
            opacity: 0.2,
            radius: 0.32,
            growth: 0.75,
            life,
            ..PUFF
        });
    }

    /// Dust off something big settling or coming down, over a square of side `width`.
    pub fn settling(&mut self, at: Vec3, width: f32) {
        let (x, z) = (self.between(-0.5, 0.5) * width, self.between(-0.5, 0.5) * width);
        let life = self.between(1.5, 3.0);
        self.add(Mote {
            at: at + Vec3::new(x, 0.3, z),
            velocity: Vec3::new(x, 1.2, z) * 0.5,
            lift: 0.1,
            color: DUST,
            opacity: 0.3,
            radius: 0.8,
            growth: 1.1,
            life,
            ..PUFF
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explosion_flashes_smokes_and_is_gone() {
        let mut p = Particles::default();
        p.explosion(Vec3::ZERO, 1.0);
        p.advance(0.05);
        let (mut motes, mut lights) = (Vec::new(), Vec::new());
        p.draw(0.0, &mut motes, &mut lights);
        assert_eq!(lights.len(), 1);
        assert!(motes.iter().any(|m| m.heat > 0.5 && m.glow == 0.0), "fire");
        for _ in 0..8 * 20 {
            p.advance(0.05);
        }
        assert_eq!((p.len(), p.flashes.len()), (0, 0));
    }

    #[test]
    fn drawing_between_ticks_looks_back_along_the_path() {
        let mut p = Particles::default();
        p.tracer(Vec3::ZERO, Vec3::X * 60.0, true);
        p.advance(0.05);
        let x = |ago: f32| {
            let mut out = Vec::new();
            p.draw(ago, &mut out, &mut Vec::new());
            out[0].position[0]
        };
        let (now, half) = (x(0.0), x(0.025));
        assert!(half > 0.0 && (half - now / 2.0).abs() < 1e-3, "{half} of {now}");
    }

    #[test]
    fn there_is_a_limit() {
        let mut p = Particles::default();
        for _ in 0..3000 {
            p.explosion(Vec3::ZERO, 1.0);
        }
        assert_eq!(p.len(), MOST);
    }
}
