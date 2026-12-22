//! Every model in the game and the number the renderer knows it by.
//!
//! Finished units are [`Figure`]s made by the scripts in `art/figures`. The
//! rest are still [`Model`]s, built in code from [`kit`] parts.

mod bloc;
mod field;
mod figure;
pub mod kit;
pub mod soldier;

use anyhow::Context;
use glam::Vec3;
use im_render::{Ground, GroundMaterial, ModelMesh};
use im_sim::BuildingKind;
use std::path::Path;
use std::sync::LazyLock;

pub use figure::Skeleton;

/// One mesh. A unit with parts that move apart is several.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Model {
    Truck,
    /// One leg, hanging from the hip at the origin.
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
    pub const ALL: [Model; 9] = [
        Model::Truck,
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
            Model::Truck => bloc::truck(&mut k),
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

pub use bloc::{HQ_LAMP, PUMP_PIVOT};

/// A textured unit, or a piece of scenery, with bones, and the number the renderer knows it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Figure {
    /// The Diesel Bloc's main tank.
    Foreman,
    /// The Diesel Bloc's Line Shift rifleman.
    Rifleman,
    /// A dead land battleship, for the horizon.
    Landship,
    /// A dead airship, for the horizon.
    Airship,
}

macro_rules! skeleton {
    ($name:literal) => {{
        static READ: LazyLock<Skeleton> =
            LazyLock::new(|| Skeleton::read(include_str!(concat!("../../../../data/figures/", $name, ".ron"))));
        &READ
    }};
}

impl Figure {
    pub const ALL: [Figure; 4] = [Figure::Foreman, Figure::Rifleman, Figure::Landship, Figure::Airship];

    /// What its files are called.
    fn name(self) -> &'static str {
        match self {
            Figure::Foreman => "foreman",
            Figure::Rifleman => "rifleman",
            Figure::Landship => "landship",
            Figure::Airship => "airship",
        }
    }

    pub fn skeleton(self) -> &'static Skeleton {
        match self {
            Figure::Foreman => skeleton!("foreman"),
            Figure::Rifleman => skeleton!("rifleman"),
            Figure::Landship => skeleton!("landship"),
            Figure::Airship => skeleton!("airship"),
        }
    }
}

/// Loads every figure from the `data` folder, in the order of [`Figure`]'s numbers.
pub fn figures(data: &Path) -> anyhow::Result<Vec<im_render::Figure>> {
    Figure::ALL.iter().map(|f| f.skeleton().load(&data.join("figures"), f.name())).collect()
}

/// Loads what the ground is made of from the `data` folder.
pub fn ground(data: &Path) -> anyhow::Result<Ground> {
    let material = |name: &str| {
        let picture = |kind: &str, srgb: bool| {
            let path = data.join("ground").join(format!("{name}_{kind}.webp"));
            figure::texture(&path, srgb).with_context(|| format!("loading {}", path.display()))
        };
        anyhow::Ok(GroundMaterial { color: picture("color", true)?, surface: picture("surface", false)? })
    };
    std::thread::scope(|s| {
        let [turf, mud, gravel] = ["turf", "mud", "gravel"].map(|name| s.spawn(move || material(name)));
        let rock = material("rock")?;
        let [turf, mud, gravel] = [turf, mud, gravel].map(|m| m.join().expect("a loader panicked"));
        Ok(Ground { turf: turf?, mud: mud?, gravel: gravel?, rock })
    })
}

/// A building's height to its main roof, for picking and for rising out of the ground.
pub fn building_height(kind: BuildingKind) -> f32 {
    match kind {
        BuildingKind::Hq => 7.4,
        BuildingKind::Refinery => 6.0,
        BuildingKind::Factory => 5.0,
    }
}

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
    use glam::Affine3A;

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
        for m in [Model::Truck, Model::Hq, Model::Mast] {
            assert!(m.build().vertices.iter().any(|v| v.color[3] > 0.9), "{m:?} shows no owner");
        }
    }

    /// The figures as the game loads them.
    fn loaded() -> Vec<im_render::Figure> {
        for (i, f) in Figure::ALL.iter().enumerate() {
            assert_eq!(*f as usize, i);
        }
        figures(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap()
    }

    #[test]
    fn figures_are_whole_and_within_budget() {
        for (kind, figure) in Figure::ALL.iter().zip(loaded()) {
            let bones = kind.skeleton().pose(Affine3A::IDENTITY, 0.0, &[]).len();
            let budgets = match kind {
                Figure::Foreman => [75_000, 30_000, 15_000],
                Figure::Rifleman => [20_000, 8_000, 3_000],
                Figure::Landship | Figure::Airship => [80_000, 45_000, 30_000],
            };
            let owned = matches!(kind, Figure::Foreman | Figure::Rifleman);
            assert_eq!(figure.details.len(), budgets.len());
            for (mesh, budget) in figure.details.iter().zip(budgets) {
                let triangles = mesh.indices.len() / 3;
                assert!((1..=budget).contains(&triangles), "{kind:?} has {triangles} triangles");
                assert!(mesh.indices.iter().all(|i| (*i as usize) < mesh.vertices.len()));
                for v in &mesh.vertices {
                    assert!(v.position.iter().all(|c| c.abs() < 10.0), "{kind:?} at {:?}", v.position);
                    assert_eq!(v.weights.iter().map(|w| *w as u32).sum::<u32>(), 255);
                    assert!(v.bones.iter().all(|b| (*b as usize) < bones));
                    let normal = Vec3::from_array([v.normal[0], v.normal[1], v.normal[2]].map(|c| c as f32 / 32767.0));
                    assert!((normal.length() - 1.0).abs() < 1e-2, "{kind:?} normal {normal}");
                }
            }
            for texture in [&figure.color, &figure.normal, &figure.surface] {
                assert_eq!(texture.size, figure.color.size);
                assert_eq!(texture.levels.last().unwrap().len(), 4, "halved down to one texel");
            }
            let painted = figure.color.levels[0].as_chunks::<4>().0.iter().filter(|p| p[3] > 128).count();
            assert!(!owned || painted * 5 > figure.color.levels[0].len() / 4, "{kind:?} shows little of its owner");
        }
    }

    #[test]
    fn a_tank_stands_on_its_tracks() {
        let tank = &loaded()[Figure::Foreman as usize].details[0];
        let low = tank.vertices.iter().map(|v| v.position[1]).fold(f32::MAX, f32::min);
        assert!(low.abs() < 0.05, "its lowest point is at {low} m");
    }

    #[test]
    fn a_tracks_links_follow_one_another() {
        let tank = &loaded()[Figure::Foreman as usize].details[0];
        let links = tank.vertices.iter().map(|v| v.slide.map(half_to_f32)).filter(|s| s[..3] != [0.0; 3]);
        let mut count = 0;
        for [x, y, z, _] in links {
            let far = Vec3::new(x, y, z).length();
            let link = Figure::Foreman.skeleton().link().unwrap();
            // Corners on the outside of a bend go further than those inside it.
            assert!((0.2..2.0).contains(&(far / link)), "{far} m to the next link, {link} m on");
            count += 1;
        }
        assert!(count > 1000, "only {count} corners belong to tracks");
    }

    fn half_to_f32(h: u16) -> f32 {
        let (sign, exponent, rest) = (h >> 15, (h >> 10 & 31) as i32, (h & 1023) as f32 / 1024.0);
        let size = if exponent == 0 { rest * 2f32.powi(-14) } else { (1.0 + rest) * 2f32.powi(exponent - 15) };
        if sign == 1 { -size } else { size }
    }
}
