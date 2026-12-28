//! Strongly typed mind-map domain model, independent of Ratatui.

pub mod mind_map;
pub mod node;
pub mod style;

pub use mind_map::{LayoutKind, MindMap, SearchHit, SubtreeSnapshot};
pub use node::{BranchSide, Node};
pub use style::{NamedColor, NodeColor, NodeStyle, Rgb};
