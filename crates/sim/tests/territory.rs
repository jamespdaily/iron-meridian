//! Capture points, attacking buildings and winning, on flat ground.

use im_core::{FVec2, Fixed};
use im_ecs::Entity;
use im_sim::ai::PushAi;
use im_sim::{
    BASE_SUPPLY, BuildingKind, CAPTURE_TICKS, COMMAND_INTERVAL, CapturePoint, Command, Order, PlayerId, Refusal,
    START_COMMAND, SUPPLY_PER_POINT, SimConfig, Terrain, UnitKind, World,
};

const CELLS: u32 = 64;

fn world(units_per_player: u32) -> World {
    let cell_size = Fixed::from_int(2);
    let config =
        SimConfig { seed: 5, units_per_player, tanks_per_player: 0, terrain_cells: CELLS, cell_size, bases: true };
    let flat = vec![Fixed::ZERO; ((CELLS + 1) * (CELLS + 1)) as usize];
    World::with_terrain(&config, Terrain::from_heights(CELLS, cell_size, flat))
}

fn order(world: &mut World, player: PlayerId, order: Order) {
    world.step(&[Command { player, order }]);
}

fn run(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.step(&[]);
    }
}

fn units_of(world: &World, player: PlayerId, kind: UnitKind) -> Vec<Entity> {
    world.units().into_iter().filter(|e| world.owner(*e) == Some(player) && world.kind(*e) == Some(kind)).collect()
}

fn building(world: &World, player: PlayerId, kind: BuildingKind) -> Entity {
    world.buildings_of(player).into_iter().find(|b| world.building(*b).unwrap().kind == kind).unwrap()
}

/// The point nearest (x, y).
fn point(world: &World, x: i32, y: i32) -> CapturePoint {
    let at = FVec2::from_ints(x, y);
    world.points().into_iter().map(|(_, p)| p).min_by_key(|p| (p.at - at).length_squared()).unwrap()
}

/// Walks `units` onto the point nearest (x, y), ignoring enemies.
fn walk_onto(world: &mut World, player: PlayerId, units: Vec<Entity>, x: i32, y: i32) {
    let target = point(world, x, y).at;
    order(world, player, Order::MoveTo { units: units.clone(), target });
    for _ in 0..60 * 20 {
        world.step(&[]);
        if units.iter().all(|e| !world.mover(*e).unwrap().moving) {
            return;
        }
    }
    panic!("never got there");
}

#[test]
fn points_mirror_between_the_bases_and_start_neutral() {
    let w = world(0);
    let points: Vec<CapturePoint> = w.points().into_iter().map(|(_, p)| p).collect();
    assert_eq!(points.len(), 5);
    let size = w.terrain().size();
    for p in &points {
        assert_eq!(p.owner(), None);
        let mirrored = FVec2::new(size - p.at.x, p.at.y);
        assert!(points.iter().any(|q| (q.at - mirrored).length() < Fixed::HALF), "{:?} has no mirror", p.at);
    }
}

#[test]
fn a_fighter_takes_a_point_by_standing_on_it_and_keeps_it_after_leaving() {
    let mut w = world(1);
    let rifleman = units_of(&w, 0, UnitKind::Rifleman);
    walk_onto(&mut w, 0, rifleman.clone(), 38, 32);
    run(&mut w, CAPTURE_TICKS);
    assert_eq!(point(&w, 38, 32).owner(), Some(0));
    assert_eq!(w.supply_cap(0), BASE_SUPPLY + SUPPLY_PER_POINT);
    assert_eq!(w.supply_cap(1), BASE_SUPPLY);
    walk_onto(&mut w, 0, rifleman, 38, 96);
    assert_eq!(point(&w, 38, 32).owner(), Some(0));
}

#[test]
fn held_points_pay_command_points() {
    let mut w = world(1);
    let rifleman = units_of(&w, 0, UnitKind::Rifleman);
    walk_onto(&mut w, 0, rifleman, 38, 32);
    run(&mut w, CAPTURE_TICKS);
    let before = w.command_points(0);
    run(&mut w, 10 * COMMAND_INTERVAL as u32);
    assert_eq!(w.command_points(0), before + 10);
    assert_eq!(w.command_points(1), START_COMMAND, "nothing for nothing");
}

#[test]
fn a_part_capture_fades_when_its_taker_leaves() {
    let mut w = world(1);
    let rifleman = units_of(&w, 0, UnitKind::Rifleman);
    walk_onto(&mut w, 0, rifleman.clone(), 38, 32);
    let grip = point(&w, 38, 32).grip;
    assert!(0 < grip && grip < CAPTURE_TICKS, "{grip}");
    walk_onto(&mut w, 0, rifleman, 38, 96);
    run(&mut w, CAPTURE_TICKS);
    assert_eq!((point(&w, 38, 32).side, point(&w, 38, 32).grip), (None, 0));
}

#[test]
fn trucks_take_nothing() {
    let mut w = world(0);
    let truck = units_of(&w, 0, UnitKind::Truck)[0];
    let target = point(&w, 64, 64).at;
    order(&mut w, 0, Order::MoveTo { units: vec![truck], target });
    run(&mut w, 10 * 20);
    assert_eq!(point(&w, 64, 64).side, None);
}

#[test]
fn taking_an_enemy_point_goes_through_neutral() {
    let mut w = world(1);
    let (mine, theirs) = (units_of(&w, 0, UnitKind::Rifleman), units_of(&w, 1, UnitKind::Rifleman));
    walk_onto(&mut w, 0, mine.clone(), 38, 32);
    run(&mut w, CAPTURE_TICKS);
    // Far enough away that the two never meet.
    walk_onto(&mut w, 0, mine, 38, 96);
    walk_onto(&mut w, 1, theirs, 38, 32);
    let mut neutral = false;
    for _ in 0..3 * CAPTURE_TICKS {
        w.step(&[]);
        neutral |= point(&w, 38, 32).owner().is_none();
    }
    assert!(neutral);
    assert_eq!(point(&w, 38, 32).owner(), Some(1));
    assert_eq!((w.supply_cap(0), w.supply_cap(1)), (BASE_SUPPLY + SUPPLY_PER_POINT, BASE_SUPPLY + SUPPLY_PER_POINT));
}

#[test]
fn tanks_cost_command_points_and_cancelling_returns_them() {
    let mut w = world(0);
    let factory = building(&w, 0, BuildingKind::Factory);
    let price = UnitKind::Tank.stats().command;
    order(&mut w, 0, Order::Produce { building: factory, kind: UnitKind::Tank });
    assert_eq!(w.command_points(0), START_COMMAND - price);
    order(&mut w, 0, Order::CancelProduction { building: factory, number: None });
    assert_eq!(w.command_points(0), START_COMMAND);
    // Spend them all, wait for fuel, and find there is no third tank.
    for _ in 0..START_COMMAND / price {
        order(&mut w, 0, Order::Produce { building: factory, kind: UnitKind::Tank });
    }
    run(&mut w, 120 * 20);
    assert!(w.fuel(0) >= UnitKind::Tank.stats().cost);
    let queued = w.building(factory).unwrap().queue.len();
    order(&mut w, 0, Order::Produce { building: factory, kind: UnitKind::Tank });
    assert_eq!(w.building(factory).unwrap().queue.len(), queued, "no Command Points left");
}

#[test]
fn a_capture_point_cannot_be_built_on() {
    let w = world(0);
    let at = point(&w, 38, 32).at;
    assert_eq!(w.can_place(0, BuildingKind::Refinery, at), Err(Refusal::Occupied));
}

#[test]
fn a_destroyed_building_opens_its_ground_and_trucks_carry_on() {
    let mut w = world(12);
    let refinery = building(&w, 1, BuildingKind::Refinery);
    let centre = w.building(refinery).unwrap().centre;
    let army = units_of(&w, 0, UnitKind::Rifleman);
    // Clear the defenders' way out of the test: they are only here to match numbers.
    let units = units_of(&w, 1, UnitKind::Rifleman);
    order(&mut w, 1, Order::MoveTo { units, target: FVec2::from_ints(110, 120) });
    order(&mut w, 0, Order::Attack { units: army, target: refinery });
    for _ in 0..180 * 20 {
        w.step(&[]);
        if w.building(refinery).is_none() {
            break;
        }
    }
    assert!(w.building(refinery).is_none(), "still standing");
    assert!(!w.is_alive(refinery));
    assert!(w.nav().is_walkable(centre), "the ground is open again");
    assert_eq!(w.winner(), None, "only the headquarters decides the match");
    let stale = w.stale_field_ids().count() as u32;
    run(&mut w, stale);
    let crude = |w: &World| w.building(building(w, 1, BuildingKind::Hq)).unwrap().crude;
    let trucks = units_of(&w, 1, UnitKind::Truck);
    let mut delivered = trucks.is_empty();
    for _ in 0..90 * 20 {
        let before = crude(&w);
        w.step(&[]);
        delivered |= crude(&w) > before;
    }
    assert!(delivered, "the surviving trucks use the headquarters");
}

#[test]
fn a_building_only_draws_fire_when_no_enemy_unit_does() {
    let mut w = world(1);
    let rifleman = units_of(&w, 0, UnitKind::Rifleman)[0];
    let factory = building(&w, 1, BuildingKind::Factory);
    let door = w.building(factory).unwrap().dock;
    let range = UnitKind::Rifleman.stats().range;
    // Send the defender away; trucks still come and go.
    let units = units_of(&w, 1, UnitKind::Rifleman);
    order(&mut w, 1, Order::MoveTo { units, target: FVec2::from_ints(64, 10) });
    order(&mut w, 0, Order::AttackMove { units: vec![rifleman], target: door });
    let (mut at_buildings, mut at_units) = (0, 0);
    for _ in 0..90 * 20 {
        // Targets are picked from where everyone stood when the tick began.
        let Some(at) = w.position(rifleman) else { break };
        let in_range = w
            .units()
            .iter()
            .filter(|e| w.owner(**e) == Some(1))
            .any(|e| (w.position(*e).unwrap() - at).length_squared() <= range * range);
        w.step(&[]);
        match w.soldier(rifleman).and_then(|s| s.target) {
            Some(t) if w.building(t).is_some() => {
                assert!(!in_range, "shot at a wall with an enemy in range at tick {}", w.tick());
                at_buildings += 1;
            }
            Some(_) => at_units += 1,
            None => {}
        }
    }
    assert!(at_buildings > 0 && at_units > 0, "{at_buildings} ticks on buildings, {at_units} on units");
}

#[test]
fn a_site_starts_weak_and_gains_health_as_it_rises() {
    let mut w = world(0);
    order(&mut w, 0, Order::Build { kind: BuildingKind::Refinery, at: FVec2::from_ints(36, 64) });
    let site = *w.buildings_of(0).last().unwrap();
    let full = BuildingKind::Refinery.health();
    assert!(w.building(site).unwrap().health < full / 5);
    run(&mut w, BuildingKind::Refinery.build_ticks());
    assert_eq!(w.building(site).unwrap().health, full);
}

#[test]
fn losing_the_headquarters_loses_the_match_whatever_is_left() {
    let mut w = world(20);
    let hq = building(&w, 1, BuildingKind::Hq);
    let units = units_of(&w, 1, UnitKind::Rifleman);
    order(&mut w, 1, Order::MoveTo { units, target: FVec2::from_ints(110, 10) });
    let units = units_of(&w, 0, UnitKind::Rifleman);
    order(&mut w, 0, Order::Attack { units, target: hq });
    for _ in 0..180 * 20 {
        assert!(!w.is_over() || w.hq(1).is_none());
        w.step(&[]);
        if w.is_over() {
            break;
        }
    }
    assert_eq!(w.winner(), Some(0));
    assert!(w.army_size(1) > 0 && !w.buildings_of(1).is_empty(), "the loser had plenty left");
}

#[test]
fn losing_every_unit_does_not_lose_the_match() {
    let mut w = world(10);
    for t in 0..240 * 20 {
        let theirs: Vec<Entity> = w.units().into_iter().filter(|e| w.owner(*e) == Some(1)).collect();
        let Some(&prey) = theirs.first() else { break };
        let mut commands = Vec::new();
        // Player 1's units never stop walking, so they never shoot back.
        if t % 20 == 0 {
            let target = FVec2::from_ints(100, if t % 40 == 0 { 54 } else { 74 });
            commands.push(Command { player: 1, order: Order::MoveTo { units: theirs, target } });
        }
        let hunters = units_of(&w, 0, UnitKind::Rifleman);
        if w.soldier(hunters[0]).unwrap().target != Some(prey) {
            commands.push(Command { player: 0, order: Order::Attack { units: hunters, target: prey } });
        }
        w.step(&commands);
    }
    assert_eq!(w.army_size(1), 0, "someone survived");
    assert_eq!((w.winner(), w.is_over()), (None, false));
}

#[test]
fn the_ai_takes_ground_then_the_enemy_headquarters() {
    let mut w = world(8);
    let ai = PushAi::new(1);
    let mut held = 0;
    for _ in 0..15 * 60 * 20 {
        let commands = ai.think(&w);
        w.step(&commands);
        held = held.max(w.points().iter().filter(|(_, p)| p.owner() == Some(1)).count());
        if w.is_over() {
            break;
        }
    }
    assert!(held >= 3, "held {held} points at most");
    assert_eq!(w.winner(), Some(1), "beat a player who does nothing");
}

#[test]
fn every_match_starts_with_the_whole_map_connected() {
    // Seeds whose first terrain cuts something off, and one that is fine.
    for seed in [23, 27, 117, 1] {
        assert!(World::new(&SimConfig { seed, ..SimConfig::skirmish() }).is_connected(), "seed {seed}");
    }
}

#[test]
fn attack_moving_units_ignore_enemies_up_a_cliff() {
    // A plateau in the middle of the map, too steep to climb.
    let cell_size = Fixed::from_int(2);
    let config =
        SimConfig { seed: 5, units_per_player: 1, tanks_per_player: 0, terrain_cells: CELLS, cell_size, bases: false };
    let side = CELLS + 1;
    let height = |k: u32| {
        let (x, y) = (k % side, k / side);
        if (26..=38).contains(&x) && (20..=44).contains(&y) { Fixed::from_int(12) } else { Fixed::ZERO }
    };
    let terrain = Terrain::from_heights(CELLS, cell_size, (0..side * side).map(height).collect());
    let mut w = World::with_terrain(&config, terrain);
    let (mine, theirs) = (units_of(&w, 0, UnitKind::Rifleman), units_of(&w, 1, UnitKind::Rifleman));
    let start = w.position(mine[0]).unwrap();
    let apart = |w: &World| (w.position(mine[0]).unwrap() - w.position(theirs[0]).unwrap()).length();
    // Player 1 waits against the far wall; player 0 comes up to the near one.
    order(&mut w, 1, Order::MoveTo { units: theirs.clone(), target: FVec2::from_ints(82, 64) });
    run(&mut w, 20 * 20);
    let target = FVec2::from_ints(60, 20);
    assert!(apart(&w) > Fixed::from_int(20));
    order(&mut w, 0, Order::AttackMove { units: mine.clone(), target });
    run(&mut w, 60 * 20);
    let at = w.position(mine[0]).unwrap();
    assert!((at - target).length() < Fixed::from_int(3), "stuck at {at:?}, started at {start:?}");
}
