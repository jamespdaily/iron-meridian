//! The Diesel Bloc: riveted plate, low and wide, everything a wedge or a
//! drum, exhaust stacks on anything with an engine.

use super::kit::{Kit, Paint, glowing, matte, metal, paint, slick};
use glam::{Quat, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Field paint: mostly the owner's colour, so a side reads from its hulls.
const ARMOUR: Paint = paint([0.10, 0.10, 0.075], 0.7, 0.55);
const ARMOUR_DARK: Paint = paint([0.055, 0.055, 0.045], 0.35, 0.6);
/// Stripes and banners: the owner's colour and nothing else.
const INSIGNIA: Paint = paint([1.0; 3], 1.0, 0.5);
const STEEL: Paint = metal([0.36, 0.34, 0.31], 0.42);
const GUNMETAL: Paint = metal([0.16, 0.155, 0.15], 0.38);
const RUST: Paint = matte([0.16, 0.062, 0.028], 0.85);
const BRASS: Paint = metal([0.72, 0.48, 0.2], 0.32);
const RUBBER: Paint = matte([0.022, 0.021, 0.02], 0.85);
const TRACK: Paint = metal([0.13, 0.115, 0.10], 0.62);
const CANVAS: Paint = matte([0.17, 0.145, 0.09], 0.95);
const WOOD: Paint = matte([0.15, 0.085, 0.042], 0.8);
const CONCRETE: Paint = matte([0.20, 0.19, 0.17], 0.92);
const CONCRETE_DARK: Paint = matte([0.115, 0.11, 0.10], 0.95);
const BRICK: Paint = matte([0.17, 0.072, 0.045], 0.9);
const HAZARD: Paint = paint([0.55, 0.36, 0.03], 0.0, 0.6);
const SOOT: Paint = matte([0.025, 0.023, 0.021], 0.95);
const GLASS: Paint = slick([0.02, 0.025, 0.028], 0.08);
const LAMP: Paint = glowing([1.0, 0.74, 0.38], 9.0);
const WINDOW: Paint = glowing([1.0, 0.44, 0.12], 0.9);
const LENS: Paint = glowing([1.0, 0.42, 0.08], 3.0);
const FLAME: Paint = glowing([1.0, 0.36, 0.07], 16.0);

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn outline(points: &[(f32, f32)]) -> Vec<Vec2> {
    points.iter().map(|&(z, y)| Vec2::new(z, y)).collect()
}

/// An upright exhaust stack or chimney with a sooty mouth.
fn stack(k: &mut Kit, base: Vec3, radius: f32, height: f32, paint: Paint) {
    k.at(base, Quat::IDENTITY, |k| {
        k.turned(&[(radius * 1.25, 0.0), (radius, height * 0.12), (radius * 0.88, height * 0.86)], 12, paint);
        k.turned(
            &[
                (radius * 0.88, height * 0.85),
                (radius * 1.15, height * 0.88),
                (radius * 1.15, height * 0.97),
                (radius, height),
            ],
            12,
            paint,
        );
        k.turned(&[(radius * 0.8, height * 0.99), (radius * 0.8, height * 1.004)], 12, SOOT);
    });
}

/// A row of rivet heads along a line.
fn rivets(k: &mut Kit, from: Vec3, to: Vec3, count: u32, out: Vec3, size: f32, paint: Paint) {
    for i in 0..count {
        let p = from.lerp(to, i as f32 / (count - 1).max(1) as f32);
        k.at(p, Quat::from_rotation_arc(Vec3::Y, out), |k| k.turned(&[(size, 0.0), (0.0, size * 0.8)], 5, paint));
    }
}

// ---- Tank ----

pub const TURRET_PIVOT: Vec3 = Vec3::new(0.0, 1.30, 0.05);
/// From the turret's pivot.
pub const GUN_PIVOT: Vec3 = Vec3::new(0.0, 0.34, 0.62);

pub fn tank_hull(k: &mut Kit) {
    k.both_sides(|k, s| {
        k.track(s * 0.92, 0.50, 3.1, 0.86, TRACK);
        // Road wheels, a drive sprocket and an idler, standing proud of the track.
        for (z, r) in [(-0.78, 0.27), (-0.26, 0.27), (0.26, 0.27), (0.78, 0.27)] {
            k.wheel(v(s * 1.17, 0.31, z), r, 0.09, ARMOUR_DARK);
            k.wheel(v(s * 1.21, 0.31, z), 0.09, 0.08, STEEL);
        }
        for z in [-1.12, 1.12] {
            k.wheel(v(s * 1.17, 0.45, z), 0.29, 0.09, STEEL);
            k.wheel(v(s * 1.21, 0.45, z), 0.11, 0.08, ARMOUR_DARK);
        }
        // Fenders, with the owner's stripe along the edge.
        k.block(v(s * 0.93, 0.95, 0.0), v(0.58, 0.07, 3.0), 0.025, ARMOUR);
        k.block(v(s * 1.215, 0.90, 0.1), v(0.045, 0.15, 1.9), 0.015, INSIGNIA);
        k.slab(
            &outline(&[(1.42, 0.93), (1.68, 0.70), (1.72, 0.74), (1.50, 0.985)]),
            (s * 0.93 - 0.29, s * 0.93 + 0.29),
            0.012,
            ARMOUR,
        );
        // Stowage: a tool box, a rolled tarpaulin and fuel cans.
        k.block(v(s * 0.95, 1.10, 0.72), v(0.34, 0.22, 0.62), 0.035, ARMOUR_DARK);
        k.at(v(s * 0.95, 1.10, -0.02), Quat::from_rotation_x(FRAC_PI_2), |k| {
            k.turned(&[(0.09, -0.36), (0.115, -0.33), (0.115, 0.33), (0.09, 0.36)], 9, CANVAS);
        });
        k.block(v(s * 0.86, 1.13, -0.62), v(0.15, 0.30, 0.24), 0.03, RUST);
        k.block(v(s * 1.04, 1.13, -0.62), v(0.15, 0.30, 0.24), 0.03, ARMOUR);
        // Exhausts climb off the engine deck.
        k.rod(v(s * 0.42, 1.02, -1.18), v(s * 0.42, 1.16, -1.36), 0.085, 9, RUST);
        stack(k, v(s * 0.42, 1.10, -1.38), 0.095, 0.62, RUST);
        // Headlamps in guards.
        k.at(v(s * 0.52, 1.06, 1.22), Quat::from_rotation_x(FRAC_PI_2), |k| {
            k.turned(&[(0.07, -0.10), (0.115, 0.0), (0.115, 0.05)], 10, GUNMETAL);
            k.turned(&[(0.09, 0.045), (0.09, 0.06)], 10, LAMP);
        });
        k.rod(v(s * 0.52, 0.90, 1.18), v(s * 0.52, 1.0, 1.18), 0.03, 6, GUNMETAL);
        // Tow hooks.
        k.block(v(s * 0.42, 0.52, 1.53), v(0.10, 0.14, 0.12), 0.02, STEEL);
        rivets(k, v(s * 0.60, 0.985, 1.05), v(s * 0.60, 0.985, -0.95), 9, Vec3::Y, 0.024, STEEL);
    });
    // The hull: a blunt wedge at the front, a sloped engine deck behind.
    let hull = outline(&[
        (-1.42, 0.42),
        (-1.20, 0.26),
        (1.10, 0.26),
        (1.52, 0.58),
        (1.44, 0.74),
        (0.78, 1.20),
        (-0.62, 1.20),
        (-1.36, 1.02),
        (-1.50, 0.80),
    ]);
    k.slab(&hull, (-0.68, 0.68), 0.045, ARMOUR);
    // Spare links bolted over the nose, a driver's visor and an engine grille.
    for i in 0..5 {
        let x = -0.36 + i as f32 * 0.18;
        k.at(v(x, 0.84, 1.33), Quat::from_rotation_x(0.60), |k| {
            k.block(Vec3::ZERO, v(0.15, 0.045, 0.20), 0.012, TRACK)
        });
    }
    k.at(v(-0.26, 1.10, 0.94), Quat::from_rotation_x(0.60), |k| {
        k.block(Vec3::ZERO, v(0.36, 0.08, 0.15), 0.02, ARMOUR_DARK);
        k.block(v(0.0, 0.035, 0.03), v(0.22, 0.03, 0.05), 0.005, GLASS);
    });
    for i in 0..6 {
        k.block(v(0.0, 1.145 - i as f32 * 0.024, -0.72 - i as f32 * 0.10), v(0.70, 0.05, 0.05), 0.012, GUNMETAL);
    }
    rivets(k, v(-0.58, 0.66, 1.50), v(0.58, 0.66, 1.50), 8, Vec3::Z, 0.026, STEEL);
}

/// Origin at the turret ring.
pub fn tank_turret(k: &mut Kit) {
    k.turned(&[(0.66, -0.12), (0.66, 0.05)], 20, GUNMETAL);
    // Slab-sided, cut back at the cheeks, with an overhanging bustle.
    let side = outline(&[
        (-0.95, 0.12),
        (-0.80, 0.04),
        (0.55, 0.04),
        (0.70, 0.20),
        (0.52, 0.60),
        (-0.35, 0.68),
        (-0.95, 0.60),
    ]);
    k.slab(&side, (-0.52, 0.52), 0.05, ARMOUR);
    k.both_sides(|k, s| {
        k.at(v(s * 0.52, 0.0, -0.08), Quat::from_rotation_z(s * 0.16), |k| {
            let cheek = outline(&[(-0.70, 0.08), (0.42, 0.08), (0.50, 0.22), (0.34, 0.52), (-0.70, 0.55)]);
            k.slab(&cheek, (-0.08, 0.16), 0.035, ARMOUR);
            k.block(v(s * 0.0 + 0.04, 0.33, -0.28), v(0.262, 0.17, 0.30), 0.01, INSIGNIA);
        });
        rivets(k, v(s * 0.44, 0.655, 0.25), v(s * 0.44, 0.685, -0.32), 4, Vec3::Y, 0.024, STEEL);
    });
    // Mantlet, commander's cupola, loader's hatch.
    k.block(v(0.0, 0.34, 0.62), v(0.58, 0.40, 0.22), 0.07, ARMOUR_DARK);
    k.at(v(0.22, 0.62, -0.25), Quat::IDENTITY, |k| {
        k.turned(&[(0.25, 0.0), (0.25, 0.15), (0.21, 0.20)], 14, ARMOUR);
        k.turned(&[(0.18, 0.19), (0.17, 0.24), (0.0, 0.27)], 12, ARMOUR_DARK);
        for i in 0..6 {
            let a = i as f32 / 6.0 * TAU;
            k.at(v(a.sin() * 0.245, 0.11, a.cos() * 0.245), Quat::from_rotation_y(a), |k| {
                k.block(Vec3::ZERO, v(0.10, 0.05, 0.03), 0.008, GLASS)
            });
        }
    });
    k.at(v(-0.24, 0.65, -0.20), Quat::IDENTITY, |k| {
        k.turned(&[(0.17, 0.0), (0.16, 0.05), (0.0, 0.065)], 10, ARMOUR_DARK)
    });
    // A machine gun by the hatch, a basket on the bustle, an aerial.
    k.rod(v(-0.24, 0.80, -0.22), v(-0.24, 0.86, 0.36), 0.026, 6, GUNMETAL);
    k.block(v(-0.24, 0.80, -0.20), v(0.07, 0.11, 0.24), 0.015, GUNMETAL);
    k.at(v(0.0, 0.34, -1.06), Quat::from_rotation_z(FRAC_PI_2), |k| {
        k.turned(&[(0.10, -0.42), (0.13, -0.38), (0.13, 0.38), (0.10, 0.42)], 9, CANVAS);
    });
    k.rod(v(-0.40, 0.60, -0.82), v(-0.44, 1.75, -0.98), 0.012, 5, GUNMETAL);
}

/// Origin at the breech; recoils along -z.
pub fn tank_gun(k: &mut Kit) {
    k.at(Vec3::ZERO, Quat::from_rotation_x(FRAC_PI_2), |k| {
        k.turned(&[(0.15, 0.0), (0.15, 0.34), (0.105, 0.42), (0.085, 1.45)], 12, ARMOUR_DARK);
        k.turned(&[(0.085, 1.42), (0.135, 1.46), (0.135, 1.70), (0.10, 1.74)], 12, GUNMETAL);
        k.turned(&[(0.07, 1.735), (0.07, 1.745)], 10, SOOT);
        k.turned(&[(0.112, 0.92), (0.112, 1.02)], 12, INSIGNIA);
    });
}

// ---- Truck ----

pub fn truck(k: &mut Kit) {
    // Chassis rails and three axles.
    k.block(v(0.0, 0.46, -0.05), v(0.62, 0.14, 2.7), 0.03, GUNMETAL);
    k.both_sides(|k, s| {
        for z in [0.92, -0.45, -1.02] {
            k.wheel(v(s * 0.66, 0.33, z), 0.33, 0.24, RUBBER);
            k.wheel(v(s * 0.755, 0.33, z), 0.18, 0.08, ARMOUR);
            k.wheel(v(s * 0.79, 0.33, z), 0.07, 0.06, STEEL);
        }
        // Wheel arches and a running board.
        k.block(v(s * 0.64, 0.72, 0.94), v(0.30, 0.07, 0.80), 0.03, ARMOUR);
        k.block(v(s * 0.64, 0.74, -0.74), v(0.30, 0.06, 1.32), 0.025, ARMOUR);
        k.block(v(s * 0.66, 0.44, 0.26), v(0.24, 0.05, 0.62), 0.015, STEEL);
        // Headlamps on the arches.
        k.at(v(s * 0.52, 0.86, 1.30), Quat::from_rotation_x(FRAC_PI_2), |k| {
            k.turned(&[(0.05, -0.09), (0.10, 0.0), (0.10, 0.04)], 10, BRASS);
            k.turned(&[(0.08, 0.035), (0.08, 0.05)], 10, LAMP);
        });
        // Doors carry the owner's colour.
        k.block(v(s * 0.545, 0.98, 0.32), v(0.04, 0.34, 0.42), 0.012, INSIGNIA);
        k.block(v(s * 0.545, 1.33, 0.32), v(0.03, 0.22, 0.36), 0.008, GLASS);
    });
    // Bonnet with a tall radiator, and a square cab.
    let bonnet = outline(&[(0.56, 0.56), (1.40, 0.56), (1.40, 1.00), (1.30, 1.08), (0.56, 1.16)]);
    k.slab(&bonnet, (-0.34, 0.34), 0.05, ARMOUR);
    k.block(v(0.0, 0.80, 1.41), v(0.50, 0.46, 0.06), 0.02, BRASS);
    for i in 0..5 {
        k.block(v(-0.18 + i as f32 * 0.09, 0.80, 1.445), v(0.025, 0.38, 0.03), 0.005, SOOT);
    }
    k.block(v(0.0, 0.48, 1.48), v(1.24, 0.13, 0.08), 0.025, STEEL);
    let cab = outline(&[(0.04, 0.56), (0.60, 0.56), (0.60, 1.14), (0.50, 1.54), (0.04, 1.58)]);
    k.slab(&cab, (-0.53, 0.53), 0.05, ARMOUR);
    k.at(v(0.0, 1.33, 0.565), Quat::from_rotation_x(-0.245), |k| k.block(Vec3::ZERO, v(0.86, 0.26, 0.03), 0.01, GLASS));
    stack(k, v(0.44, 0.95, -0.03), 0.055, 0.98, RUST);
    // The tank it hauls crude in, strapped down.
    k.at(v(0.0, 1.10, -0.74), Quat::from_rotation_x(FRAC_PI_2), |k| {
        k.turned(&[(0.32, -0.74), (0.44, -0.68), (0.48, -0.58), (0.48, 0.58), (0.44, 0.68), (0.32, 0.74)], 18, ARMOUR);
        for y in [-0.42, 0.0, 0.42] {
            k.turned(&[(0.48, y - 0.045), (0.50, y - 0.03), (0.50, y + 0.03), (0.48, y + 0.045)], 18, STEEL);
        }
        k.turned(&[(0.487, 0.16), (0.487, 0.29)], 18, INSIGNIA);
    });
    k.at(v(0.0, 1.55, -0.74), Quat::IDENTITY, |k| k.turned(&[(0.16, 0.0), (0.16, 0.10), (0.12, 0.13)], 10, BRASS));
    k.block(v(0.0, 0.62, -0.74), v(0.72, 0.20, 1.10), 0.03, GUNMETAL);
}

// ---- Rifleman ----

/// Where the legs hang from: half a stance either side of this.
pub const HIP: Vec3 = Vec3::new(0.12, 0.72, 0.0);

pub fn soldier_leg(k: &mut Kit) {
    k.block(v(0.0, -0.24, 0.0), v(0.17, 0.52, 0.20), 0.04, CANVAS);
    k.block(v(0.0, -0.60, 0.03), v(0.17, 0.24, 0.30), 0.045, RUBBER);
}

/// Everything above the hips, at one and a bit times life size, as miniatures are.
pub fn soldier(k: &mut Kit) {
    // A greatcoat that flares below the belt.
    let skirt = outline(&[(-0.21, 0.42), (0.21, 0.42), (0.16, 0.92), (-0.16, 0.92)]);
    k.slab(&skirt, (-0.26, 0.26), 0.05, ARMOUR);
    k.block(v(0.0, 0.92, 0.0), v(0.47, 0.08, 0.35), 0.02, WOOD);
    let chest = outline(&[(-0.15, 0.94), (0.16, 0.94), (0.19, 1.20), (0.12, 1.40), (-0.13, 1.40), (-0.18, 1.18)]);
    k.slab(&chest, (-0.25, 0.25), 0.055, ARMOUR);
    // Shoulder plates in the owner's colour, a pack with a bedroll, pouches.
    k.both_sides(|k, s| {
        k.at(v(s * 0.29, 1.34, 0.0), Quat::from_rotation_z(-s * 0.5), |k| {
            k.block(Vec3::ZERO, v(0.21, 0.09, 0.28), 0.03, INSIGNIA)
        });
        k.block(v(s * 0.13, 0.98, 0.20), v(0.13, 0.13, 0.08), 0.02, WOOD);
    });
    k.block(v(0.0, 1.16, -0.27), v(0.36, 0.40, 0.18), 0.04, CANVAS);
    k.at(v(0.0, 1.41, -0.27), Quat::from_rotation_z(FRAC_PI_2), |k| {
        k.turned(&[(0.06, -0.23), (0.08, -0.20), (0.08, 0.20), (0.06, 0.23)], 8, ARMOUR_DARK);
    });
    // Gas mask and a wide-brimmed helmet.
    k.at(v(0.0, 1.42, 0.01), Quat::IDENTITY, |k| k.turned(&[(0.10, 0.0), (0.13, 0.08), (0.13, 0.24)], 10, RUBBER));
    k.at(v(0.0, 1.49, 0.13), Quat::from_rotation_x(1.9), |k| {
        k.turned(&[(0.05, 0.0), (0.06, 0.10), (0.05, 0.13)], 8, GUNMETAL)
    });
    k.both_sides(|k, s| {
        k.at(v(s * 0.055, 1.58, 0.115), Quat::from_rotation_x(FRAC_PI_2), |k| {
            k.turned(&[(0.035, 0.0), (0.035, 0.03)], 8, LENS)
        });
    });
    k.at(v(0.0, 1.62, 0.0), Quat::from_rotation_x(0.06), |k| {
        k.turned(&[(0.215, 0.0), (0.225, 0.02), (0.165, 0.07), (0.150, 0.15), (0.09, 0.215), (0.0, 0.235)], 14, ARMOUR);
    });
    // Rifle held across the body, both hands on it.
    k.at(v(0.10, 1.10, 0.27), Quat::from_rotation_y(-0.12) * Quat::from_rotation_x(-0.10), |k| {
        k.block(v(0.0, -0.03, -0.18), v(0.055, 0.12, 0.34), 0.018, WOOD);
        k.block(v(0.0, 0.0, 0.10), v(0.05, 0.08, 0.40), 0.015, WOOD);
        k.rod(v(0.0, 0.035, 0.05), v(0.0, 0.035, 0.72), 0.02, 6, GUNMETAL);
        k.block(v(0.0, 0.035, 0.80), v(0.012, 0.035, 0.22), 0.004, STEEL);
    });
    k.rod(v(0.31, 1.28, 0.02), v(0.34, 1.02, 0.08), 0.07, 7, ARMOUR);
    k.rod(v(0.34, 1.02, 0.08), v(0.13, 1.05, 0.22), 0.062, 7, ARMOUR);
    k.rod(v(-0.31, 1.28, 0.02), v(-0.27, 1.03, 0.20), 0.07, 7, ARMOUR);
    k.rod(v(-0.27, 1.03, 0.20), v(0.06, 1.12, 0.42), 0.062, 7, ARMOUR);
}

// ---- Buildings ----

/// A concrete pad reaching far enough down to stand on sloping ground.
fn pad(k: &mut Kit, half: f32) {
    k.block(v(0.0, -2.85, 0.0), v(half * 2.0 - 0.1, 6.0, half * 2.0 - 0.1), 0.12, CONCRETE_DARK);
}

/// Lit windows in a row along x on a wall facing `turn`.
fn windows(k: &mut Kit, centre: Vec3, turn: f32, count: u32, gap: f32, size: Vec2) {
    k.at(centre, Quat::from_rotation_y(turn), |k| {
        for i in 0..count {
            let x = (i as f32 - (count - 1) as f32 / 2.0) * gap;
            k.block(v(x, 0.0, 0.0), v(size.x + 0.14, size.y + 0.14, 0.10), 0.03, CONCRETE_DARK);
            k.block(v(x, 0.0, 0.035), v(size.x, size.y, 0.06), 0.01, WINDOW);
            k.block(v(x, 0.0, 0.06), v(0.05, size.y, 0.05), 0.01, GUNMETAL);
        }
    });
}

/// Black and yellow bars, for doors that can hurt you.
fn hazard_strip(k: &mut Kit, from: Vec3, to: Vec3, count: u32) {
    let step = (to - from) / count as f32;
    for i in 0..count {
        let paint = if i % 2 == 0 { HAZARD } else { SOOT };
        k.block(from + step * (i as f32 + 0.5), v(step.x.abs().max(0.16), step.y.abs().max(0.16), 0.08), 0.008, paint);
    }
}

pub const HQ_LAMP: Vec3 = Vec3::new(0.0, 9.05, -0.9);

/// A stepped bunker with a command tower. 10 m square.
pub fn hq(k: &mut Kit) {
    pad(k, 5.0);
    // Splayed ground floor, buttressed.
    let base = outline(&[(-4.4, 0.0), (4.1, 0.0), (3.6, 2.9), (-4.0, 2.9)]);
    k.slab(&base, (-4.3, 4.3), 0.16, CONCRETE);
    k.both_sides(|k, s| {
        for z in [-3.1, -1.1, 0.9, 2.7] {
            let rib = outline(&[(z - 0.28, 0.0), (z + 0.28, 0.0), (z + 0.28, 2.6), (z - 0.28, 2.6)]);
            k.slab(&rib, (s * 4.45 - 0.22, s * 4.45 + 0.22), 0.07, CONCRETE_DARK);
        }
        windows(k, v(s * 4.31, 1.75, -0.1), s * FRAC_PI_2, 3, 1.95, Vec2::new(0.95, 0.42));
        // Banners either side of the door.
        k.at(v(s * 2.75, 2.05, 3.80), Quat::from_rotation_x(-0.17), |k| {
            k.block(v(0.0, 0.0, 0.05), v(1.05, 2.9, 0.07), 0.02, INSIGNIA);
            k.at(v(0.0, 0.35, 0.09), Quat::from_rotation_x(FRAC_PI_2), |k| {
                k.turned(&[(0.34, 0.0), (0.34, 0.03)], 8, SOOT);
                k.turned(&[(0.20, 0.0), (0.20, 0.05)], 8, BRASS);
            });
            k.block(v(0.0, 1.50, 0.06), v(1.25, 0.10, 0.12), 0.03, BRASS);
        });
        // Gun ports of the upper floor.
        windows(k, v(s * 3.02, 4.1, -0.4), s * FRAC_PI_2, 2, 1.7, Vec2::new(1.0, 0.36));
        stack(k, v(s * 2.35, 2.9, -3.2), 0.34, 4.6, RUST);
    });
    // Blast door under a canopy.
    k.block(v(0.0, 1.15, 3.92), v(2.5, 2.4, 0.36), 0.08, ARMOUR_DARK);
    k.block(v(0.0, 1.05, 4.10), v(1.9, 2.0, 0.12), 0.05, STEEL);
    k.block(v(0.0, 1.05, 4.17), v(0.08, 2.0, 0.06), 0.02, SOOT);
    hazard_strip(k, v(-1.2, 2.22, 4.13), v(1.2, 2.22, 4.13), 10);
    k.block(v(0.0, 2.62, 4.0), v(3.1, 0.20, 1.25), 0.06, ARMOUR);
    // Upper floors step in and in again.
    k.block(v(0.0, 3.95, -0.4), v(6.0, 2.2, 5.4), 0.14, CONCRETE);
    k.block(v(0.0, 5.10, -0.4), v(6.3, 0.22, 5.7), 0.06, ARMOUR);
    k.block(v(0.0, 3.05, -0.1), v(8.3, 0.24, 7.7), 0.07, ARMOUR);
    windows(k, v(0.0, 4.1, 2.31), 0.0, 4, 1.3, Vec2::new(0.85, 0.40));
    // The tower, with a wrap-round bridge.
    k.block(v(0.0, 6.0, -0.9), v(2.9, 1.9, 2.9), 0.14, CONCRETE);
    k.block(v(0.0, 7.15, -0.9), v(3.6, 0.85, 3.6), 0.12, ARMOUR);
    for turn in 0..4 {
        k.at(v(0.0, 7.2, -0.9), Quat::from_rotation_y(turn as f32 * FRAC_PI_2), |k| {
            k.block(v(0.0, 0.0, 1.81), v(2.7, 0.30, 0.05), 0.01, WINDOW);
            for i in 0..4 {
                k.block(v(-1.0 + i as f32 * 0.667, 0.0, 1.84), v(0.07, 0.34, 0.06), 0.01, GUNMETAL);
            }
            k.block(v(0.0, -1.2, 1.46), v(0.5, 1.7, 0.12), 0.04, INSIGNIA);
        });
    }
    k.block(v(0.0, 7.68, -0.9), v(3.9, 0.20, 3.9), 0.06, ARMOUR_DARK);
    // The lamp's mount and a wireless mast.
    k.at(v(0.0, 7.75, -0.9), Quat::IDENTITY, |k| k.turned(&[(0.55, 0.0), (0.38, 0.3), (0.30, 0.95)], 12, GUNMETAL));
    k.rod(v(1.3, 7.7, -2.2), v(1.3, 11.6, -2.2), 0.05, 6, STEEL);
    for (y, w) in [(9.4, 1.0), (10.2, 0.8), (11.0, 0.55)] {
        k.block(v(1.3, y, -2.2), v(w, 0.05, 0.05), 0.01, STEEL);
    }
    // Sandbags and crates by the door.
    k.both_sides(|k, s| {
        for (i, y) in [(0, 0.29), (1, 0.29), (2, 0.29), (0, 0.51), (1, 0.51)] {
            let x = s * (1.75 + i as f32 * 0.52 + if y > 0.4 { 0.26 } else { 0.0 });
            k.block(v(x, y, 4.55), v(0.50, 0.22, 0.32), 0.09, CANVAS);
        }
    });
    k.block(v(-3.7, 0.55, 4.35), v(0.7, 0.75, 0.6), 0.04, WOOD);
}

/// A searchlight head, pivoting at the origin and shining along +z.
pub fn hq_lamp(k: &mut Kit) {
    k.both_sides(|k, s| k.block(v(s * 0.52, 0.0, 0.0), v(0.10, 0.75, 0.28), 0.03, GUNMETAL));
    k.block(v(0.0, -0.40, 0.0), v(1.14, 0.12, 0.34), 0.03, GUNMETAL);
    k.at(v(0.0, 0.08, 0.0), Quat::from_rotation_x(FRAC_PI_2 + 0.25), |k| {
        k.turned(&[(0.22, -0.40), (0.42, -0.28), (0.45, 0.30), (0.42, 0.34)], 16, ARMOUR);
        k.turned(&[(0.37, 0.33), (0.37, 0.35)], 16, LAMP);
    });
}

/// From the refinery's origin.
pub const PUMP_PIVOT: Vec3 = Vec3::new(-2.35, 2.75, 1.55);

/// Distillation columns, storage tanks and a pump, tied together with pipe. 8 m square.
pub fn refinery(k: &mut Kit) {
    pad(k, 4.0);
    // Two columns with catwalks, one tall and one squat.
    for (x, z, r, h) in [(-1.5, -2.2, 0.85, 7.6), (0.75, -2.45, 0.68, 5.9)] {
        k.at(v(x, 0.1, z), Quat::IDENTITY, |k| {
            k.turned(
                &[(r * 1.25, 0.0), (r * 1.25, 0.5), (r, 0.7), (r, h - 0.5), (r * 0.75, h - 0.15), (0.0, h)],
                18,
                ARMOUR,
            );
            for i in 1..4 {
                let y = 0.7 + (h - 1.4) * i as f32 / 4.0;
                k.turned(&[(r, y - 0.07), (r * 1.42, y - 0.05), (r * 1.42, y + 0.02), (r, y + 0.05)], 18, STEEL);
                k.turned(
                    &[(r * 1.40, y + 0.42), (r * 1.44, y + 0.44), (r * 1.44, y + 0.47), (r * 1.40, y + 0.49)],
                    18,
                    HAZARD,
                );
            }
            k.turned(&[(r * 1.012, h - 1.25), (r * 1.012, h - 0.75)], 18, INSIGNIA);
        });
        k.block(v(x, 1.0, z + r + 0.1), v(0.5, 0.9, 0.2), 0.04, GUNMETAL);
    }
    // The furnace house between them and the tanks.
    k.block(v(2.35, 1.35, -1.9), v(2.5, 2.6, 2.7), 0.12, BRICK);
    k.block(v(2.35, 2.75, -1.9), v(2.75, 0.24, 2.95), 0.06, ARMOUR_DARK);
    windows(k, v(2.35, 1.35, -0.54), 0.0, 2, 1.0, Vec2::new(0.55, 0.75));
    stack(k, v(2.9, 2.8, -2.5), 0.36, 4.4, BRICK);
    // The flare: waste gas burning off high up.
    k.rod(v(3.4, 0.1, 0.35), v(3.4, 7.0, 0.35), 0.10, 8, STEEL);
    k.at(v(3.4, 6.95, 0.35), Quat::IDENTITY, |k| {
        k.turned(&[(0.12, 0.0), (0.24, 0.22), (0.24, 0.36)], 10, RUST);
        k.turned(&[(0.16, 0.34), (0.22, 0.55), (0.11, 0.95), (0.0, 1.3)], 8, FLAME);
    });
    // Storage tanks lying in cradles.
    for (z, team) in [(1.05, false), (2.65, true)] {
        k.at(v(1.75, 1.05, z), Quat::from_rotation_z(FRAC_PI_2), |k| {
            k.turned(
                &[(0.45, -1.75), (0.64, -1.66), (0.70, -1.45), (0.70, 1.45), (0.64, 1.66), (0.45, 1.75)],
                18,
                ARMOUR,
            );
            for y in [-1.0, 1.0] {
                k.turned(&[(0.70, y - 0.08), (0.73, y - 0.06), (0.73, y + 0.06), (0.70, y + 0.08)], 18, STEEL);
            }
            if team {
                k.turned(&[(0.708, -0.28), (0.708, 0.28)], 18, INSIGNIA);
            }
        });
        for x in [0.75, 2.75] {
            k.block(v(x, 0.42, z), v(0.32, 0.72, 1.15), 0.05, CONCRETE);
        }
    }
    // Pipework along the front and up to the columns.
    k.rod(v(-3.2, 0.55, -0.55), v(3.0, 0.55, -0.55 + 0.35), 0.15, 10, BRASS);
    k.rod(v(-3.2, 0.95, -0.55), v(0.3, 0.95, -0.35), 0.11, 10, RUST);
    for (x, h) in [(-2.4, 4.6), (-0.35, 3.8)] {
        k.rod(v(x, 0.5, -0.5), v(x, h, -0.75), 0.12, 9, STEEL);
        k.rod(v(x, h, -0.75), v(x + 0.6, h, -1.9), 0.12, 9, STEEL);
        k.at(v(x, h, -0.75), Quat::IDENTITY, |k| k.turned(&[(0.0, -0.18), (0.18, 0.0), (0.0, 0.18)], 9, STEEL));
    }
    for x in [-2.8, -1.2, 0.4] {
        k.at(v(x, 0.55, -0.30), Quat::from_rotation_x(FRAC_PI_2), |k| {
            k.turned(&[(0.03, 0.0), (0.03, 0.22)], 6, GUNMETAL);
            k.turned(&[(0.16, 0.20), (0.19, 0.22), (0.19, 0.25), (0.16, 0.27)], 10, HAZARD);
        });
    }
    // The pump's A-frame and motor house; its beam is a model of its own.
    let p = PUMP_PIVOT;
    k.both_sides(|k, s| {
        k.rod(v(p.x + s * 0.32, 0.1, p.z - 0.75), v(p.x + s * 0.18, p.y, p.z), 0.08, 7, HAZARD);
        k.rod(v(p.x + s * 0.32, 0.1, p.z + 0.75), v(p.x + s * 0.18, p.y, p.z), 0.08, 7, HAZARD);
    });
    k.block(v(p.x, 0.55, p.z - 1.25), v(0.95, 0.95, 0.8), 0.07, ARMOUR_DARK);
    k.at(v(p.x, 0.1, p.z + 1.5), Quat::IDENTITY, |k| {
        k.turned(&[(0.32, 0.0), (0.32, 0.25), (0.14, 0.35), (0.14, 1.0)], 10, GUNMETAL)
    });
    // Where trucks unload: hoses on a rail under a lamp.
    k.block(v(-0.4, 0.75, 3.35), v(1.6, 0.14, 0.18), 0.03, GUNMETAL);
    for x in [-1.0, -0.4, 0.2] {
        k.rod(v(x, 0.10, 3.35), v(x, 0.78, 3.35), 0.07, 8, RUBBER);
    }
    k.rod(v(-3.4, 0.1, 3.4), v(-3.4, 2.7, 3.4), 0.06, 7, GUNMETAL);
    k.block(v(-3.4, 2.72, 3.4), v(0.30, 0.16, 0.30), 0.04, LAMP);
    hazard_strip(k, v(-1.5, 0.22, 3.86), v(1.5, 0.22, 3.86), 12);
}

/// Nods about x, with its head over the well along +z.
pub fn pump_beam(k: &mut Kit) {
    k.block(v(0.0, 0.12, 0.1), v(0.24, 0.30, 2.9), 0.05, ARMOUR);
    let head = outline(&[(1.45, -0.55), (1.72, -0.30), (1.80, 0.10), (1.70, 0.48), (1.45, 0.62)]);
    k.slab(&head, (-0.15, 0.15), 0.04, INSIGNIA);
    k.block(v(0.0, -0.10, -1.25), v(0.62, 0.72, 0.42), 0.07, GUNMETAL);
    k.at(Vec3::ZERO, Quat::from_rotation_z(FRAC_PI_2), |k| k.turned(&[(0.13, -0.27), (0.13, 0.27)], 10, STEEL));
}

/// A sawtooth-roofed assembly hall with a door tanks fit through. 8 m square.
pub fn factory(k: &mut Kit) {
    pad(k, 4.0);
    k.block(v(0.0, 1.75, -0.35), v(7.2, 3.4, 6.7), 0.14, BRICK);
    k.block(v(0.0, 3.45, -0.35), v(7.5, 0.26, 7.0), 0.07, ARMOUR);
    // Roof bays, each with its glazing facing the light.
    for i in 0..3 {
        let z = -3.55 + i as f32 * 2.13;
        let bay = outline(&[(z, 3.5), (z + 2.05, 3.5), (z + 2.05, 5.15), (z + 1.90, 5.15)]);
        k.slab(&bay, (-3.45, 3.45), 0.05, ARMOUR);
        k.block(v(0.0, 4.35, z + 2.06), v(6.3, 1.05, 0.06), 0.015, WINDOW);
        for j in 0..9 {
            k.block(v(-3.1 + j as f32 * 0.775, 4.35, z + 2.09), v(0.08, 1.15, 0.08), 0.015, GUNMETAL);
        }
    }
    k.both_sides(|k, s| {
        // Piers up the walls, windows between.
        for z in [-3.45, -1.4, 0.65, 2.75] {
            k.block(v(s * 3.68, 1.75, z), v(0.34, 3.4, 0.46), 0.06, CONCRETE);
        }
        windows(k, v(s * 3.62, 2.05, -0.36), s * FRAC_PI_2, 3, 2.08, Vec2::new(1.1, 0.95));
        // The door's frame, and the owner's colours beside it.
        k.block(v(s * 1.72, 1.55, 3.08), v(0.42, 3.0, 0.42), 0.07, CONCRETE);
        k.block(v(s * 2.70, 1.95, 3.03), v(0.95, 2.1, 0.08), 0.02, INSIGNIA);
        k.at(v(s * 2.70, 2.15, 3.07), Quat::from_rotation_x(FRAC_PI_2), |k| {
            k.turned(&[(0.32, 0.0), (0.32, 0.03)], 8, SOOT);
            k.turned(&[(0.19, 0.0), (0.19, 0.05)], 8, BRASS);
        });
        k.rod(v(s * 1.72, 3.05, 3.2), v(s * 1.72, 3.2, 3.55), 0.04, 6, GUNMETAL);
        k.block(v(s * 1.72, 3.15, 3.62), v(0.30, 0.14, 0.26), 0.04, LAMP);
    });
    // The door itself: dark ribbed steel under a hazard-striped lintel.
    k.block(v(0.0, 1.40, 3.02), v(3.05, 2.65, 0.12), 0.03, SOOT);
    for i in 0..7 {
        k.block(v(0.0, 0.32 + i as f32 * 0.37, 3.09), v(2.95, 0.29, 0.09), 0.035, STEEL);
    }
    hazard_strip(k, v(-1.55, 2.86, 3.22), v(1.55, 2.86, 3.22), 14);
    k.block(v(0.0, 0.20, 3.55), v(3.3, 0.16, 0.75), 0.05, STEEL);
    // Chimneys at the back, bound with iron.
    for (x, h) in [(-2.5, 5.6), (-1.25, 4.8)] {
        stack(k, v(x, 3.5, -3.05), 0.40, h, BRICK);
        k.at(v(x, 3.5 + h * 0.5, -3.05), Quat::IDENTITY, |k| k.turned(&[(0.42, -0.06), (0.42, 0.06)], 12, GUNMETAL));
    }
    // Scrap and drums along one wall.
    for (x, z, paint) in [(-3.0, 3.45, RUST), (-2.45, 3.55, ARMOUR), (3.1, 3.5, RUST)] {
        k.at(v(x, 0.14, z), Quat::from_rotation_y(x * PI), |k| {
            k.turned(
                &[(0.24, 0.0), (0.25, 0.03), (0.24, 0.25), (0.255, 0.28), (0.24, 0.31), (0.25, 0.62), (0.22, 0.65)],
                12,
                paint,
            );
        });
    }
}
