//! The simulation must give identical results for identical inputs: lockstep
//! multiplayer and replays depend on it.

use im_core::{FVec2, Fixed};
use im_sim::{Command, CommandSchedule, MoveMode, SimConfig, World};

fn config(seed: u64) -> SimConfig {
    SimConfig { seed, unit_count: 300, terrain_cells: 64, cell_size: Fixed::from_int(2) }
}

/// A fixed script of orders, applied at fixed ticks.
fn scripted_schedule(world: &World) -> CommandSchedule {
    let units = world.units();
    let mut s = CommandSchedule::new();
    s.schedule(20, Command::MoveTo { units: units[..50].to_vec(), target: FVec2::from_ints(30, 40) });
    s.schedule(20, Command::MoveTo { units: units[50..60].to_vec(), target: FVec2::from_ints(100, 10) });
    s.schedule(90, Command::Wander { units: units[..25].to_vec() });
    s
}

fn run(seed: u64, ticks: u64) -> Vec<u64> {
    let mut world = World::new(&config(seed));
    let mut schedule = scripted_schedule(&world);
    (0..ticks)
        .map(|_| {
            let due = schedule.take(world.tick());
            world.step(&due);
            world.state_hash()
        })
        .collect()
}

#[test]
fn same_inputs_give_the_same_hash_every_tick() {
    assert_eq!(run(7, 300), run(7, 300));
}

#[test]
fn a_different_seed_gives_a_different_world() {
    assert_ne!(run(7, 1), run(8, 1));
}

#[test]
fn a_different_command_changes_the_hash() {
    let mut a = World::new(&config(7));
    let mut b = World::new(&config(7));
    let unit = a.units()[0];
    a.step(&[Command::MoveTo { units: vec![unit], target: FVec2::from_ints(10, 10) }]);
    b.step(&[Command::MoveTo { units: vec![unit], target: FVec2::from_ints(10, 11) }]);
    assert_ne!(a.state_hash(), b.state_hash());
}

/// Pins the exact simulation result so that CI on every platform must agree
/// with it, which catches platform-dependent arithmetic. Any intended change to
/// the simulation's rules changes this value: update it in the same commit and
/// say why.
#[test]
fn golden_hash_is_identical_on_every_platform() {
    let hashes = run(42, 240);
    assert_eq!(*hashes.last().unwrap(), GOLDEN_HASH_SEED_42_TICK_240, "got {:#018x}", hashes.last().unwrap());
}
const GOLDEN_HASH_SEED_42_TICK_240: u64 = 0xf640_6125_59fa_b4c4;

#[test]
fn ordered_units_arrive_and_hold_in_formation() {
    let mut world = World::new(&config(3));
    let squad: Vec<_> = world.units()[..9].to_vec();
    let target = FVec2::from_ints(60, 60);
    world.step(&[Command::MoveTo { units: squad.clone(), target }]);
    // The map is 128 m across and the slowest unit moves 3 m/s: 60 s is plenty.
    for _ in 0..60 * im_sim::TICK_RATE {
        world.step(&[]);
    }
    for e in &squad {
        let pos = world.position(*e).unwrap();
        assert_eq!(world.mover(*e).unwrap().mode, MoveMode::Hold);
        assert_eq!(pos, world.mover(*e).unwrap().target, "unit arrived exactly");
        assert!((pos - target).length() <= Fixed::from_int(3), "unit is in the formation around the target");
    }
}

#[test]
fn orders_to_unknown_units_are_ignored() {
    let mut a = World::new(&config(4));
    let mut b = World::new(&config(4));
    let ghost = im_ecs::Entity::from_parts(9_999, 0);
    a.step(&[Command::MoveTo { units: vec![ghost], target: FVec2::from_ints(5, 5) }]);
    b.step(&[]);
    assert_eq!(a.state_hash(), b.state_hash());
}

#[test]
fn units_never_leave_the_map() {
    let mut world = World::new(&config(11));
    let units = world.units();
    world.step(&[Command::MoveTo { units: units[..20].to_vec(), target: FVec2::from_ints(-500, 9_000) }]);
    let size = world.terrain().size();
    for _ in 0..2_000 {
        world.step(&[]);
        for e in &units {
            let p = world.position(*e).unwrap();
            assert!(p.x >= Fixed::ZERO && p.x <= size && p.y >= Fixed::ZERO && p.y <= size, "{p:?}");
        }
    }
}

#[test]
fn snapshot_lists_every_unit_standing_on_the_terrain() {
    let world = World::new(&config(5));
    let mut snap = im_sim::Snapshot::default();
    world.snapshot(&mut snap);
    assert_eq!(snap.units.len(), 300);
    assert!(snap.units.windows(2).all(|w| w[0].entity.index() < w[1].entity.index()));
    let u = snap.units[0];
    let ground = world.terrain().height_at(world.position(u.entity).unwrap()).to_f32();
    assert!((u.position[1] - (ground + u.size / 2.0)).abs() < 1e-4);
}
