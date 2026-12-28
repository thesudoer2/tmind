//! The persistent node type.

use super::style::NodeStyle;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Horizontal placement of a root branch in the balanced layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BranchSide {
    Left,
    Right,
}

/// A single mind-map node. Parent/child links are stored as stable UUIDs and
/// are only mutated through [`super::MindMap`] APIs or reversible commands.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Node {
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Uuid>,
    #[serde(default)]
    pub children: Vec<Uuid>,
    /// Preferred side when attached to the root. Unspecified branches auto-balance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_side: Option<BranchSide>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub style: NodeStyle,
    #[serde(default)]
    pub collapsed: bool,
}

impl Node {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            parent_id: None,
            children: Vec::new(),
            branch_side: None,
            title: title.into(),
            description: None,
            style: NodeStyle::default(),
            collapsed: false,
        }
    }

    pub fn with_id(id: Uuid, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            ..Self::new("")
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn is_leaf(&self) -> bool {
        self.children.is_empty()
    }

    pub fn has_description(&self) -> bool {
        self.description
            .as_ref()
            .map(|d| !d.trim().is_empty())
            .unwrap_or(false)
    }

    pub fn description_text(&self) -> Option<&str> {
        self.description
            .as_deref()
            .filter(|description| !description.trim().is_empty())
    }

    /// Rendered fold marker, e.g. `[-]`, `[+12]`; `None` for leaves.
    pub fn fold_label(&self, hidden_count: usize) -> Option<String> {
        if self.children.is_empty() {
            None
        } else if self.collapsed {
            Some(format!("[+{hidden_count}]"))
        } else {
            Some("[-]".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_fold_labels() {
        let mut node = Node::new("A");
        assert_eq!(node.fold_label(0), None);
        node.children.push(Uuid::new_v4());
        assert_eq!(node.fold_label(3), Some("[-]".into()));
        node.collapsed = true;
        assert_eq!(node.fold_label(3), Some("[+3]".into()));
    }

    #[test]
    fn empty_description_is_not_present() {
        let mut node = Node::new("A");
        node.description = Some("   \n".into());
        assert!(!node.has_description());
        assert_eq!(node.description_text(), None);
    }
}
