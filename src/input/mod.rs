//! Keyboard and mouse input translation.
//!
//! Both input sources produce [`keymap::Action`] values, which are dispatched
//! by the application through one shared command path.

pub mod hit_test;
pub mod keyboard;
pub mod keymap;
pub mod mouse;

pub use keymap::{Action, KeyCombo, KeyContext, Keymap, Keymaps, Lookup};
pub use mouse::{ClickTracker, DragTracker};
