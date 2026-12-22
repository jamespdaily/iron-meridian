//! Things that belong to the map rather than to a side.

use super::kit::{Kit, Paint, glowing, matte, metal, paint, slick};
use glam::{Quat, Vec3};
use std::f32::consts::TAU;

const CRUDE: Paint = slick([0.006, 0.005, 0.004], 0.06);
const MUD: Paint = matte([0.035, 0.026, 0.019], 0.75);
const ROCK: Paint = matte([0.10, 0.09, 0.078], 0.9);
const STEEL: Paint = metal([0.36, 0.34, 0.31], 0.45);
const RUST: Paint = matte([0.16, 0.062, 0.028], 0.85);
const CONCRETE: Paint = matte([0.20, 0.19, 0.17], 0.92);
const BANNER: Paint = paint([1.0; 3], 1.0, 0.8);

/// Oil welling up through the ground: a pool, its muddy rim and a capped pipe.
pub fn deposit(k: &mut Kit) {
    let blob = |k: &mut Kit, x: f32, z: f32, r: f32, lift: f32| {
        k.at(Vec3::new(x, lift, z), Quat::IDENTITY, |k| {
            k.turned(&[(r * 1.35, -0.5), (r * 1.32, 0.0), (r * 1.08, 0.09), (r, 0.05)], 20, MUD);
            k.turned(&[(r * 1.03, 0.03), (r * 1.03, 0.062)], 20, CRUDE);
        });
    };
    blob(k, 0.0, 0.0, 1.45, 0.02);
    blob(k, 1.25, 0.85, 0.80, 0.012);
    blob(k, -1.05, -1.0, 0.72, 0.008);
    for i in 0..9 {
        let a = i as f32 / 9.0 * TAU + (i % 3) as f32 * 0.2;
        let r = 2.15 + (i * 7 % 5) as f32 * 0.13;
        let size = 0.22 + (i * 5 % 4) as f32 * 0.09;
        k.at(
            Vec3::new(a.sin() * r, size * 0.2, a.cos() * r),
            Quat::from_rotation_y(a * 3.0) * Quat::from_rotation_x(0.5),
            |k| k.block(Vec3::ZERO, Vec3::new(size * 1.3, size, size), size * 0.28, ROCK),
        );
    }
    k.at(Vec3::new(-1.75, 0.0, 1.15), Quat::from_rotation_z(0.16), |k| {
        k.turned(&[(0.16, -0.4), (0.16, 0.85)], 10, RUST);
        k.turned(&[(0.24, 0.80), (0.26, 0.82), (0.26, 0.92), (0.24, 0.94)], 10, STEEL);
    });
}

/// A field mast on a concrete block, flying the holder's banner.
pub fn mast(k: &mut Kit) {
    k.block(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.7, 0.9, 1.7), 0.10, CONCRETE);
    k.block(Vec3::new(0.0, 0.55, 0.0), Vec3::new(1.0, 0.4, 1.0), 0.08, CONCRETE);
    k.rod(Vec3::Y * 0.7, Vec3::Y * 6.2, 0.075, 8, STEEL);
    for a in 0..3 {
        let a = a as f32 / 3.0 * TAU;
        k.rod(Vec3::Y * 3.4, Vec3::new(a.sin() * 1.35, 0.0, a.cos() * 1.35), 0.018, 5, STEEL);
    }
    // The banner hangs in folds, set at angles to each other.
    let mut x = 0.10;
    for (i, turn) in [0.22, -0.26, 0.24, -0.2].into_iter().enumerate() {
        k.at(Vec3::new(x, 5.15 - i as f32 * 0.035, 0.0), Quat::from_rotation_y(turn), |k| {
            k.block(Vec3::new(0.27, 0.0, 0.0), Vec3::new(0.56, 1.45, 0.035), 0.01, BANNER)
        });
        x += 0.52;
    }
    k.rod(Vec3::new(0.0, 5.95, 0.0), Vec3::new(2.2, 5.88, 0.0), 0.03, 6, STEEL);
    k.at(Vec3::Y * 6.2, Quat::IDENTITY, |k| {
        k.turned(&[(0.12, 0.0), (0.14, 0.1), (0.0, 0.26)], 8, glowing([1.0, 0.55, 0.2], 6.0))
    });
}

pub fn ring(k: &mut Kit) {
    let brass = glowing([1.0, 0.60, 0.16], 1.6);
    k.hoop(&[(1.0, 0.0), (1.0, 0.03), (0.92, 0.03), (0.92, 0.0)], 40, brass);
}
