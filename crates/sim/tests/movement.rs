//! Pathfinding and crowd behaviour, run through the whole simulation.

use im_core::{FVec2, Fixed};
use im_ecs::Entity;
use im_sim::nav::{FlowField, UNREACHABLE};
use im_sim::{Command, Order, PlayerId, SimConfig, Terrain, World};

const CELLS: u32 = 32;

fn config(units_per_player: u32) -> SimConfig {
    SimConfig {
        seed: 7,
        units_per_player,
        tanks_per_player: 0,
        terrain_cells: CELLS,
        cell_size: Fixed::from_int(2),
        bases: false,
    }
}

/// Flat 64 m terrain with the corners `raise` lifts 10 m up.
fn terrain(raise: impl Fn(u32, u32) -> bool) -> Terrain {
    let side = CELLS + 1;
    let heights =
        (0..side * side).map(|k| if raise(k % side, k / side) { Fixed::from_int(10) } else { Fixed::ZERO }).collect();
    Terrain::from_heights(CELLS, Fixed::from_int(2), heights)
}

fn units_of(world: &World, player: PlayerId) -> Vec<Entity> {
    world.units().into_iter().filter(|e| world.owner(*e) == Some(player)).collect()
}

fn order(world: &mut World, player: PlayerId, order: Order) {
    world.step(&[Command { player, order }]);
}

/// Marches player 1's army into the far south-east corner and waits until it
/// has stopped, so tests of movement don't turn into fights.
fn clear_enemy(world: &mut World) {
    let enemy = units_of(world, 1);
    order(world, 1, Order::MoveTo { units: enemy.clone(), target: FVec2::from_ints(60, 4) });
    while enemy.iter().any(|e| world.mover(*e).unwrap().moving) {
        world.step(&[]);
    }
}

/// Steps `ticks` times, checking after each that no unit stands on a blocked cell.
fn run(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.step(&[]);
        for e in world.units() {
            let p = world.position(e).unwrap();
            assert!(world.nav().is_walkable(p), "{e:?} on a blocked cell at {p:?}, tick {}", world.tick());
        }
    }
}

#[test]
fn a_unit_walks_round_a_wall() {
    // A wall down x = 32 m from the top edge to y = 52 m, open below it.
    let mut world = World::with_terrain(&config(1), terrain(|i, j| i == 16 && j <= 26));
    let unit = units_of(&world, 0)[0];
    let start = world.position(unit).unwrap();
    assert!(start.x < Fixed::from_int(30), "starts west of the wall");
    let target = FVec2::from_ints(48, 20);
    order(&mut world, 0, Order::MoveTo { units: vec![unit], target });
    let mut lowest = Fixed::ZERO;
    for _ in 0..600 {
        run(&mut world, 1);
        lowest = lowest.max(world.position(unit).unwrap().y);
        if !world.mover(unit).unwrap().moving {
            break;
        }
    }
    assert!(!world.mover(unit).unwrap().moving, "never arrived; at {:?}", world.position(unit));
    assert!((world.position(unit).unwrap() - target).length() < Fixed::ONE);
    assert!(lowest > Fixed::from_int(52), "went through the gap below the wall");
    assert_eq!(world.field_count(), 0, "the field is dropped once nobody follows it");
}

#[test]
fn a_unit_sent_onto_a_sealed_plateau_goes_to_the_nearest_reachable_spot() {
    // A ring of cliff, cells 9–10 and 21–22 on each side, around a plateau in the middle.
    let ring =
        |i: u32, j: u32| (10..=22).contains(&i) && (10..=22).contains(&j) && (i.abs_diff(16).max(j.abs_diff(16)) == 6);
    let mut world = World::with_terrain(&config(1), terrain(ring));
    clear_enemy(&mut world);
    let unit = units_of(&world, 0)[0];
    order(&mut world, 0, Order::MoveTo { units: vec![unit], target: FVec2::from_ints(32, 32) });
    run(&mut world, 600);
    assert!(!world.mover(unit).unwrap().moving, "should have arrived");
    // The nearest open cell to the plateau's centre is cell 23 on the east side,
    // 7 cells away (the west side's nearest is 8 away).
    let p = world.position(unit).unwrap();
    assert_eq!(world.nav().cell_at(p), world.nav().cell_at(FVec2::from_ints(47, 33)), "ended at {p:?}");
}

#[test]
fn units_on_the_same_spot_are_pushed_apart() {
    let mut world = World::with_terrain(&config(1), terrain(|_, _| false));
    let mine = units_of(&world, 0)[0];
    let theirs = units_of(&world, 1)[0];
    let target = world.position(theirs).unwrap();
    order(&mut world, 0, Order::MoveTo { units: vec![mine], target });
    run(&mut world, 200);
    let gap = (world.position(mine).unwrap() - world.position(theirs).unwrap()).length();
    assert!(gap > Fixed::from_ratio(6, 5), "units only {gap} m apart");
}

#[test]
fn a_crowd_spreads_out_and_stays_off_cliffs() {
    let mut world = World::new(&SimConfig { units_per_player: 200, ..SimConfig::default() });
    let army = units_of(&world, 0);
    let target = world.position(units_of(&world, 1)[0]).unwrap();
    order(&mut world, 0, Order::MoveTo { units: army.clone(), target });
    run(&mut world, 200);
    // Nearest neighbour distance across the moving army.
    let points: Vec<FVec2> = army.iter().map(|e| world.position(*e).unwrap()).collect();
    let crowded = points
        .iter()
        .enumerate()
        .filter(|(i, p)| points.iter().enumerate().any(|(j, q)| *i != j && (**p - *q).length() < Fixed::HALF))
        .count();
    assert!(crowded * 20 < points.len(), "{crowded} of {} units are stacked within 0.5 m", points.len());
}

#[test]
fn the_default_map_has_cliffs_and_the_armies_can_reach_each_other() {
    let world = World::new(&SimConfig::default());
    let nav = world.nav();
    let blocked = nav.blocked().iter().filter(|b| **b).count() * 100 / nav.len();
    assert!((2..20).contains(&blocked), "{blocked}% of the map is blocked");
    let west = world.position(units_of(&world, 0)[0]).unwrap();
    let east = world.position(units_of(&world, 1)[0]).unwrap();
    let field = FlowField::build(nav, nav.cell_at(east));
    assert_ne!(field.cost(nav.cell_at(west)), UNREACHABLE);
}

#[test]
fn stopping_drops_the_flow_field() {
    let mut world = World::with_terrain(&config(4), terrain(|_, _| false));
    let army = units_of(&world, 0);
    order(&mut world, 0, Order::MoveTo { units: army.clone(), target: FVec2::from_ints(50, 50) });
    assert_eq!(world.field_count(), 1);
    order(&mut world, 0, Order::MoveTo { units: army.clone(), target: FVec2::from_ints(40, 10) });
    assert_eq!(world.field_count(), 1, "a new order replaces the old field");
    order(&mut world, 0, Order::Stop { units: army });
    assert_eq!(world.field_count(), 0);
}

#[test]
fn a_group_marches_at_its_slowest_members_pace() {
    let mut world = World::with_terrain(&config(6), terrain(|_, _| false));
    let squad = units_of(&world, 0);
    let slowest = squad.iter().map(|e| world.mover(*e).unwrap().speed).min().unwrap();
    assert!(squad.iter().any(|e| world.mover(*e).unwrap().speed > slowest), "the squad needs mixed speeds");
    order(&mut world, 0, Order::MoveTo { units: squad.clone(), target: FVec2::from_ints(40, 32) });
    assert!(squad.iter().all(|e| world.mover(*e).unwrap().pace == slowest));
    // A unit ordered alone goes at its own top speed.
    let solo = squad[0];
    order(&mut world, 0, Order::MoveTo { units: vec![solo], target: FVec2::from_ints(20, 20) });
    let m = world.mover(solo).unwrap();
    assert_eq!(m.pace, m.speed);
}

#[test]
fn a_unit_whose_spot_is_taken_stops_close_by() {
    let mut world = World::with_terrain(&config(2), terrain(|_, _| false));
    let [mine, squatter] = units_of(&world, 0)[..] else { panic!() };
    let spot = world.position(squatter).unwrap();
    order(&mut world, 0, Order::MoveTo { units: vec![mine], target: spot });
    run(&mut world, 400);
    assert!(!world.mover(mine).unwrap().moving, "should stop instead of circling forever");
    assert!((world.position(mine).unwrap() - spot).length() < Fixed::from_int(3));
}

#[test]
fn formation_slots_behind_a_cliff_are_pulled_in() {
    // A cliff along y = 40 m east of x = 30 m; the target sits just north of it.
    let mut world = World::with_terrain(&config(16), terrain(|i, j| j == 20 && i >= 15));
    clear_enemy(&mut world);
    let squad = units_of(&world, 0);
    let target = FVec2::from_ints(44, 36);
    order(&mut world, 0, Order::MoveTo { units: squad.clone(), target });
    for e in &squad {
        let slot = world.mover(*e).unwrap().target;
        assert!(world.nav().line_clear(target, slot), "slot {slot:?} can't see the target");
        assert!(slot.y < Fixed::from_int(40), "slot {slot:?} is behind the cliff");
    }
    run(&mut world, 1200);
    let still = squad.iter().filter(|e| world.mover(**e).unwrap().moving).count();
    assert_eq!(still, 0, "{still} units never arrived");
}
