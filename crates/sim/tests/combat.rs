//! Targeting, shooting and dying, run through the whole simulation.

use im_core::{FVec2, Fixed};
use im_ecs::Entity;
use im_sim::ai::{FIRST_PUSH_TICK, PushAi, THINK_INTERVAL};
use im_sim::{COOLDOWN, Command, DAMAGE, MAX_HEALTH, Order, PlayerId, SimConfig, Stance, Terrain, World};

const CELLS: u32 = 32;

/// A flat 64 m map. Player 0 spawns around x = 12.8 m, player 1 around x = 51.2 m, both at y = 32 m.
fn world(units_per_player: u32) -> World {
    let config = SimConfig {
        seed: 3,
        units_per_player,
        tanks_per_player: 0,
        terrain_cells: CELLS,
        cell_size: Fixed::from_int(2),
        bases: false,
    };
    let side = CELLS + 1;
    World::with_terrain(
        &config,
        Terrain::from_heights(CELLS, Fixed::from_int(2), vec![Fixed::ZERO; (side * side) as usize]),
    )
}

fn units_of(world: &World, player: PlayerId) -> Vec<Entity> {
    world.units().into_iter().filter(|e| world.owner(*e) == Some(player)).collect()
}

fn order(world: &mut World, player: PlayerId, order: Order) {
    world.step(&[Command { player, order }]);
}

fn run(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.step(&[]);
    }
}

/// Walks `unit` to `to` and waits until it has stopped.
fn walk(world: &mut World, unit: Entity, to: FVec2) {
    order(world, world.owner(unit).unwrap(), Order::MoveTo { units: vec![unit], target: to });
    for _ in 0..2_000 {
        if !world.mover(unit).unwrap().moving {
            return;
        }
        world.step(&[]);
    }
    panic!("{unit:?} never reached {to:?}");
}

#[test]
fn units_out_of_range_leave_each_other_alone() {
    let mut w = world(1);
    run(&mut w, 200);
    for e in w.units() {
        assert_eq!(w.soldier(e).unwrap().health, MAX_HEALTH);
    }
}

#[test]
fn units_in_range_trade_fire_until_one_dies() {
    let mut w = world(1);
    let mine = units_of(&w, 0)[0];
    let theirs = units_of(&w, 1)[0];
    let near = w.position(theirs).unwrap() - FVec2::from_ints(8, 0);
    walk(&mut w, mine, near);
    let shots_to_kill = (MAX_HEALTH / DAMAGE) as u32;
    // Both fire once a cooldown; the first to start firing wins.
    run(&mut w, (shots_to_kill + 1) * COOLDOWN as u32);
    let left: Vec<Entity> = w.units();
    assert_eq!(left.len(), 1, "one of the two should be dead");
    let survivor = w.soldier(left[0]).unwrap();
    assert!(survivor.health < MAX_HEALTH, "the survivor was shot too");
    assert!(survivor.target.is_none(), "its target is gone");
    assert_eq!(w.winner(), w.owner(left[0]));
    assert!(!w.is_alive(if left[0] == mine { theirs } else { mine }));
}

#[test]
fn an_attack_order_chases_the_target_down() {
    let mut w = world(1);
    let mine = units_of(&w, 0)[0];
    let theirs = units_of(&w, 1)[0];
    order(&mut w, 0, Order::Attack { units: vec![mine], target: theirs });
    run(&mut w, 1);
    assert!(matches!(w.soldier(mine).unwrap().stance, Stance::Chasing(_)));
    run(&mut w, 600);
    assert!(!w.is_alive(theirs) || !w.is_alive(mine), "the fight should be over");
    if w.is_alive(mine) {
        assert_eq!(w.soldier(mine).unwrap().stance, Stance::Free);
        assert!(!w.mover(mine).unwrap().moving);
    }
}

#[test]
fn a_plain_move_walks_past_enemies_without_firing() {
    let mut w = world(1);
    let mine = units_of(&w, 0)[0];
    let theirs = units_of(&w, 1)[0];
    let beyond = w.position(theirs).unwrap() + FVec2::from_ints(6, 10);
    order(&mut w, 0, Order::MoveTo { units: vec![mine], target: beyond });
    for _ in 0..400 {
        w.step(&[]);
        if w.is_alive(mine) {
            assert_eq!(w.soldier(mine).unwrap().target, None, "a plain move never picks a target");
        }
        if !w.is_alive(mine) || !w.mover(mine).unwrap().moving {
            break;
        }
    }
    assert_eq!(w.soldier(theirs).unwrap().health, MAX_HEALTH, "the mover never fired");
    assert!(w.soldier(mine).unwrap().health < MAX_HEALTH, "the idle enemy fired at it as it passed");
}

#[test]
fn attack_move_fights_on_the_way_then_carries_on() {
    let mut w = world(1);
    let mine = units_of(&w, 0)[0];
    let theirs = units_of(&w, 1)[0];
    let beyond = w.position(theirs).unwrap() + FVec2::from_ints(8, 0);
    order(&mut w, 0, Order::AttackMove { units: vec![mine], target: beyond });
    let mut fought = false;
    for _ in 0..1_500 {
        w.step(&[]);
        if !w.is_alive(mine) {
            return; // Lost the duel: fighting was still the right call.
        }
        fought |= w.soldier(mine).unwrap().stance == Stance::Firing;
        if !w.is_alive(theirs) && !w.mover(mine).unwrap().moving {
            break;
        }
    }
    assert!(fought, "it stopped to fight");
    assert!(!w.is_alive(theirs));
    assert!((w.position(mine).unwrap() - beyond).length() < Fixed::ONE, "then reached its destination");
}

#[test]
fn orders_to_attack_your_own_side_are_ignored() {
    let mut w = world(2);
    let army = units_of(&w, 0);
    let before = {
        let mut b = world(2);
        b.step(&[]);
        b.state_hash()
    };
    order(&mut w, 0, Order::Attack { units: vec![army[0]], target: army[1] });
    assert_eq!(w.state_hash(), before);
}

#[test]
fn the_ai_waits_then_sends_its_idle_army_at_the_enemy() {
    let mut w = world(3);
    let ai = PushAi::new(1);
    while w.tick() < FIRST_PUSH_TICK {
        assert!(ai.think(&w).is_empty(), "tick {}", w.tick());
        w.step(&[]);
    }
    let command = ai.think(&w).pop().expect("pushes on time");
    let Order::AttackMove { units, target } = &command.order else { panic!("{command:?}") };
    assert_eq!(command.player, 1);
    assert_eq!(*units, units_of(&w, 1));
    assert!(target.x < Fixed::from_int(20), "aims at the western army: {target:?}");
    w.step(&[command]);
    for _ in 1..THINK_INTERVAL {
        assert!(ai.think(&w).is_empty());
        w.step(&[]);
    }
    assert!(ai.think(&w).is_empty(), "nobody is idle on the next decision");
}

#[test]
fn a_battle_ends_with_one_army_standing() {
    let mut w = world(20);
    let (a, b) = (PushAi::new(0), PushAi::new(1));
    for _ in 0..6_000 {
        let commands: Vec<Command> = [a.think(&w), b.think(&w)].concat();
        w.step(&commands);
        if w.winner().is_some() {
            break;
        }
    }
    let winner = w.winner().expect("someone wins within five minutes");
    assert_eq!(w.army_size(1 - winner), 0);
    assert!(w.army_size(winner) > 0);
}
