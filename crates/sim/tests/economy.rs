//! Trucks, refining and production, on flat ground with both bases.

use im_core::{FVec2, Fixed};
use im_ecs::Entity;
use im_sim::ai::PushAi;
use im_sim::{
    BASE_SUPPLY, BuildingKind, Command, Job, LOAD_TICKS, Order, PlayerId, QUEUE_LIMIT, START_FUEL, START_TRUCKS,
    SimConfig, Terrain, UnitKind, World,
};

const CELLS: u32 = 64;

fn world(units_per_player: u32) -> World {
    let config = SimConfig {
        seed: 5,
        units_per_player,
        tanks_per_player: 0,
        terrain_cells: CELLS,
        cell_size: Fixed::from_int(2),
        bases: true,
    };
    let side = CELLS + 1;
    World::with_terrain(
        &config,
        Terrain::from_heights(CELLS, Fixed::from_int(2), vec![Fixed::ZERO; (side * side) as usize]),
    )
}

fn order(world: &mut World, player: PlayerId, order: Order) {
    world.step(&[Command { player, order }]);
}

fn run(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.step(&[]);
        for e in world.units() {
            assert!(
                world.nav().is_walkable(world.position(e).unwrap()),
                "unit {e:?} inside a building at tick {}",
                world.tick()
            );
        }
    }
}

fn building(world: &World, player: PlayerId, kind: BuildingKind) -> Entity {
    world.buildings_of(player).into_iter().find(|b| world.building(*b).unwrap().kind == kind).unwrap()
}

fn units_of(world: &World, player: PlayerId, kind: UnitKind) -> Vec<Entity> {
    world.units().into_iter().filter(|e| world.owner(*e) == Some(player) && world.kind(*e) == Some(kind)).collect()
}

fn total_crude(world: &World) -> i32 {
    world.deposits().iter().map(|(_, d)| d.crude).sum()
}

fn queue(w: &World, building: Entity) -> Vec<UnitKind> {
    w.building(building).unwrap().queue.iter().map(|q| q.kind).collect()
}

#[test]
fn each_player_starts_with_a_base_trucks_and_fuel() {
    let w = world(4);
    for player in 0..2 {
        let kinds: Vec<BuildingKind> = w.buildings_of(player).iter().map(|b| w.building(*b).unwrap().kind).collect();
        assert_eq!(kinds, vec![BuildingKind::Hq, BuildingKind::Refinery, BuildingKind::Factory]);
        assert_eq!(units_of(&w, player, UnitKind::Truck).len(), START_TRUCKS as usize);
        assert_eq!(units_of(&w, player, UnitKind::Rifleman).len(), 4);
        assert_eq!(w.fuel(player), START_FUEL);
    }
    assert_eq!(w.deposits().len(), 6);
}

#[test]
fn buildings_block_the_ground_they_stand_on() {
    let w = world(0);
    for b in w.buildings_of(0).into_iter().chain(w.buildings_of(1)) {
        let bld = w.building(b).unwrap();
        assert!(!w.nav().is_walkable(bld.centre), "{:?} centre is open", bld.kind);
        assert!(w.nav().is_walkable(bld.dock), "{:?} dock is blocked", bld.kind);
        assert!(w.nav().is_walkable(bld.rally), "{:?} rally is blocked", bld.kind);
    }
}

#[test]
fn trucks_haul_crude_that_refineries_turn_into_fuel() {
    let mut w = world(0);
    let crude = total_crude(&w);
    run(&mut w, 90 * 20);
    for player in 0..2 {
        assert!(w.fuel(player) > START_FUEL + 100, "player {player} earned only {}", w.fuel(player) - START_FUEL);
    }
    let refined: i32 = (0..2).map(|p| w.fuel(p) - START_FUEL).sum();
    let waiting: i32 = w.buildings_of(0).iter().chain(&w.buildings_of(1)).map(|b| w.building(*b).unwrap().crude).sum();
    let on_board: i32 = w.units().iter().filter_map(|e| w.harvester(*e)).map(|h| h.cargo).sum();
    assert_eq!(crude - total_crude(&w), refined + waiting + on_board, "crude is neither made nor lost");
}

#[test]
fn a_truck_loads_for_a_while_before_leaving() {
    let mut w = world(0);
    let truck = units_of(&w, 0, UnitKind::Truck)[0];
    let mut loading = 0;
    for _ in 0..60 * 20 {
        w.step(&[]);
        if matches!(w.harvester(truck).unwrap().job, Job::Loading(..)) {
            loading += 1;
        } else if loading > 0 {
            break;
        }
    }
    assert_eq!(loading, LOAD_TICKS as u32);
}

#[test]
fn produce_charges_up_front_then_sends_the_unit_to_the_rally_point() {
    let mut w = world(0);
    let factory = building(&w, 0, BuildingKind::Factory);
    let cost = UnitKind::Rifleman.stats().cost;
    order(&mut w, 0, Order::Produce { building: factory, kind: UnitKind::Rifleman });
    assert_eq!(w.fuel(0), START_FUEL - cost);
    assert_eq!(queue(&w, factory), [UnitKind::Rifleman]);
    run(&mut w, UnitKind::Rifleman.stats().build_ticks - 2);
    assert!(units_of(&w, 0, UnitKind::Rifleman).is_empty(), "not built yet");
    run(&mut w, 2);
    let rifleman = units_of(&w, 0, UnitKind::Rifleman);
    assert_eq!(rifleman.len(), 1);
    assert!(w.building(factory).unwrap().queue.is_empty());
    run(&mut w, 10 * 20);
    let rally = w.building(factory).unwrap().rally;
    let at = w.position(rifleman[0]).unwrap();
    assert!((at - rally).length() < Fixed::from_int(3), "rifleman at {at:?}, rally at {rally:?}");
}

#[test]
fn a_new_rally_point_redirects_the_next_unit() {
    let mut w = world(0);
    let factory = building(&w, 0, BuildingKind::Factory);
    let spot = FVec2::from_ints(60, 100);
    order(&mut w, 0, Order::SetRally { building: factory, target: spot });
    assert_eq!(w.building(factory).unwrap().rally, spot);
    order(&mut w, 0, Order::Produce { building: factory, kind: UnitKind::Rifleman });
    run(&mut w, UnitKind::Rifleman.stats().build_ticks + 20 * 20);
    let at = w.position(units_of(&w, 0, UnitKind::Rifleman)[0]).unwrap();
    assert!((at - spot).length() < Fixed::from_int(3), "rifleman at {at:?}");
}

#[test]
fn orders_the_building_cant_fill_or_the_player_cant_pay_for_are_ignored() {
    let mut w = world(0);
    let (hq, factory) = (building(&w, 0, BuildingKind::Hq), building(&w, 0, BuildingKind::Factory));
    order(&mut w, 0, Order::Produce { building: hq, kind: UnitKind::Tank });
    assert!(w.building(hq).unwrap().queue.is_empty(), "the HQ doesn't build tanks");
    let enemy_factory = building(&w, 1, BuildingKind::Factory);
    order(&mut w, 0, Order::Produce { building: enemy_factory, kind: UnitKind::Rifleman });
    assert!(w.building(enemy_factory).unwrap().queue.is_empty(), "not your factory");
    assert_eq!(w.fuel(0), START_FUEL);
    for _ in 0..3 {
        order(&mut w, 0, Order::Produce { building: factory, kind: UnitKind::Tank });
    }
    assert_eq!(w.building(factory).unwrap().queue.len(), 2, "300 fuel buys two tanks");
    assert_eq!(w.fuel(0), 0);
}

#[test]
fn a_queue_holds_at_most_its_limit() {
    let mut w = world(0);
    let factory = building(&w, 0, BuildingKind::Factory);
    for _ in 0..QUEUE_LIMIT + 1 {
        order(&mut w, 0, Order::Produce { building: factory, kind: UnitKind::Rifleman });
    }
    assert_eq!(w.building(factory).unwrap().queue.len(), QUEUE_LIMIT);
    assert_eq!(w.fuel(0), START_FUEL - QUEUE_LIMIT as i32 * UnitKind::Rifleman.stats().cost);
}

#[test]
fn cancelling_refunds_the_last_unit_queued() {
    let mut w = world(0);
    let factory = building(&w, 0, BuildingKind::Factory);
    order(&mut w, 0, Order::Produce { building: factory, kind: UnitKind::Rifleman });
    order(&mut w, 0, Order::Produce { building: factory, kind: UnitKind::Tank });
    order(&mut w, 0, Order::CancelProduction { building: factory, number: None });
    assert_eq!(queue(&w, factory), [UnitKind::Rifleman]);
    assert_eq!(w.fuel(0), START_FUEL - UnitKind::Rifleman.stats().cost);
    assert!(w.building(factory).unwrap().progress > 0, "the unit in progress keeps its progress");
    order(&mut w, 0, Order::CancelProduction { building: factory, number: None });
    assert_eq!((w.fuel(0), w.building(factory).unwrap().progress), (START_FUEL, 0));
}

#[test]
fn any_unit_in_the_queue_can_be_cancelled() {
    use UnitKind::{Rifleman, Tank};
    let mut w = world(0);
    let factory = building(&w, 0, BuildingKind::Factory);
    let cancel = |n| Order::CancelProduction { building: factory, number: Some(n) };
    for kind in [Rifleman, Tank, Rifleman] {
        order(&mut w, 0, Order::Produce { building: factory, kind });
    }
    let spent = |kinds: &[UnitKind]| START_FUEL - kinds.iter().map(|k| k.stats().cost).sum::<i32>();
    order(&mut w, 1, cancel(1));
    assert_eq!(queue(&w, factory).len(), 3, "not theirs to cancel");
    order(&mut w, 0, cancel(1));
    assert_eq!((queue(&w, factory), w.fuel(0)), (vec![Rifleman, Rifleman], spent(&[Rifleman, Rifleman])));
    assert!(w.building(factory).unwrap().progress > 2, "the first carries on");
    order(&mut w, 0, cancel(1));
    assert_eq!(queue(&w, factory).len(), 2, "it is gone, and its number is not used again");
    order(&mut w, 0, cancel(0));
    assert_eq!(queue(&w, factory), [Rifleman]);
    assert!(w.building(factory).unwrap().progress <= 1, "the next one starts from nothing");
}

#[test]
fn a_full_army_holds_finished_units_until_there_is_room() {
    let mut w = world(BASE_SUPPLY - START_TRUCKS);
    assert_eq!(w.supply_used(0), BASE_SUPPLY);
    let factory = building(&w, 0, BuildingKind::Factory);
    order(&mut w, 0, Order::Produce { building: factory, kind: UnitKind::Rifleman });
    let build = UnitKind::Rifleman.stats().build_ticks;
    run(&mut w, build + 20);
    assert_eq!(w.building(factory).unwrap().progress, build, "finished but waiting");
    assert_eq!(w.supply_used(0), BASE_SUPPLY);
    // Losing a unit frees room.
    let truck = units_of(&w, 0, UnitKind::Truck)[0];
    let enemy = units_of(&w, 1, UnitKind::Rifleman);
    order(&mut w, 1, Order::Attack { units: enemy, target: truck });
    for _ in 0..60 * 20 {
        w.step(&[]);
        if w.building(factory).unwrap().queue.is_empty() {
            break;
        }
    }
    assert!(w.building(factory).unwrap().queue.is_empty(), "the rifleman came out once the truck died");
}

#[test]
fn a_truck_moved_by_hand_goes_back_to_work_when_it_stops() {
    let mut w = world(0);
    let truck = units_of(&w, 0, UnitKind::Truck)[0];
    order(&mut w, 0, Order::MoveTo { units: vec![truck], target: FVec2::from_ints(64, 64) });
    assert_eq!(w.harvester(truck).unwrap().job, Job::Manual);
    for _ in 0..60 * 20 {
        w.step(&[]);
        if !w.mover(truck).unwrap().moving {
            break;
        }
    }
    w.step(&[]);
    assert!(matches!(w.harvester(truck).unwrap().job, Job::ToDeposit(_)), "{:?}", w.harvester(truck));
}

#[test]
fn trucks_ignore_attack_orders() {
    let mut w = world(1);
    let truck = units_of(&w, 0, UnitKind::Truck)[0];
    let enemy = units_of(&w, 1, UnitKind::Rifleman)[0];
    order(&mut w, 0, Order::Attack { units: vec![truck], target: enemy });
    assert_eq!(w.soldier(truck).unwrap().target, None);
}

#[test]
fn the_ai_builds_up_from_its_income() {
    let mut w = world(0);
    let ai = PushAi::new(1);
    for _ in 0..3 * 60 * 20 {
        let commands = ai.think(&w);
        w.step(&commands);
    }
    assert!(units_of(&w, 1, UnitKind::Truck).len() > START_TRUCKS as usize, "bought trucks");
    let fighters = units_of(&w, 1, UnitKind::Rifleman).len() + units_of(&w, 1, UnitKind::Tank).len();
    assert!(fighters >= 6, "built an army: {fighters}");
    assert!(units_of(&w, 0, UnitKind::Rifleman).is_empty(), "the idle player built nothing");
}

#[test]
fn trucks_keep_their_own_width_apart_in_formation() {
    let mut w = world(4);
    let trucks = units_of(&w, 0, UnitKind::Truck);
    let target = FVec2::from_ints(64, 100);
    order(&mut w, 0, Order::MoveTo { units: trucks.clone(), target });
    // Each goes back to work as it arrives, so look once all are close by.
    let near = |w: &World| trucks.iter().all(|t| (w.position(*t).unwrap() - target).length() < Fixed::from_int(5));
    while !near(&w) {
        w.step(&[]);
        assert!(w.tick() < 1200, "the trucks never gathered");
    }
    // The push that parts them is gentle, so allow a little squeeze.
    let size = UnitKind::Truck.stats().size * Fixed::from_ratio(9, 10);
    for (i, a) in trucks.iter().enumerate() {
        for b in &trucks[i + 1..] {
            let gap = (w.position(*a).unwrap() - w.position(*b).unwrap()).length();
            assert!(gap >= size, "trucks {gap:?} apart are inside each other");
        }
    }
}
