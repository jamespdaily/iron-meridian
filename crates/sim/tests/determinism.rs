//! The simulation must give identical results for identical inputs: lockstep
//! multiplayer and replays depend on it.

use im_core::{FVec2, Fixed};
use im_ecs::Entity;
use im_sim::ai::PushAi;
use im_sim::{Command, CommandSchedule, Order, PlayerId, SimConfig, Snapshot, UnitKind, World};

fn config(seed: u64) -> SimConfig {
    SimConfig {
        seed,
        units_per_player: 150,
        tanks_per_player: 0,
        terrain_cells: 64,
        cell_size: Fixed::from_int(2),
        bases: false,
    }
}

fn units_of(world: &World, player: PlayerId) -> Vec<Entity> {
    world.units().into_iter().filter(|e| world.owner(*e) == Some(player)).collect()
}

fn order(player: PlayerId, order: Order) -> Command {
    Command { player, order }
}

/// A fixed script of orders from both players, applied at fixed ticks.
fn scripted_schedule(world: &World) -> CommandSchedule {
    let (west, east) = (units_of(world, 0), units_of(world, 1));
    let mut s = CommandSchedule::new();
    s.schedule(20, order(0, Order::MoveTo { units: west[..50].to_vec(), target: FVec2::from_ints(60, 40) }));
    s.schedule(20, order(1, Order::MoveTo { units: east[..30].to_vec(), target: FVec2::from_ints(40, 90) }));
    s.schedule(90, order(0, Order::Stop { units: west[..25].to_vec() }));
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
    let army = units_of(&a, 0);
    // Spots the army stands on, so neither order is redirected to the same reachable place.
    let (here, there) = (a.position(army[1]).unwrap(), a.position(army[2]).unwrap());
    a.step(&[order(0, Order::MoveTo { units: vec![army[0]], target: here })]);
    b.step(&[order(0, Order::MoveTo { units: vec![army[0]], target: there })]);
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
const GOLDEN_HASH_SEED_42_TICK_240: u64 = 0xf41a_2589_5372_1658;

/// The same, for a fight: two AI armies of 40 meet on a small map, so the
/// hash covers targeting, shooting and deaths.
#[test]
fn golden_battle_hash_is_identical_on_every_platform() {
    let mut world = World::new(&SimConfig {
        seed: 9,
        units_per_player: 40,
        tanks_per_player: 0,
        terrain_cells: 48,
        cell_size: Fixed::from_int(2),
        bases: false,
    });
    let ais = [PushAi::new(0), PushAi::new(1)];
    while world.tick() < 1_500 {
        let commands: Vec<Command> = ais.iter().flat_map(|ai| ai.think(&world)).collect();
        world.step(&commands);
    }
    let dead = 80 - world.units().len();
    assert!(dead > 10, "the armies should have fought by now; {dead} dead");
    assert_eq!(world.state_hash(), GOLDEN_BATTLE_HASH, "got {:#018x}", world.state_hash());
}
const GOLDEN_BATTLE_HASH: u64 = 0x38c0_d232_d2fb_76e5;

/// The same, for a whole economy: two AIs with bases haul, refine, build and
/// fight for three minutes.
#[test]
fn golden_skirmish_hash_is_identical_on_every_platform() {
    let config = SimConfig {
        seed: 4,
        units_per_player: 6,
        tanks_per_player: 0,
        terrain_cells: 96,
        cell_size: Fixed::from_int(2),
        bases: true,
    };
    let mut world = World::new(&config);
    let start = world.units().len();
    let ais = [PushAi::new(0), PushAi::new(1)];
    let mut built = 0;
    while world.tick() < 3 * 60 * 20 {
        let commands: Vec<Command> = ais.iter().flat_map(|ai| ai.think(&world)).collect();
        built += commands.iter().filter(|c| matches!(c.order, Order::Produce { .. })).count();
        world.step(&commands);
    }
    assert!(built > 10, "both sides should have been buying; {built} bought");
    assert_ne!(world.units().len(), start);
    assert_eq!(world.state_hash(), GOLDEN_SKIRMISH_HASH, "got {:#018x}", world.state_hash());
}
const GOLDEN_SKIRMISH_HASH: u64 = 0xa6e0_ea1b_ac8c_fc9f;

#[test]
fn asked_for_tanks_stand_between_their_army_and_the_enemy() {
    let world = World::new(&SimConfig { tanks_per_player: 3, units_per_player: 5, ..config(3) });
    let mut view = Snapshot::default();
    world.snapshot(&mut view);
    let front = |player: u8, kind: UnitKind| -> Vec<f32> {
        view.units.iter().filter(|u| (u.owner, u.kind) == (player, kind)).map(|u| u.position[0]).collect()
    };
    for (player, towards) in [(0, 1.0), (1, -1.0)] {
        let (men, tanks) = (front(player, UnitKind::Rifleman), front(player, UnitKind::Tank));
        assert_eq!((men.len(), tanks.len()), (5, 3));
        assert!(tanks.iter().all(|t| men.iter().all(|m| t * towards > m * towards)), "{tanks:?} behind {men:?}");
    }
}

#[test]
fn armies_start_on_opposite_halves_and_stand_still() {
    let mut world = World::new(&config(3));
    let half = world.terrain().size() * Fixed::HALF;
    assert!(units_of(&world, 0).iter().all(|e| world.position(*e).unwrap().x < half));
    assert!(units_of(&world, 1).iter().all(|e| world.position(*e).unwrap().x > half));
    let before = world.state_hash();
    world.step(&[]);
    let start: Vec<FVec2> = world.units().iter().map(|e| world.position(*e).unwrap()).collect();
    for _ in 0..40 {
        world.step(&[]);
    }
    let after: Vec<FVec2> = world.units().iter().map(|e| world.position(*e).unwrap()).collect();
    assert_eq!(start, after, "no unit moves without orders");
    assert_ne!(before, world.state_hash(), "the tick counter still advances");
}

#[test]
fn ordered_units_arrive_and_hold_in_formation() {
    let mut world = World::new(&config(3));
    let squad: Vec<_> = units_of(&world, 0)[..9].to_vec();
    let target = FVec2::from_ints(60, 60);
    world.step(&[order(0, Order::MoveTo { units: squad.clone(), target })]);
    // The map is 128 m across and the slowest unit moves 3 m/s: 60 s is plenty.
    for _ in 0..60 * im_sim::TICK_RATE {
        world.step(&[]);
    }
    for e in &squad {
        let pos = world.position(*e).unwrap();
        let mover = world.mover(*e).unwrap();
        assert!(!mover.moving);
        // Squad mates still arriving can shoulder a unit off its slot, by less than the separation distance.
        assert!(
            (pos - mover.target).length() < Fixed::from_ratio(7, 5),
            "{pos:?} is far from its slot {:?}",
            mover.target
        );
        assert!((pos - target).length() <= Fixed::from_int(4), "unit is in the formation around the target");
        for other in squad.iter().filter(|o| *o != e) {
            assert!((world.position(*other).unwrap() - pos).length() > Fixed::ONE, "squad mates are not stacked");
        }
    }
}

#[test]
fn orders_for_another_players_units_are_ignored() {
    let mut a = World::new(&config(4));
    let mut b = World::new(&config(4));
    let enemy = units_of(&a, 1)[..5].to_vec();
    a.step(&[order(0, Order::MoveTo { units: enemy, target: FVec2::from_ints(5, 5) })]);
    b.step(&[]);
    assert_eq!(a.state_hash(), b.state_hash());
}

#[test]
fn orders_to_unknown_units_are_ignored() {
    let mut a = World::new(&config(4));
    let mut b = World::new(&config(4));
    let ghost = Entity::from_parts(9_999, 0);
    a.step(&[order(0, Order::MoveTo { units: vec![ghost], target: FVec2::from_ints(5, 5) })]);
    b.step(&[]);
    assert_eq!(a.state_hash(), b.state_hash());
}

#[test]
fn stop_halts_units_where_they_stand() {
    let mut world = World::new(&config(5));
    let squad = units_of(&world, 0)[..4].to_vec();
    world.step(&[order(0, Order::MoveTo { units: squad.clone(), target: FVec2::from_ints(100, 100) })]);
    for _ in 0..10 {
        world.step(&[]);
    }
    world.step(&[order(0, Order::Stop { units: squad.clone() })]);
    let stopped: Vec<FVec2> = squad.iter().map(|e| world.position(*e).unwrap()).collect();
    for _ in 0..20 {
        world.step(&[]);
    }
    for (e, before) in squad.iter().zip(&stopped) {
        assert!(!world.mover(*e).unwrap().moving);
        // Separation may nudge a unit that stopped too close to another, but no further than that.
        assert!((world.position(*e).unwrap() - *before).length() < Fixed::from_ratio(7, 5));
    }
}

#[test]
fn units_never_leave_the_map() {
    let mut world = World::new(&config(11));
    let units = units_of(&world, 0);
    world.step(&[order(0, Order::MoveTo { units: units[..20].to_vec(), target: FVec2::from_ints(-500, 9_000) })]);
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
fn snapshot_lists_every_unit_with_its_owner_standing_on_the_terrain() {
    let world = World::new(&config(5));
    let mut snap = im_sim::Snapshot::default();
    world.snapshot(&mut snap);
    assert_eq!(snap.units.len(), 300);
    assert!(snap.units.windows(2).all(|w| w[0].entity.index() < w[1].entity.index()));
    let u = snap.units[0];
    assert_eq!(Some(u.owner), world.owner(u.entity));
    let ground = world.terrain().height_at(world.position(u.entity).unwrap()).to_f32();
    assert!((u.position[1] - (ground + u.size / 2.0)).abs() < 1e-4);
}
