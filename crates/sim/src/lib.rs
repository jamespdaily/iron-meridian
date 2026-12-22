//! The game simulation.
//!
//! It advances in fixed ticks of [`TICK_RATE`] per second. Its only inputs are
//! the starting [`SimConfig`] and the [`Command`]s applied at each tick, so any
//! two runs given the same inputs reach bit-identical states, which
//! [`World::state_hash`] checks. Lockstep multiplayer and replays rely on that.
//!
//! Rules for code in this crate: no floating point (except output-only
//! conversions in snapshots), no hash-map iteration, no clocks, no threads,
//! and one random generator, owned by the world.

pub mod ai;
mod command;
mod grid;
pub mod nav;
mod terrain;
mod world;

pub use command::{Command, CommandSchedule, Order, PlayerId};
pub use terrain::{TERRACE_STEP, Terrain};
pub use world::{
    ACQUIRE_RANGE, BASE_SUPPLY, BUILD_RADIUS, Building, BuildingKind, BuildingView, CAPTURE_RADIUS, CAPTURE_TICKS,
    CARGO, COMMAND_INTERVAL, COOLDOWN, CapturePoint, DAMAGE, DEPOSIT_CRUDE, Deposit, DepositView,
    FIELD_REBUILDS_PER_TICK, Harvester, Job, LOAD_TICKS, MAX_HEALTH, Mover, PLAYERS, PointView, QUEUE_LIMIT, Queued,
    REACH, Refusal, START_COMMAND, START_FUEL, START_TRUCKS, SUPPLY_PER_POINT, Shot, ShotView, SimConfig, Snapshot,
    Soldier, Stance, UnitKind, UnitStats, UnitView, WEAPON_RANGE, World, faces_east,
};

use im_core::Fixed;

/// Simulation ticks per second.
pub const TICK_RATE: u32 = 20;

/// Length of one tick in seconds.
pub const TICK_DT: Fixed = Fixed::from_ratio(1, TICK_RATE as i32);

/// Ticks between a command being issued and being applied. Gives the network
/// time to deliver it to every peer before it is due.
pub const INPUT_DELAY_TICKS: u64 = 2;
