//! Color themes and capability-aware conversion.

mod node_colors;
pub mod palette;

pub use node_colors::ColorPair;
pub use palette::{to_tui, ColorCapability, Theme, UiTheme};
