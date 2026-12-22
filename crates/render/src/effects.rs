//! What battles add to the scene: smoke and fire, lights, and marks on the ground.

use bytemuck::{Pod, Zeroable};

/// Most lights drawn at once; the brightest are kept. Matches `Frame` in shaders/lib/frame.wgsl.
pub const MAX_LIGHTS: usize = 32;

/// A soft blob that faces the camera: a puff of smoke, a lick of flame, a
/// spark. Matches the particle shader's instance inputs.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Particle {
    pub position: [f32; 3],
    /// Metres.
    pub radius: f32,
    /// Stretches it into a streak this far each way from `position`, or zero for a round one.
    pub reach: [f32; 3],
    /// How far a round one is turned, radians.
    pub turn: f32,
    /// Linear RGB: what it reflects, or for a glow what it gives off.
    pub color: [f32; 3],
    /// How much it hides what is behind it, 0 to 1.
    pub opacity: f32,
    /// How hot it is: 1 is the heart of an explosion, 0 cold smoke. For a glow, its brightness.
    pub heat: f32,
    /// 0 to 1 over its life; puffs fray as they age.
    pub age: f32,
    /// Any number; particles with different ones have different shapes.
    pub seed: f32,
    /// 1 for a smooth glow, 0 for a puff.
    pub glow: f32,
}

/// A light at a point, without shadows.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Light {
    pub position: [f32; 3],
    /// How far it reaches, metres.
    pub radius: f32,
    /// Linear RGB, as bright as it is a metre away.
    pub color: [f32; 3],
    pub pad: f32,
}

impl Light {
    pub fn new(position: [f32; 3], radius: f32, color: [f32; 3]) -> Light {
        Light { position, radius, color, pad: 0.0 }
    }

    fn strength(&self) -> f32 {
        self.color.iter().sum::<f32>() * self.radius
    }
}

/// Something pressed or burnt into the ground. Once drawn it stays for good.
/// Matches the mark shader's instance inputs.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Mark {
    /// Centre on the ground, (x, z).
    pub centre: [f32; 2],
    /// Half its size across and along, metres.
    pub half: [f32; 2],
    /// Which way "along" points: 0 is +z and a quarter turn +x.
    pub heading: f32,
    /// 0 to 1.
    pub strength: f32,
    /// Any number; scorches with different ones have different shapes.
    pub seed: f32,
    /// 0 for a scorch, 1 for a vehicle's track.
    pub track: f32,
}

/// The brightest lights, at most as many as a frame can hold.
pub(crate) fn brightest(lights: &mut Vec<Light>) {
    if lights.len() > MAX_LIGHTS {
        lights.sort_by(|a, b| b.strength().total_cmp(&a.strength()));
        lights.truncate(MAX_LIGHTS);
    }
}

/// Puts the furthest first, so nearer smoke covers what is behind it.
pub(crate) fn sort_back_to_front(particles: &mut [Particle], eye: glam::Vec3) {
    let distance = |p: &Particle| glam::Vec3::from(p.position).distance_squared(eye);
    particles.sort_by(|a, b| distance(b).total_cmp(&distance(a)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_brightest_lights_are_kept() {
        let mut lights: Vec<Light> = (0..40).map(|i| Light::new([i as f32, 0.0, 0.0], 5.0, [i as f32; 3])).collect();
        brightest(&mut lights);
        assert_eq!(lights.len(), MAX_LIGHTS);
        assert!(lights.iter().all(|l| l.position[0] >= 8.0));
    }

    #[test]
    fn the_furthest_particle_is_drawn_first() {
        let at = |x: f32| Particle { position: [x, 0.0, 0.0], ..Particle::zeroed() };
        let mut all = [at(3.0), at(9.0), at(-1.0)];
        sort_back_to_front(&mut all, glam::Vec3::ZERO);
        assert_eq!(all.map(|p| p.position[0]), [9.0, 3.0, -1.0]);
    }
}
