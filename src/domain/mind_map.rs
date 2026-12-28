//! Mind map aggregate root, tree operations, validation and search.

use super::node::Node;
use super::style::{NamedColor, NodeColor, NodeStyle, BRANCH_PALETTE};
use crate::error::{AppError, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use uuid::Uuid;

/// Spatial layout direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutKind {
    /// Branches fan out on both sides of the root.
    #[default]
    Balanced,
    /// Every branch grows to the right.
    LeftToRight,
    /// Every branch grows to the left.
    RightToLeft,
    /// Branches grow downward.
    TopToBottom,
}

impl LayoutKind {
    pub const ALL: [LayoutKind; 4] = [
        LayoutKind::Balanced,
        LayoutKind::LeftToRight,
        LayoutKind::RightToLeft,
        LayoutKind::TopToBottom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            LayoutKind::Balanced => "Balanced",
            LayoutKind::LeftToRight => "Left to right",
            LayoutKind::RightToLeft => "Right to left",
            LayoutKind::TopToBottom => "Top to bottom",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            LayoutKind::Balanced => "balanced",
            LayoutKind::LeftToRight => "right",
            LayoutKind::RightToLeft => "left",
            LayoutKind::TopToBottom => "down",
        }
    }

    pub fn next(self) -> Self {
        match self {
            LayoutKind::Balanced => LayoutKind::LeftToRight,
            LayoutKind::LeftToRight => LayoutKind::RightToLeft,
            LayoutKind::RightToLeft => LayoutKind::TopToBottom,
            LayoutKind::TopToBottom => LayoutKind::Balanced,
        }
    }

    pub fn from_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "balanced" | "both" => Some(LayoutKind::Balanced),
            "left_to_right" | "ltr" | "right" => Some(LayoutKind::LeftToRight),
            "right_to_left" | "rtl" | "left" => Some(LayoutKind::RightToLeft),
            "top_to_bottom" | "ttb" | "down" => Some(LayoutKind::TopToBottom),
            _ => None,
        }
    }
}

/// A search match inside a node title or description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub id: Uuid,
    pub title: String,
    pub path: String,
    pub snippet: Option<String>,
    pub in_description: bool,
}

/// A detached subtree. Stable node ids are preserved; paste/import code remaps
/// them when inserting into a map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtreeSnapshot {
    pub root: Uuid,
    pub nodes: Vec<Node>,
}

impl SubtreeSnapshot {
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn root_node(&self) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == self.root)
    }
}

/// The complete persistent mind map.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MindMap {
    pub id: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default = "default_map_color")]
    pub color: NodeColor,
    pub root_id: Uuid,
    pub nodes: HashMap<Uuid, Node>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default)]
    pub layout: LayoutKind,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn default_map_color() -> NodeColor {
    NodeColor::Named(NamedColor::Cyan)
}

impl MindMap {
    /// Create a map with one root node.
    pub fn new(name: impl Into<String>) -> Self {
        let now = Utc::now();
        let root = Node::new("Central idea");
        let root_id = root.id;
        let mut nodes = HashMap::new();
        nodes.insert(root.id, root);
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            description: None,
            color: default_map_color(),
            root_id,
            nodes,
            theme: None,
            layout: LayoutKind::Balanced,
            created_at: now,
            updated_at: now,
        }
    }

    /// Create a map with a named root.
    pub fn new_with_root(name: impl Into<String>, root_title: impl Into<String>) -> Self {
        let mut map = Self::new(name);
        if let Some(root) = map.nodes.get_mut(&map.root_id) {
            root.title = root_title.into();
        }
        map
    }

    pub fn touch(&mut self) {
        self.updated_at = Utc::now();
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn root(&self) -> &Node {
        // The invariant is enforced by constructors and validate(); renderers
        // still use get() where a missing root is recoverable.
        self.nodes
            .get(&self.root_id)
            .expect("validated mind map always has a root node")
    }

    pub fn root_mut(&mut self) -> Result<&mut Node> {
        self.nodes
            .get_mut(&self.root_id)
            .ok_or_else(|| AppError::invalid("map root node is missing"))
    }

    pub fn node(&self, id: Uuid) -> Result<&Node> {
        self.nodes
            .get(&id)
            .ok_or_else(|| AppError::NotFound(format!("node {id}")))
    }

    pub fn node_mut(&mut self, id: Uuid) -> Result<&mut Node> {
        self.nodes
            .get_mut(&id)
            .ok_or_else(|| AppError::NotFound(format!("node {id}")))
    }

    pub fn get(&self, id: Uuid) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub fn contains(&self, id: Uuid) -> bool {
        self.nodes.contains_key(&id)
    }

    pub fn is_root(&self, id: Uuid) -> bool {
        id == self.root_id
    }

    pub fn children(&self, id: Uuid) -> Result<&[Uuid]> {
        Ok(&self.node(id)?.children)
    }

    pub fn parent(&self, id: Uuid) -> Option<Uuid> {
        self.nodes.get(&id).and_then(|node| node.parent_id)
    }

    pub fn siblings(&self, id: Uuid) -> Result<&[Uuid]> {
        let node = self.node(id)?;
        match node.parent_id {
            Some(parent) => Ok(&self.node(parent)?.children),
            None => Ok(std::slice::from_ref(&self.root_id)),
        }
    }

    pub fn sibling_index(&self, id: Uuid) -> Option<usize> {
        let parent = self.parent(id)?;
        self.get(parent)?
            .children
            .iter()
            .position(|child| *child == id)
    }

    pub fn is_visible(&self, id: Uuid) -> bool {
        let mut current = id;
        let mut guard = 0usize;
        loop {
            if guard > self.nodes.len() {
                return false;
            }
            guard += 1;
            let Some(node) = self.get(current) else {
                return false;
            };
            if current == self.root_id {
                return true;
            }
            match node.parent_id {
                Some(parent) => {
                    if let Some(parent_node) = self.get(parent) {
                        if parent_node.collapsed {
                            return false;
                        }
                    } else {
                        return false;
                    }
                    current = parent;
                }
                None => return false,
            }
        }
    }

    /// Children that should appear in a folded-aware render.
    pub fn visible_children(&self, id: Uuid) -> Result<&[Uuid]> {
        let node = self.node(id)?;
        if node.collapsed {
            Ok(&[])
        } else {
            Ok(&node.children)
        }
    }

    /// Return the root-to-node path, including the node itself.
    pub fn path_to(&self, id: Uuid) -> Vec<Uuid> {
        let mut path = VecDeque::new();
        let mut current = Some(id);
        let mut guard = 0usize;
        while let Some(node_id) = current {
            if guard > self.nodes.len() {
                break;
            }
            guard += 1;
            let Some(node) = self.get(node_id) else { break };
            path.push_front(node_id);
            if node_id == self.root_id {
                break;
            }
            current = node.parent_id;
        }
        path.into()
    }

    pub fn path_titles(&self, id: Uuid) -> String {
        self.path_to(id)
            .into_iter()
            .filter_map(|node_id| self.get(node_id).map(|node| node.title.clone()))
            .collect::<Vec<_>>()
            .join(" / ")
    }

    pub fn ancestors(&self, id: Uuid) -> Vec<Uuid> {
        let mut ancestors = Vec::new();
        let mut current = self.parent(id);
        let mut guard = 0usize;
        while let Some(node_id) = current {
            if guard > self.nodes.len() {
                break;
            }
            guard += 1;
            ancestors.push(node_id);
            current = self.parent(node_id);
        }
        ancestors
    }

    pub fn depth(&self, id: Uuid) -> usize {
        self.ancestors(id).len()
    }

    pub fn is_descendant_of(&self, node: Uuid, ancestor: Uuid) -> bool {
        if node == ancestor {
            return false;
        }
        self.ancestors(node).contains(&ancestor)
    }

    /// All ids in the subtree in pre-order. The node itself is first.
    pub fn subtree_ids(&self, id: Uuid) -> Result<Vec<Uuid>> {
        if !self.contains(id) {
            return Err(AppError::NotFound(format!("node {id}")));
        }
        let mut out = Vec::with_capacity(self.nodes.len().min(64));
        let mut stack = vec![id];
        let mut seen = HashSet::new();
        while let Some(current) = stack.pop() {
            if !seen.insert(current) {
                continue;
            }
            let Some(node) = self.get(current) else {
                continue;
            };
            out.push(current);
            for child in node.children.iter().rev() {
                stack.push(*child);
            }
        }
        Ok(out)
    }

    /// Total descendants, regardless of nested folding.
    pub fn descendant_count(&self, id: Uuid) -> usize {
        self.subtree_ids(id)
            .map(|ids| ids.len().saturating_sub(1))
            .unwrap_or(0)
    }

    /// Hidden descendants under a folded node.
    pub fn hidden_count(&self, id: Uuid) -> usize {
        match self.get(id) {
            Some(node) if node.collapsed => self.descendant_count(id),
            _ => 0,
        }
    }

    /// Number of nodes that are currently visible (folding-aware).
    pub fn visible_node_count(&self) -> usize {
        let mut count = 0usize;
        let mut stack = vec![self.root_id];
        let mut seen = HashSet::new();
        while let Some(current) = stack.pop() {
            if !seen.insert(current) {
                continue;
            }
            count += 1;
            if let Some(node) = self.get(current) {
                if !node.collapsed {
                    stack.extend(node.children.iter().copied());
                }
            }
        }
        count
    }

    /// The outermost branch ancestor (child of root), or the root itself.
    pub fn top_level_ancestor(&self, id: Uuid) -> Uuid {
        let path = self.path_to(id);
        if path.len() > 1 {
            path[1]
        } else {
            self.root_id
        }
    }

    /// Resolve inherited node color, honoring `inherit_color` stops.
    pub fn effective_foreground(&self, id: Uuid) -> Option<NodeColor> {
        let mut current = Some(id);
        let mut guard = 0usize;
        while let Some(node_id) = current {
            if guard > self.nodes.len() {
                break;
            }
            guard += 1;
            let node = self.get(node_id)?;
            if let Some(color) = node.style.foreground {
                return Some(color);
            }
            if !node.style.inherit_color {
                return None;
            }
            current = node.parent_id;
        }
        None
    }

    pub fn effective_connection_color(&self, id: Uuid) -> Option<NodeColor> {
        let node = self.get(id)?;
        node.style
            .connection
            .or_else(|| self.effective_foreground(id))
    }

    /// Add a node directly, without undo bookkeeping. Used by importers and
    /// tests; interactive edits go through reversible commands.
    pub fn add_child_direct(&mut self, parent: Uuid, title: impl Into<String>) -> Result<Uuid> {
        let mut node = Node::new(title);
        self.node(parent)?;
        if parent == self.root_id {
            let position = self.nodes[&parent].children.len();
            node.style.foreground = Some(NodeColor::Named(
                BRANCH_PALETTE[position % BRANCH_PALETTE.len()],
            ));
        }
        node.parent_id = Some(parent);
        let id = node.id;
        self.nodes.insert(id, node);
        self.nodes
            .get_mut(&parent)
            .expect("checked above")
            .children
            .push(id);
        Ok(id)
    }

    /// Append a pre-built node directly. Used when reconstructing imported
    /// trees. The node's children are expected to be inserted separately.
    pub fn insert_node_direct(
        &mut self,
        parent: Uuid,
        index: usize,
        mut node: Node,
    ) -> Result<Uuid> {
        self.node(parent)?;
        if self.contains(node.id) {
            return Err(AppError::invalid("node id already exists"));
        }
        let id = node.id;
        node.parent_id = Some(parent);
        let parent_node = self.nodes.get_mut(&parent).expect("checked above");
        let index = index.min(parent_node.children.len());
        parent_node.children.insert(index, id);
        self.nodes.insert(id, node);
        Ok(id)
    }

    pub fn set_title(&mut self, id: Uuid, title: impl Into<String>) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.title = title.into();
        }
        self.touch();
    }

    pub fn set_description(&mut self, id: Uuid, description: Option<String>) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.description = description.filter(|d| !d.trim().is_empty());
        }
        self.touch();
    }

    pub fn set_style(&mut self, id: Uuid, style: NodeStyle) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.style = style;
        }
        self.touch();
    }

    pub fn set_collapsed(&mut self, id: Uuid, collapsed: bool) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.collapsed = collapsed;
        }
        self.touch();
    }

    pub fn collapsed(&self, id: Uuid) -> bool {
        self.get(id).map(|node| node.collapsed).unwrap_or(false)
    }

    /// Fold every node that has children, including the root.
    pub fn fold_all(&mut self) {
        for node in self.nodes.values_mut() {
            if !node.children.is_empty() {
                node.collapsed = true;
            }
        }
        self.touch();
    }

    pub fn unfold_all(&mut self) {
        for node in self.nodes.values_mut() {
            node.collapsed = false;
        }
        self.touch();
    }

    /// Collapse nodes at or beyond `depth` so the visible tree has at most
    /// `depth` levels below the root. `depth == 0` collapses the root.
    pub fn collapse_beyond_depth(&mut self, depth: usize) {
        let depths: HashMap<Uuid, usize> = self
            .subtree_ids(self.root_id)
            .unwrap_or_default()
            .into_iter()
            .map(|id| (id, self.depth(id)))
            .collect();
        for (id, node_depth) in depths {
            if let Some(node) = self.nodes.get_mut(&id) {
                if !node.children.is_empty() {
                    node.collapsed = node_depth >= depth;
                }
            }
        }
        self.touch();
    }

    /// Unfold all ancestors of a node so it becomes visible.
    pub fn reveal(&mut self, id: Uuid) -> bool {
        if !self.contains(id) {
            return false;
        }
        let ancestors = self.ancestors(id);
        let mut changed = false;
        for ancestor in ancestors {
            if let Some(node) = self.nodes.get_mut(&ancestor) {
                if node.collapsed {
                    node.collapsed = false;
                    changed = true;
                }
            }
        }
        changed
    }

    /// Snapshot a subtree for copy/paste.
    pub fn subtree_snapshot(&self, id: Uuid) -> Result<SubtreeSnapshot> {
        let mut ids = self.subtree_ids(id)?;
        // Detach the root from its parent in the snapshot so pasting controls
        // the destination explicitly.
        let mut nodes = Vec::with_capacity(ids.len());
        for node_id in ids.iter().copied() {
            let mut node = self.node(node_id)?.clone();
            if node_id == id {
                node.parent_id = None;
                node.style.inherit_color = true;
            }
            nodes.push(node);
        }
        // The traversal uses a stack; normalize to pre-order for stable output.
        ids.clear();
        Ok(SubtreeSnapshot { root: id, nodes })
    }

    /// Build a standalone map from a subtree, for scoped SVG exports.
    pub fn subtree_as_map(&self, id: Uuid) -> Result<MindMap> {
        let ids: HashSet<Uuid> = self.subtree_ids(id)?.into_iter().collect();
        if !ids.contains(&id) {
            return Err(AppError::NotFound(format!("node {id}")));
        }
        let mut nodes = HashMap::new();
        for node_id in &ids {
            if let Some(mut node) = self.get(*node_id).cloned() {
                if *node_id == id {
                    node.parent_id = None;
                    node.branch_side = None;
                }
                node.children.retain(|child| ids.contains(child));
                nodes.insert(*node_id, node);
            }
        }
        let mut map = self.clone();
        map.nodes = nodes;
        map.root_id = id;
        map.validate()?;
        Ok(map)
    }

    /// Clone the map with fresh map and node identifiers.
    pub fn with_fresh_ids(&self, name: impl Into<String>) -> MindMap {
        let mut map = self.clone();
        map.regenerate_ids();
        map.name = name.into();
        map.created_at = Utc::now();
        map.updated_at = map.created_at;
        map
    }

    /// Replace all ids, preserving tree shape. Callers normally update names
    /// and timestamps afterwards.
    pub fn regenerate_ids(&mut self) {
        let ordered = self.subtree_ids(self.root_id).unwrap_or_default();
        let mut mapping: HashMap<Uuid, Uuid> = HashMap::with_capacity(ordered.len());
        for id in &ordered {
            mapping.insert(*id, Uuid::new_v4());
        }
        // Include any orphan nodes defensively so no duplicate ids remain.
        for id in self.nodes.keys() {
            mapping.entry(*id).or_insert_with(Uuid::new_v4);
        }
        let old_root = self.root_id;
        let mut nodes = HashMap::with_capacity(self.nodes.len());
        for (old_id, node) in &self.nodes {
            let mut new_node = node.clone();
            new_node.id = *mapping.get(old_id).unwrap_or(old_id);
            new_node.parent_id = node.parent_id.and_then(|p| mapping.get(&p).copied());
            new_node.children = node
                .children
                .iter()
                .filter_map(|c| mapping.get(c).copied())
                .collect();
            nodes.insert(new_node.id, new_node);
        }
        self.root_id = *mapping.get(&old_root).unwrap_or(&old_root);
        self.nodes = nodes;
        self.id = Uuid::new_v4();
    }

    /// Verify primary invariants. Importers call this before saving.
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(AppError::invalid("mind map name must not be empty"));
        }
        let root = self
            .nodes
            .get(&self.root_id)
            .ok_or_else(|| AppError::invalid("root node is missing"))?;
        if root.parent_id.is_some() {
            return Err(AppError::invalid("root node must not have a parent"));
        }
        if root.id != self.root_id {
            return Err(AppError::invalid("root node id does not match root_id"));
        }

        let mut parent_of: HashMap<Uuid, Uuid> = HashMap::new();
        for (id, node) in &self.nodes {
            if node.id != *id {
                return Err(AppError::invalid(format!(
                    "node key {id} does not match stored node id {}",
                    node.id
                )));
            }
            if node.children.contains(id) {
                return Err(AppError::invalid(format!(
                    "node {id} lists itself as a child"
                )));
            }
            let mut seen_children = HashSet::new();
            for child_id in &node.children {
                if !seen_children.insert(*child_id) {
                    return Err(AppError::invalid(format!(
                        "node {id} lists child {child_id} more than once"
                    )));
                }
                let child = self.nodes.get(child_id).ok_or_else(|| {
                    AppError::invalid(format!("node {id} references missing child {child_id}"))
                })?;
                if let Some(previous) = parent_of.insert(*child_id, *id) {
                    return Err(AppError::invalid(format!(
                        "node {child_id} has two parents ({previous}, {id})"
                    )));
                }
                if child.parent_id != Some(*id) {
                    return Err(AppError::invalid(format!(
                        "child {child_id} has a parent_id that does not match {id}"
                    )));
                }
            }
            if *id != self.root_id && node.parent_id.is_none() {
                return Err(AppError::invalid(format!("orphaned node {id}")));
            }
        }

        // Reachability and cycle checks.
        let mut reachable = HashSet::new();
        let mut stack = vec![self.root_id];
        while let Some(id) = stack.pop() {
            if !reachable.insert(id) {
                return Err(AppError::invalid("cycle detected in node graph"));
            }
            if let Some(node) = self.nodes.get(&id) {
                stack.extend(node.children.iter().copied());
            }
        }
        if reachable.len() != self.nodes.len() {
            let orphan = self
                .nodes
                .keys()
                .find(|id| !reachable.contains(id))
                .copied()
                .unwrap_or(self.root_id);
            return Err(AppError::invalid(format!(
                "node {orphan} is not reachable from the root"
            )));
        }

        for id in self.nodes.keys() {
            if *id != self.root_id && !parent_of.contains_key(id) {
                return Err(AppError::invalid(format!("orphaned node {id}")));
            }
        }
        Ok(())
    }

    /// Case-insensitive title and description search in pre-order.
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for id in self.subtree_ids(self.root_id).unwrap_or_default() {
            let Some(node) = self.get(id) else { continue };
            let title_matches = node.title.to_lowercase().contains(&needle);
            let description_match = node
                .description
                .as_deref()
                .map(|d| d.to_lowercase().contains(&needle));
            if !title_matches && description_match != Some(true) {
                continue;
            }
            let in_description = !title_matches && description_match == Some(true);
            let snippet = if in_description {
                node.description.as_deref().map(|description| {
                    let flat = description.split_whitespace().collect::<Vec<_>>().join(" ");
                    crate::text::truncate_to_width(&flat, 90, true)
                })
            } else {
                None
            };
            hits.push(SearchHit {
                id,
                title: node.title.clone(),
                path: self.path_titles(id),
                snippet,
                in_description,
            });
        }
        hits
    }

    /// Apply a style to every node in a subtree. Used by "branch color".
    pub fn set_subtree_style(
        &mut self,
        id: Uuid,
        mut update: impl FnMut(&mut NodeStyle),
    ) -> Result<Vec<(Uuid, NodeStyle)>> {
        let ids = self.subtree_ids(id)?;
        let mut changes = Vec::new();
        for node_id in ids {
            if let Some(node) = self.nodes.get_mut(&node_id) {
                let before = node.style.clone();
                update(&mut node.style);
                if before != node.style {
                    changes.push((node_id, before));
                }
            }
        }
        self.touch();
        Ok(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::style::NamedColor;

    fn sample() -> (MindMap, Uuid, Uuid) {
        let mut map = MindMap::new("Sample");
        let a = map.add_child_direct(map.root_id, "Alpha").unwrap();
        let b = map.add_child_direct(map.root_id, "Beta").unwrap();
        let a1 = map.add_child_direct(a, "Alpha One").unwrap();
        (map, b, a1)
    }

    #[test]
    fn new_map_has_single_root() {
        let map = MindMap::new("My Map");
        assert_eq!(map.nodes.len(), 1);
        assert_eq!(map.root().title, "Central idea");
        assert!(map.parent(map.root_id).is_none());
        map.validate().unwrap();
    }

    #[test]
    fn adding_children_assigns_branch_colors() {
        let mut map = MindMap::new("Colors");
        let a = map.add_child_direct(map.root_id, "A").unwrap();
        let b = map.add_child_direct(map.root_id, "B").unwrap();
        assert!(map.get(a).unwrap().style.foreground.is_some());
        assert_ne!(
            map.get(a).unwrap().style.foreground,
            map.get(b).unwrap().style.foreground
        );
        assert_eq!(
            map.effective_foreground(a).unwrap(),
            NodeColor::Named(BRANCH_PALETTE[0])
        );
    }

    #[test]
    fn paths_and_depths() {
        let (map, _b, a1) = sample();
        assert_eq!(map.depth(a1), 2);
        assert_eq!(map.path_titles(a1), "Central idea / Alpha / Alpha One");
        assert!(map.is_descendant_of(a1, map.root_id));
        assert!(!map.is_descendant_of(map.root_id, a1));
    }

    #[test]
    fn folding_counts_and_visibility() {
        let (mut map, _b, a1) = sample();
        let alpha = map.parent(a1).unwrap();
        assert_eq!(map.descendant_count(alpha), 1);
        assert_eq!(map.visible_node_count(), 4);
        map.set_collapsed(alpha, true);
        assert_eq!(map.hidden_count(alpha), 1);
        assert!(!map.is_visible(a1));
        assert_eq!(map.visible_node_count(), 3);
        map.reveal(a1);
        assert!(map.is_visible(a1));
    }

    #[test]
    fn fold_all_and_unfold_all_include_root() {
        let (mut map, _, _) = sample();
        map.fold_all();
        assert!(map.root().collapsed);
        assert_eq!(map.visible_node_count(), 1);
        map.unfold_all();
        assert!(!map.root().collapsed);
        assert_eq!(map.visible_node_count(), 4);
    }

    #[test]
    fn collapse_beyond_depth_hides_deeper_nodes() {
        let (mut map, _, a1) = sample();
        map.collapse_beyond_depth(1);
        assert!(!map.root().collapsed);
        assert!(!map.is_visible(a1));
        assert!(map.is_visible(map.parent(a1).unwrap()));
    }

    #[test]
    fn search_finds_titles_and_descriptions() {
        let (mut map, b, _) = sample();
        map.nodes.get_mut(&b).unwrap().description =
            Some("PostgreSQL connection pooling with 日本 notes".into());
        let hits = map.search("postgres");
        assert_eq!(hits.len(), 1);
        assert!(hits[0].in_description);
        assert!(hits[0].snippet.as_deref().unwrap().contains("PostgreSQL"));
        let hits = map.search("alpha");
        assert_eq!(hits.len(), 2);
        let hits = map.search("日本");
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn detects_invalid_multiple_parent() {
        let (mut map, b, a1) = sample();
        let alpha = map.parent(a1).unwrap();
        map.nodes.get_mut(&b).unwrap().children.push(a1);
        let err = map.validate().unwrap_err().to_string();
        assert!(err.contains("two parents") || err.contains("parent_id"));
        assert!(map.nodes.contains_key(&alpha));
    }

    #[test]
    fn detects_cycles_and_orphans() {
        let mut map = MindMap::new("Bad");
        let orphan = Node::new("Orphan");
        map.nodes.insert(orphan.id, orphan);
        assert!(map.validate().is_err());

        let mut map = MindMap::new("Cycle");
        let cycle_root = map.root_id;
        let child = map.add_child_direct(cycle_root, "Child").unwrap();
        map.nodes.get_mut(&cycle_root).unwrap().parent_id = Some(child);
        map.nodes.get_mut(&child).unwrap().children.push(cycle_root);
        assert!(map.validate().is_err());
    }

    #[test]
    fn fresh_ids_remaps_links() {
        let (map, b, a1) = sample();
        let fresh = map.with_fresh_ids("Copy");
        assert_ne!(map.id, fresh.id);
        assert_eq!(fresh.node_count(), map.node_count());
        fresh.validate().unwrap();
        for id in fresh.nodes.keys() {
            assert!(!map.nodes.contains_key(id));
        }
        assert!(fresh.get(b).is_none());
        assert!(fresh.get(a1).is_none());
        let new_b = fresh.nodes.values().find(|n| n.title == "Beta").unwrap();
        assert_eq!(fresh.parent(new_b.id), Some(fresh.root_id));
    }

    #[test]
    fn subtree_snapshot_detaches_root() {
        let (map, _, a1) = sample();
        let alpha = map.parent(a1).unwrap();
        let snapshot = map.subtree_snapshot(alpha).unwrap();
        assert_eq!(snapshot.nodes.len(), 2);
        assert!(snapshot.root_node().unwrap().parent_id.is_none());
        let scoped = map.subtree_as_map(alpha).unwrap();
        assert_eq!(scoped.root_id, alpha);
        scoped.validate().unwrap();
        assert_eq!(scoped.node_count(), 2);
    }

    #[test]
    fn style_inheritance_can_stop() {
        let (mut map, _, a1) = sample();
        let alpha = map.parent(a1).unwrap();
        map.nodes.get_mut(&alpha).unwrap().style.foreground =
            Some(NodeColor::Named(NamedColor::Red));
        assert_eq!(
            map.effective_foreground(a1),
            Some(NodeColor::Named(NamedColor::Red))
        );
        map.nodes.get_mut(&a1).unwrap().style.inherit_color = false;
        assert_eq!(map.effective_foreground(a1), None);
    }

    #[test]
    fn layout_kind_cycles() {
        assert_eq!(LayoutKind::Balanced.next(), LayoutKind::LeftToRight);
        assert_eq!(LayoutKind::TopToBottom.next(), LayoutKind::Balanced);
        assert_eq!(LayoutKind::from_name("rtl"), Some(LayoutKind::RightToLeft));
    }

    #[test]
    fn layout_labels_parsing_and_tree_accessors() {
        assert_eq!(LayoutKind::Balanced.short_label(), "balanced");
        assert_eq!(LayoutKind::LeftToRight.short_label(), "right");
        assert_eq!(LayoutKind::RightToLeft.short_label(), "left");
        assert_eq!(LayoutKind::TopToBottom.short_label(), "down");
        assert_eq!(LayoutKind::from_name("both"), Some(LayoutKind::Balanced));
        assert_eq!(
            LayoutKind::from_name("left_to_right"),
            Some(LayoutKind::LeftToRight)
        );
        assert_eq!(LayoutKind::from_name("ttb"), Some(LayoutKind::TopToBottom));
        assert_eq!(LayoutKind::from_name("sideways"), None);

        let (mut map, beta, a1) = sample();
        let root = map.root_id;
        assert!(map.is_root(root));
        assert!(!map.is_root(beta));
        assert_eq!(map.root_mut().unwrap().id, root);
        assert_eq!(map.node_mut(beta).unwrap().id, beta);
        assert_eq!(map.siblings(a1).unwrap().len(), 1);
        assert_eq!(map.siblings(root).unwrap(), &[root]);
        assert_eq!(map.sibling_index(a1), Some(0));
        assert_eq!(map.sibling_index(root), None);
        assert_eq!(map.top_level_ancestor(a1), map.parent(a1).unwrap());
        assert_eq!(map.top_level_ancestor(root), root);

        let alpha = map.parent(a1).unwrap();
        assert_eq!(map.visible_children(alpha).unwrap().len(), 1);
        map.set_collapsed(alpha, true);
        assert!(map.visible_children(alpha).unwrap().is_empty());
        assert_eq!(map.hidden_count(alpha), 1);
        assert_eq!(map.hidden_count(beta), 0);
        assert!(map.reveal(a1));
        assert!(!map.reveal(a1));
        assert!(!map.reveal(Uuid::new_v4()));
        assert!(map.search("  ").is_empty());

        let mut map2 = MindMap::new_with_root("Named", "Root title");
        assert_eq!(map2.root().title, "Root title");
        map2.set_title(map2.root_id, "Renamed root");
        map2.set_description(map2.root_id, Some("   ".into()));
        assert!(map2.root().description.is_none());
        map2.set_description(map2.root_id, Some("Notes".into()));
        assert_eq!(map2.root().description.as_deref(), Some("Notes"));
        let style = NodeStyle {
            foreground: Some(NodeColor::Named(NamedColor::Green)),
            ..NodeStyle::default()
        };
        map2.set_style(map2.root_id, style.clone());
        assert_eq!(map2.root().style, style);
        map2.set_collapsed(map2.root_id, true);
        assert!(map2.root().collapsed);
    }

    #[test]
    fn direct_insertion_and_subtree_styles() {
        let (mut map, beta, a1) = sample();
        let root = map.root_id;
        let node = Node::new("Inserted");
        let id = node.id;
        assert_eq!(map.insert_node_direct(root, 999, node.clone()).unwrap(), id);
        assert_eq!(map.children(root).unwrap().last(), Some(&id));
        assert!(map.insert_node_direct(root, 0, node.clone()).is_err());
        assert!(map
            .insert_node_direct(Uuid::new_v4(), 0, Node::new("No parent"))
            .is_err());

        let changes = map
            .set_subtree_style(beta, |style| {
                style.connection = Some(NodeColor::Named(NamedColor::Yellow));
            })
            .unwrap();
        assert_eq!(changes.len(), 1);
        let again = map
            .set_subtree_style(beta, |style| {
                style.connection = Some(NodeColor::Named(NamedColor::Yellow));
            })
            .unwrap();
        assert!(again.is_empty());
        assert!(map.set_subtree_style(Uuid::new_v4(), |_| {}).is_err());

        // Styling a branch touches descriptions and styles along the subtree.
        let alpha = map.parent(a1).unwrap();
        let changes = map
            .set_subtree_style(alpha, |style| {
                style.foreground = Some(NodeColor::Named(NamedColor::Red));
            })
            .unwrap();
        assert_eq!(changes.len(), 2);
    }

    #[test]
    fn validation_rejects_each_corruption_shape() {
        let mut empty = MindMap::new("Broken");
        empty.name.clear();
        assert!(empty.validate().is_err());

        let mut missing_root = MindMap::new("Broken");
        missing_root.root_id = Uuid::new_v4();
        assert!(missing_root.validate().is_err());

        let mut parented_root = MindMap::new("Broken");
        let child = Node::new("Child");
        parented_root.root_id = child.id;
        parented_root.nodes.clear();
        parented_root.nodes.insert(child.id, child);
        parented_root
            .nodes
            .get_mut(&parented_root.root_id)
            .unwrap()
            .parent_id = Some(Uuid::new_v4());
        assert!(parented_root.validate().is_err());

        let mut mismatched_root = MindMap::new("Broken");
        mismatched_root.root().id.to_string();
        let root_id = mismatched_root.root_id;
        mismatched_root.nodes.get_mut(&root_id).unwrap().title = "Root".into();
        let mut mismatch = mismatched_root.root().clone();
        mismatch.id = Uuid::new_v4();
        mismatched_root.nodes.insert(root_id, mismatch);
        assert!(mismatched_root.validate().is_err());

        let mut wrong_key = MindMap::new("Broken");
        wrong_key
            .nodes
            .insert(Uuid::new_v4(), Node::new("Wrong key"));
        assert!(wrong_key.validate().is_err());

        let mut self_child = MindMap::new("Broken");
        let root_id = self_child.root_id;
        self_child
            .nodes
            .get_mut(&root_id)
            .unwrap()
            .children
            .push(root_id);
        assert!(self_child.validate().is_err());

        let mut duplicate_child = MindMap::new("Broken");
        let child = duplicate_child
            .add_child_direct(duplicate_child.root_id, "Child")
            .unwrap();
        let root_id = duplicate_child.root_id;
        duplicate_child
            .nodes
            .get_mut(&root_id)
            .unwrap()
            .children
            .push(child);
        assert!(duplicate_child.validate().is_err());

        let mut missing_child = MindMap::new("Broken");
        let root_id = missing_child.root_id;
        missing_child
            .nodes
            .get_mut(&root_id)
            .unwrap()
            .children
            .push(Uuid::new_v4());
        assert!(missing_child.validate().is_err());

        let (mut bad_parent, beta, _a1) = sample();
        bad_parent.nodes.get_mut(&beta).unwrap().parent_id = Some(Uuid::new_v4());
        assert!(bad_parent.validate().is_err());

        let mut detached = MindMap::new("Broken");
        let orphan = detached
            .add_child_direct(detached.root_id, "Orphan")
            .unwrap();
        let root_id = detached.root_id;
        detached.nodes.get_mut(&root_id).unwrap().children.clear();
        let _ = orphan;
        assert!(detached.validate().is_err());
    }
}
