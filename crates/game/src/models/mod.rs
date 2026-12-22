//! Every model in the game and the number the renderer knows it by.
//!
//! Models are built in code from [`kit`] parts until the art pipeline can
//! bring in authored ones. The renderer only sees meshes, so the two can mix.

mod bloc;
mod field;
pub mod kit;

use glam::Vec3;
use im_render::ModelMesh;
use im_sim::BuildingKind;

/// One mesh. A unit with parts that move apart is several.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Model {
    TankHull,
    TankTurret,
    TankGun,
    Truck,
    Soldier,
    /// One leg, hanging from the hip at the origin.
    SoldierLeg,
    Hq,
    /// The lamp that turns on the HQ's roof.
    HqLamp,
    Refinery,
    /// The refinery's nodding pump beam, pivoting at the origin.
    PumpBeam,
    Factory,
    Deposit,
    /// A capture point's mast; its banner shows who holds it.
    Mast,
    /// A flat ring one metre in radius, laid under what is selected.
    Ring,
}

impl Model {
    pub const ALL: [Model; 14] = [
        Model::TankHull,
        Model::TankTurret,
        Model::TankGun,
        Model::Truck,
        Model::Soldier,
        Model::SoldierLeg,
        Model::Hq,
        Model::HqLamp,
        Model::Refinery,
        Model::PumpBeam,
        Model::Factory,
        Model::Deposit,
        Model::Mast,
        Model::Ring,
    ];

    fn build(self) -> ModelMesh {
        let mut k = kit::Kit::new();
        match self {
            Model::TankHull => bloc::tank_hull(&mut k),
            Model::TankTurret => bloc::tank_turret(&mut k),
            Model::TankGun => bloc::tank_gun(&mut k),
            Model::Truck => bloc::truck(&mut k),
            Model::Soldier => bloc::soldier(&mut k),
            Model::SoldierLeg => bloc::soldier_leg(&mut k),
            Model::Hq => bloc::hq(&mut k),
            Model::HqLamp => bloc::hq_lamp(&mut k),
            Model::Refinery => bloc::refinery(&mut k),
            Model::PumpBeam => bloc::pump_beam(&mut k),
            Model::Factory => bloc::factory(&mut k),
            Model::Deposit => field::deposit(&mut k),
            Model::Mast => field::mast(&mut k),
            Model::Ring => field::ring(&mut k),
        }
        k.finish()
    }
}

/// Every model's mesh, in the order of [`Model`]'s numbers.
pub fn all() -> Vec<ModelMesh> {
    Model::ALL.iter().map(|m| m.build()).collect()
}

/// Where a tank's turret turns and its gun pivots, from the hull's origin on the ground.
pub use bloc::{GUN_PIVOT, HIP, HQ_LAMP, PUMP_PIVOT, TURRET_PIVOT};

/// A building's height to its main roof, for picking and for rising out of the ground.
pub fn building_height(kind: BuildingKind) -> f32 {
    match kind {
        BuildingKind::Hq => 7.4,
        BuildingKind::Refinery => 6.0,
        BuildingKind::Factory => 5.0,
    }
}

/// Where a tank's gun ends when it is level, turned with the turret, from the hull's origin.
pub const TANK_MUZZLE: Vec3 = Vec3::new(0.0, 1.64, 2.45);
pub const SOLDIER_MUZZLE: Vec3 = Vec3::new(0.02, 1.22, 1.15);
pub const TANK_EXHAUSTS: [Vec3; 2] = [Vec3::new(0.42, 1.78, -1.38), Vec3::new(-0.42, 1.78, -1.38)];
pub const TRUCK_EXHAUST: [Vec3; 1] = [Vec3::new(0.44, 1.98, -0.03)];
/// The top of the refinery's flare stack.
pub const FLARE: Vec3 = Vec3::new(3.4, 7.7, 0.35);

/// The mouths of a building's chimneys.
pub fn chimneys(kind: BuildingKind) -> &'static [Vec3] {
    const HQ: [Vec3; 2] = [Vec3::new(2.35, 7.6, -3.2), Vec3::new(-2.35, 7.6, -3.2)];
    const REFINERY: [Vec3; 1] = [Vec3::new(2.9, 7.3, -2.5)];
    const FACTORY: [Vec3; 2] = [Vec3::new(-2.5, 9.2, -3.05), Vec3::new(-1.25, 8.4, -3.05)];
    match kind {
        BuildingKind::Hq => &HQ,
        BuildingKind::Refinery => &REFINERY,
        BuildingKind::Factory => &FACTORY,
    }
}

/// To the very top, chimneys and masts included.
pub fn building_full_height(kind: BuildingKind) -> f32 {
    match kind {
        BuildingKind::Hq => 11.7,
        BuildingKind::Refinery => 8.4,
        BuildingKind::Factory => 9.2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(m: &ModelMesh) -> (Vec3, Vec3) {
        let points = m.vertices.iter().map(|v| Vec3::from(v.position));
        (points.clone().reduce(Vec3::min).unwrap(), points.reduce(Vec3::max).unwrap())
    }

    #[test]
    fn numbers_match_the_order_meshes_are_given_in() {
        for (i, m) in Model::ALL.iter().enumerate() {
            assert_eq!(*m as usize, i);
        }
        assert_eq!(all().len(), Model::ALL.len());
    }

    #[test]
    fn meshes_are_whole_and_within_budget() {
        for m in Model::ALL {
            let mesh = m.build();
            let triangles = mesh.indices.len() / 3;
            // Hundreds of units can be on screen; a dozen buildings can.
            let budget = match m {
                Model::Hq | Model::Refinery | Model::Factory => 14_000,
                Model::SoldierLeg => 300,
                _ => 6_000,
            };
            assert!((1..=budget).contains(&triangles), "{m:?} has {triangles} triangles");
            assert!(mesh.indices.iter().all(|i| (*i as usize) < mesh.vertices.len()));
            for v in &mesh.vertices {
                assert!(v.position.iter().chain(&v.normal).all(|c| c.is_finite()), "{m:?}");
                assert!((Vec3::from(v.normal).length() - 1.0).abs() < 1e-3, "{m:?} normal {:?}", v.normal);
            }
        }
    }

    #[test]
    fn buildings_stand_inside_their_footprints_and_reach_their_height() {
        for (m, kind) in [
            (Model::Hq, BuildingKind::Hq),
            (Model::Refinery, BuildingKind::Refinery),
            (Model::Factory, BuildingKind::Factory),
        ] {
            let (low, high) = bounds(&m.build());
            let half = kind.footprint() as f32; // cells of 2 m, halved
            for edge in [-low.x, -low.z, high.x, high.z] {
                assert!(edge <= half + 1e-3, "{m:?} sticks out {edge} m of {half}");
            }
            let full = building_full_height(kind);
            assert!((full - 0.3..=full).contains(&high.y), "{m:?} is {} m tall, not {full}", high.y);
            assert!(high.y >= building_height(kind), "{m:?} is {} m tall", high.y);
            assert!(low.y < -1.0, "{m:?} needs foundations for sloping ground");
        }
    }

    #[test]
    fn units_carry_their_owners_colour() {
        for m in [Model::TankHull, Model::TankTurret, Model::Truck, Model::Soldier, Model::Hq, Model::Mast] {
            assert!(m.build().vertices.iter().any(|v| v.color[3] > 0.9), "{m:?} shows no owner");
        }
    }
}
