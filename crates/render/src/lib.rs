//! The Vulkan renderer.
//!
//! Phase 1 draws a lit heightfield terrain and instanced placeholder units,
//! either to a window or to an offscreen image that can be read back (used by
//! tests and for screenshots). It uses Vulkan 1.3 dynamic rendering and
//! synchronization2, reverse-Z depth, and two frames in flight.

mod context;
pub mod graph;
pub mod mesh;
mod pipeline;
mod renderer;
mod resources;
mod swapchain;

pub use mesh::{MeshData, Vertex};
pub use renderer::{Renderer, SceneView, Target, UiFrame, UnitInstance};

/// The egui version the renderer draws, re-exported so the client uses the same one.
pub use egui;
