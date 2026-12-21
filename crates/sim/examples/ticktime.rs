//! Times simulation ticks with both full armies marching at each other.
//! cargo run --release -p im-sim --example ticktime
use im_sim::{Command, Order, SimConfig, World};
use std::time::Instant;

fn main() {
    let mut world = World::new(&SimConfig::default());
    let mut commands = Vec::new();
    for player in 0..im_sim::PLAYERS {
        let units: Vec<_> = world.units().into_iter().filter(|e| world.owner(*e) == Some(player)).collect();
        let enemy = world.units().into_iter().find(|e| world.owner(*e) != Some(player)).unwrap();
        let target = world.position(enemy).unwrap();
        commands.push(Command { player, order: Order::MoveTo { units, target } });
    }
    let t = Instant::now();
    world.step(&commands);
    println!("order tick (two flow fields, {} units): {:.2} ms", world.units().len(), t.elapsed().as_secs_f64() * 1e3);
    let (mut total, mut worst) = (0.0f64, 0.0f64);
    let ticks = 600;
    for _ in 0..ticks {
        let t = Instant::now();
        world.step(&[]);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        total += ms;
        worst = worst.max(ms);
    }
    let moving = world.units().iter().filter(|e| world.mover(**e).unwrap().moving).count();
    println!("{ticks} ticks: mean {:.3} ms, worst {:.3} ms; {moving} still moving", total / ticks as f64, worst);
}
