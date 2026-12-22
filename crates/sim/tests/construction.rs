//! Placing buildings and finding a way round them, on flat ground.

use im_core::{FVec2, Fixed};
use im_ecs::Entity;
use im_sim::ai::PushAi;
use im_sim::{
    BuildingKind, Command, FIELD_REBUILDS_PER_TICK, Order, PlayerId, Refusal, START_FUEL, SimConfig, Terrain, UnitKind,
    World,
};

const CELLS: u32 = 64;
/// Open ground just east of player 0's HQ, clear of doors and deposits.
const SITE: (i32, i32) = (36, 64);

fn world_on(units_per_player: u32, heights: Vec<Fixed>) -> World {
    let cell_size = Fixed::from_int(2);
    let config =
        SimConfig { seed: 5, units_per_player, tanks_per_player: 0, terrain_cells: CELLS, cell_size, bases: true };
    World::with_terrain(&config, Terrain::from_heights(CELLS, cell_size, heights))
}

fn world(units_per_player: u32) -> World {
    world_on(units_per_player, vec![Fixed::ZERO; ((CELLS + 1) * (CELLS + 1)) as usize])
}

fn site() -> FVec2 {
    FVec2::from_ints(SITE.0, SITE.1)
}

fn order(world: &mut World, player: PlayerId, order: Order) {
    world.step(&[Command { player, order }]);
}

fn run(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.step(&[]);
        for e in world.units() {
            let at = world.position(e).unwrap();
            assert!(world.nav().is_walkable(at), "unit {e:?} inside a building at tick {}", world.tick());
        }
    }
}

fn buildings(world: &World, player: PlayerId, kind: BuildingKind) -> Vec<Entity> {
    world.buildings_of(player).into_iter().filter(|b| world.building(*b).unwrap().kind == kind).collect()
}

fn units_of(world: &World, player: PlayerId, kind: UnitKind) -> Vec<Entity> {
    world.units().into_iter().filter(|e| world.owner(*e) == Some(player) && world.kind(*e) == Some(kind)).collect()
}

#[test]
fn a_site_is_paid_for_and_blocks_the_ground_at_once_then_finishes_alone() {
    let mut w = world(0);
    order(&mut w, 0, Order::Build { kind: BuildingKind::Factory, at: site() });
    assert_eq!(w.fuel(0), START_FUEL - BuildingKind::Factory.cost().unwrap());
    let factory = buildings(&w, 0, BuildingKind::Factory)[1];
    assert!(!w.nav().is_walkable(w.building(factory).unwrap().centre));
    let ticks = BuildingKind::Factory.build_ticks();
    run(&mut w, ticks - 2);
    assert!(!w.building(factory).unwrap().is_complete());
    run(&mut w, 1);
    assert!(w.building(factory).unwrap().is_complete());
}

#[test]
fn an_unfinished_factory_takes_no_orders() {
    let mut w = world(0);
    order(&mut w, 0, Order::Build { kind: BuildingKind::Factory, at: site() });
    let factory = buildings(&w, 0, BuildingKind::Factory)[1];
    let produce = Order::Produce { building: factory, kind: UnitKind::Rifleman };
    order(&mut w, 0, produce.clone());
    assert!(w.building(factory).unwrap().queue.is_empty());
    run(&mut w, BuildingKind::Factory.build_ticks());
    order(&mut w, 0, produce);
    assert_eq!(w.building(factory).unwrap().queue[0].kind, UnitKind::Rifleman);
}

#[test]
fn trucks_use_a_new_refinery_only_once_it_is_finished() {
    let mut w = world(0);
    order(&mut w, 0, Order::Build { kind: BuildingKind::Refinery, at: site() });
    let refinery = buildings(&w, 0, BuildingKind::Refinery)[1];
    while !w.building(refinery).unwrap().is_complete() {
        assert_eq!(w.building(refinery).unwrap().crude, 0, "delivered to a building site");
        run(&mut w, 1);
    }
    let mut delivered = false;
    for _ in 0..120 * 20 {
        run(&mut w, 1);
        delivered |= w.building(refinery).unwrap().crude > 0;
    }
    assert!(delivered, "nobody delivered to the finished refinery");
}

#[test]
fn placement_is_refused_for_each_reason() {
    let mut w = world(1);
    let refinery = BuildingKind::Refinery;
    assert!(w.can_place(0, refinery, site()).is_ok());
    assert_eq!(w.can_place(0, BuildingKind::Hq, site()), Err(Refusal::NotBuildable));
    let hq = w.building(buildings(&w, 0, BuildingKind::Hq)[0]).unwrap().clone();
    assert_eq!(w.can_place(0, refinery, hq.centre), Err(Refusal::Blocked));
    assert_eq!(w.can_place(0, refinery, FVec2::from_ints(0, 64)), Err(Refusal::Blocked), "over the map edge");
    assert_eq!(w.can_place(0, refinery, FVec2::from_ints(64, 64)), Err(Refusal::TooFar));
    assert_eq!(w.can_place(1, refinery, site()), Err(Refusal::TooFar), "near the enemy's base, not your own");
    assert_eq!(w.can_place(0, refinery, hq.rally), Err(Refusal::Occupied), "on a rally point");
    let deposit = w.deposits()[0].1.at;
    assert_eq!(w.can_place(0, refinery, deposit), Err(Refusal::Occupied), "on a deposit");
    let rifleman = units_of(&w, 0, UnitKind::Rifleman)[0];
    order(&mut w, 0, Order::MoveTo { units: vec![rifleman], target: site() });
    run(&mut w, 10 * 20);
    assert_eq!(w.can_place(0, refinery, site()), Err(Refusal::Occupied), "on a unit");
}

#[test]
fn a_refused_order_changes_nothing() {
    let mut w = world(0);
    order(&mut w, 0, Order::Build { kind: BuildingKind::Refinery, at: site() });
    let fuel = w.fuel(0);
    assert!(fuel < BuildingKind::Factory.cost().unwrap());
    let next_to_it = FVec2::from_ints(SITE.0, SITE.1 + 14);
    assert_eq!(w.can_place(0, BuildingKind::Factory, next_to_it), Err(Refusal::NotEnoughFuel));
    order(&mut w, 0, Order::Build { kind: BuildingKind::Factory, at: next_to_it });
    assert_eq!((w.fuel(0), w.buildings_of(0).len()), (fuel, 4));
}

#[test]
fn cliffs_cannot_be_built_on() {
    // A ten-metre step along x = 36, through the middle of the site.
    let side = CELLS + 1;
    let step = |k: u32| if k % side >= 18 { Fixed::from_int(10) } else { Fixed::ZERO };
    let w = world_on(0, (0..side * side).map(step).collect());
    assert_eq!(w.can_place(0, BuildingKind::Refinery, site()), Err(Refusal::Blocked));
}

#[test]
fn a_unit_already_walking_goes_round_a_new_building() {
    let mut w = world(1);
    let rifleman = units_of(&w, 0, UnitKind::Rifleman)[0];
    order(&mut w, 0, Order::MoveTo { units: vec![rifleman], target: FVec2::from_ints(26, 64) });
    run(&mut w, 5 * 20);
    let target = FVec2::from_ints(60, 64);
    order(&mut w, 0, Order::MoveTo { units: vec![rifleman], target });
    order(&mut w, 0, Order::Build { kind: BuildingKind::Refinery, at: FVec2::from_ints(40, 64) });
    assert_eq!(buildings(&w, 0, BuildingKind::Refinery).len(), 2, "the site was refused");
    run(&mut w, 20 * 20);
    let at = w.position(rifleman).unwrap();
    assert!((at - target).length() < Fixed::from_int(3), "stuck at {at:?}");
}

#[test]
fn stale_fields_drain_long_before_the_site_is_finished() {
    let mut w = world(0);
    let before = w.field_count();
    order(&mut w, 0, Order::Build { kind: BuildingKind::Refinery, at: site() });
    let mut left = w.stale_field_ids().count();
    // Every old field, and the site's own two.
    assert!(left >= before + 2 - FIELD_REBUILDS_PER_TICK, "{left} left of {before} and two new");
    while left > 0 {
        w.step(&[]);
        let now = w.stale_field_ids().count();
        assert_eq!(now, left.saturating_sub(FIELD_REBUILDS_PER_TICK));
        left = now;
    }
    let refinery = buildings(&w, 0, BuildingKind::Refinery)[1];
    assert!(w.building(refinery).unwrap().built < BuildingKind::Refinery.build_ticks() / 4);
}

#[test]
fn the_ai_expands_its_base() {
    let mut w = world(8);
    let ai = PushAi::new(1);
    for _ in 0..4 * 60 * 20 {
        let commands = ai.think(&w);
        w.step(&commands);
    }
    let refineries = buildings(&w, 1, BuildingKind::Refinery);
    assert_eq!(refineries.len(), 2);
    assert!(refineries.iter().all(|b| w.building(*b).unwrap().is_complete()));
}

#[test]
fn a_building_cannot_close_a_gap() {
    // A cliff wall along x = 36 with a ten-metre gap at y = 59 to 69.
    let side = CELLS + 1;
    let wall = |k: u32| {
        let (x, y) = (k % side, k / side);
        let gap = (30..=34).contains(&y);
        if x == 18 && !gap { Fixed::from_int(20) } else { Fixed::ZERO }
    };
    let w = world_on(0, (0..side * side).map(wall).collect());
    assert_eq!(w.can_place(0, BuildingKind::Refinery, FVec2::from_ints(36, 64)), Err(Refusal::ClosesGap));
    // Up against a cliff is fine: there is still a way round.
    assert!(w.can_place(0, BuildingKind::Refinery, FVec2::from_ints(30, 54)).is_ok());
}
