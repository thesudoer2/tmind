//! Editable commands and bounded undo/redo.

pub mod history;
pub mod operations;

pub use history::{execute, History, HistoryEntry};
pub use operations::{
    create_child, create_sibling, delete_node, duplicate_into, duplicate_node, edit_description,
    edit_title, expand_to_depth, move_node, paste_subtree, remap_snapshot, reorder_sibling,
    reveal_ancestors, set_all_folded, set_branch_color, set_collapsed_branch, set_color,
    set_colors, set_node_style, toggle_fold, ColorSlot, EditCommand,
};
