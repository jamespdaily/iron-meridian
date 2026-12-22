//! The Vulkan renderer.
//!
//! Draws the terrain and instanced models, either to a window or to an
//! offscreen image that can be read back (used by tests and for screenshots).
//! It uses Vulkan 1.3 dynamic rendering and synchronization2, reverse-Z depth,
//! and two frames in flight.
//!
//! A frame is lit in linear HDR: sun shadows, a depth prepass, ambient
//! occlusion from it, the lit scene with four samples a pixel, smoke and fire,
//! bloom, then tone mapping to the screen with the UI on top.

mod context;
mod effects;
mod figure;
pub mod graph;
mod grass;
mod ground;
pub mod mesh;
mod pipeline;
mod renderer;
mod resources;
mod shadow;
mod swapchain;
mod targets;
mod timing;
mod ui;

pub use effects::{Light, Mark, Particle};
pub use figure::{Figure, FigureCopy, FigureMesh, FigureVertex};
pub use ground::{Ground, GroundMaterial};
pub use mesh::{DrawList, MeshData, ModelInstance, ModelMesh, ModelVertex, Vertex};
pub use renderer::{EguiFrame, Renderer, SceneView, Target, UiFrame};
pub use timing::PassTime;

/// The egui version the renderer draws, re-exported so the client uses the same one.
pub use egui;
pub use im_ui::Texture;
