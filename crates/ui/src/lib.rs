//! The game's own UI.
//!
//! Screens are data: a `.ron` file per skin says what is on each screen and
//! how it looks ([`sheet`]). The game describes what there is to show as a
//! [`View`], names and values with no idea of how they will look. [`Ui`] puts
//! the two together: it lays the screen out again when either changes, keeps
//! what is on it from frame to frame so that it can move on springs, and paints
//! it into a [`Canvas`] of triangles for the renderer. What the player does
//! comes back as an [`Action`].
//!
//! Nothing here knows about the GPU or the game. Lengths are in units
//! that fit 1920 by 1080 into any window; one that is wider or higher than
//! that has more of them, not larger ones.

mod art;
mod canvas;
mod color;
mod font;
mod pack;
pub mod sheet;
mod spring;
mod ui;
mod view;

pub use art::{Art, Slot, Texture};
pub use canvas::{Batch, Brush, Canvas, Vertex, area, dashes, offset, regular};
pub use color::Color;
pub use font::Font;
pub use spring::Spring;
pub use ui::{Action, Rect, Ui};
pub use view::{Value, View};
