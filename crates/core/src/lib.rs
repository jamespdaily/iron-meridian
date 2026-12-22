//! Deterministic foundations shared by the simulation.
//!
//! Everything here gives bit-identical results on every platform and compiler,
//! which lockstep multiplayer and replays depend on. No floating point is used
//! except in explicit `to_f32` conversions meant for rendering.

pub mod fixed;
pub mod hash;
pub mod rng;
pub mod vec;

pub use fixed::Fixed;
pub use hash::StateHasher;
pub use rng::Pcg32;
pub use vec::FVec2;
