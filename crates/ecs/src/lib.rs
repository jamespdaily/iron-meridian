//! Entities and component storage.
//!
//! Phase 1 uses one sparse set per component type: simple, cache-friendly to
//! iterate, and its iteration order depends only on the order of inserts and
//! removes, so every peer iterates identically. Archetype storage replaces it
//! if profiling shows multi-component queries need it.

mod entity;
mod storage;

pub use entity::{Entities, Entity};
pub use storage::Storage;
