//! Reversible edit commands.
//!
//! Both keyboard and mouse actions ultimately build these commands. A compound
//! operation (a branch recolor, for example) is executed as one history entry.

use crate::domain::{BranchSide, MindMap, Node, NodeColor, NodeStyle, SubtreeSnapshot};
use crate::error::{AppError, Result};
use crate::text::sanitize_single_line;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// A single reversible mutation of the domain graph.
#[derive(Debug, Clone, PartialEq)]
pub enum EditCommand {
    CreateNode {
        parent: Uuid,
        index: usize,
        node: Node,
    },
    DeleteSubtree {
        parent: Uuid,
        index: usize,
        root: Uuid,
        nodes: Vec<Node>,
    },
    InsertSubtree {
        parent: Uuid,
        index: usize,
        root: Uuid,
        nodes: Vec<Node>,
    },
    EditTitle {
        id: Uuid,
        before: String,
        after: String,
    },
    EditDescription {
        id: Uuid,
        before: Option<String>,
        after: Option<String>,
    },
    SetStyle {
        id: Uuid,
        before: NodeStyle,
        after: NodeStyle,
    },
    SetCollapsed {
        id: Uuid,
        before: bool,
        after: bool,
    },
    SetBranchSide {
        id: Uuid,
        before: Option<BranchSide>,
        after: Option<BranchSide>,
    },
    Move {
        id: Uuid,
        old_parent: Uuid,
        old_index: usize,
        new_parent: Uuid,
        new_index: usize,
    },
}

impl EditCommand {
    /// Apply the command. Returns an error and leaves the map in a best-effort
    /// unchanged state when validation fails.
    pub fn apply(&self, map: &mut MindMap) -> Result<()> {
        match self {
            EditCommand::CreateNode {
                parent,
                index,
                node,
            } => {
                map.node(*parent)?;
                if map.contains(node.id) {
                    return Err(AppError::invalid("cannot create a duplicate node id"));
                }
                if !node.children.is_empty() {
                    return Err(AppError::invalid("new node must not have children"));
                }
                if *parent == map.root_id && node.style.foreground.is_none() {
                    let mut node = node.clone();
                    let position = (*index).min(map.children(*parent)?.len());
                    node.style.foreground = Some(NodeColor::Named(
                        crate::domain::style::BRANCH_PALETTE
                            [position % crate::domain::style::BRANCH_PALETTE.len()],
                    ));
                    insert_leaf(map, *parent, position, node)?;
                } else {
                    insert_leaf(map, *parent, *index, node.clone())?;
                }
                Ok(())
            }
            EditCommand::DeleteSubtree {
                parent,
                index: _,
                root,
                nodes,
            } => {
                let snapshot_ids: HashSet<Uuid> = nodes.iter().map(|node| node.id).collect();
                if snapshot_ids.len() != nodes.len() || !snapshot_ids.contains(root) {
                    return Err(AppError::invalid("invalid delete snapshot"));
                }
                if *root == map.root_id {
                    return Err(AppError::invalid("the primary root node cannot be deleted"));
                }
                let actual_parent = map
                    .parent(*root)
                    .ok_or_else(|| AppError::invalid("deleted node has no parent"))?;
                if actual_parent != *parent {
                    return Err(AppError::invalid(
                        "node moved since the delete was prepared",
                    ));
                }
                let root_node = map.node(*root)?;
                if root_node.parent_id != Some(*parent) {
                    return Err(AppError::invalid("inconsistent parent link"));
                }
                let live_ids: HashSet<Uuid> = map.subtree_ids(*root)?.into_iter().collect();
                if live_ids != snapshot_ids {
                    return Err(AppError::invalid(
                        "subtree changed since the delete was prepared",
                    ));
                }
                detach_child(map, *parent, *root)?;
                for node_id in live_ids {
                    map.nodes.remove(&node_id);
                }
                Ok(())
            }
            EditCommand::InsertSubtree {
                parent,
                index,
                root,
                nodes,
            } => {
                map.node(*parent)?;
                if nodes.is_empty() || !nodes.iter().any(|node| node.id == *root) {
                    return Err(AppError::invalid("invalid subtree snapshot"));
                }
                let mut seen = HashSet::new();
                for node in nodes {
                    if node.id != *root && node.parent_id.is_none() {
                        return Err(AppError::invalid("subtree contains an orphan"));
                    }
                    if map.contains(node.id) {
                        return Err(AppError::invalid(format!(
                            "node {} already exists",
                            node.id
                        )));
                    }
                    if !seen.insert(node.id) {
                        return Err(AppError::invalid("duplicate node in subtree"));
                    }
                }
                let node_ids = seen;
                for node in nodes {
                    for child in &node.children {
                        if !node_ids.contains(child) {
                            return Err(AppError::invalid(
                                "subtree child reference escapes the snapshot",
                            ));
                        }
                    }
                }
                let mut inserted_nodes = nodes.clone();
                for node in &mut inserted_nodes {
                    if node.id == *root {
                        node.parent_id = Some(*parent);
                    }
                }
                let root_index = (*index).min(map.children(*parent)?.len());
                for node in inserted_nodes {
                    map.nodes.insert(node.id, node);
                }
                map.nodes
                    .get_mut(parent)
                    .ok_or_else(|| AppError::invalid("parent disappeared"))?
                    .children
                    .insert(root_index, *root);
                Ok(())
            }
            EditCommand::EditTitle { id, after, .. } => {
                let node = map.node_mut(*id)?;
                node.title = after.clone();
                map.touch();
                Ok(())
            }
            EditCommand::EditDescription { id, after, .. } => {
                let node = map.node_mut(*id)?;
                node.description = after
                    .clone()
                    .filter(|description| !description.trim().is_empty());
                map.touch();
                Ok(())
            }
            EditCommand::SetStyle { id, after, .. } => {
                let node = map.node_mut(*id)?;
                node.style = after.clone();
                map.touch();
                Ok(())
            }
            EditCommand::SetCollapsed { id, after, .. } => {
                let node = map.node_mut(*id)?;
                node.collapsed = *after;
                map.touch();
                Ok(())
            }
            EditCommand::SetBranchSide { id, after, .. } => {
                if map.parent(*id) != Some(map.root_id) {
                    return Err(AppError::invalid("only root branches can change sides"));
                }
                map.node_mut(*id)?.branch_side = *after;
                map.touch();
                Ok(())
            }
            EditCommand::Move {
                id,
                old_parent,
                old_index,
                new_parent,
                new_index,
            } => {
                if *id == map.root_id {
                    return Err(AppError::invalid("the primary root node cannot be moved"));
                }
                map.node(*new_parent)?;
                if *id == *new_parent || map.is_descendant_of(*new_parent, *id) {
                    return Err(AppError::invalid(
                        "a node cannot be moved into its own descendant",
                    ));
                }
                if map.parent(*id) != Some(*old_parent) {
                    return Err(AppError::invalid("node moved since the command was built"));
                }
                let current_index = map
                    .children(*old_parent)?
                    .iter()
                    .position(|child| child == id)
                    .ok_or_else(|| AppError::invalid("node is missing from its parent"))?;
                if current_index != *old_index {
                    return Err(AppError::invalid("sibling order changed unexpectedly"));
                }
                detach_child(map, *old_parent, *id)?;
                let target_len = map.children(*new_parent)?.len();
                let insertion = (*new_index).min(target_len);
                map.nodes
                    .get_mut(new_parent)
                    .ok_or_else(|| AppError::invalid("target parent disappeared"))?
                    .children
                    .insert(insertion, *id);
                map.node_mut(*id)?.parent_id = Some(*new_parent);
                map.touch();
                Ok(())
            }
        }
    }

    /// Build the inverse command after this command has been applied.
    pub fn inverse(&self, map: &MindMap) -> Result<EditCommand> {
        Ok(match self {
            EditCommand::CreateNode { parent, index, .. } => {
                // The created node is a leaf, so its id doubles as the root of
                // the delete snapshot.
                let node_id = self.created_node_id().ok_or_else(|| {
                    AppError::invalid("internal error: create command without node")
                })?;
                let (nodes, actual_index) = snapshot_subtree(map, node_id)?;
                if let Some(parent_node) = map.get(*parent) {
                    let _ = parent_node;
                }
                EditCommand::DeleteSubtree {
                    parent: *parent,
                    index: actual_index.unwrap_or(*index),
                    root: node_id,
                    nodes,
                }
            }
            EditCommand::DeleteSubtree {
                parent,
                index,
                nodes,
                root,
            } => EditCommand::InsertSubtree {
                parent: *parent,
                index: *index,
                root: *root,
                nodes: nodes.clone(),
            },
            EditCommand::InsertSubtree { parent, root, .. } => {
                let (nodes, actual_index) = snapshot_subtree(map, *root)?;
                EditCommand::DeleteSubtree {
                    parent: *parent,
                    index: actual_index.unwrap_or(0),
                    root: *root,
                    nodes,
                }
            }
            EditCommand::EditTitle { id, before, after } => EditCommand::EditTitle {
                id: *id,
                before: after.clone(),
                after: before.clone(),
            },
            EditCommand::EditDescription { id, before, after } => EditCommand::EditDescription {
                id: *id,
                before: after.clone(),
                after: before.clone(),
            },
            EditCommand::SetStyle { id, before, after } => EditCommand::SetStyle {
                id: *id,
                before: after.clone(),
                after: before.clone(),
            },
            EditCommand::SetCollapsed { id, before, after } => EditCommand::SetCollapsed {
                id: *id,
                before: *after,
                after: *before,
            },
            EditCommand::SetBranchSide { id, before, after } => EditCommand::SetBranchSide {
                id: *id,
                before: *after,
                after: *before,
            },
            EditCommand::Move {
                id,
                old_parent,
                old_index,
                new_parent,
                new_index,
            } => EditCommand::Move {
                id: *id,
                old_parent: *new_parent,
                old_index: *new_index,
                new_parent: *old_parent,
                new_index: *old_index,
            },
        })
    }

    fn created_node_id(&self) -> Option<Uuid> {
        match self {
            EditCommand::CreateNode { node, .. } => Some(node.id),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            EditCommand::CreateNode { .. } => "create node",
            EditCommand::DeleteSubtree { .. } => "delete node",
            EditCommand::InsertSubtree { .. } => "paste subtree",
            EditCommand::EditTitle { .. } => "edit title",
            EditCommand::EditDescription { .. } => "edit description",
            EditCommand::SetStyle { .. } => "change color",
            EditCommand::SetCollapsed { .. } => "fold",
            EditCommand::SetBranchSide { .. } => "move branch",
            EditCommand::Move { .. } => "move node",
        }
    }
}

fn insert_leaf(map: &mut MindMap, parent: Uuid, index: usize, mut node: Node) -> Result<()> {
    if node.children.is_empty() {
        // normal path
    } else {
        return Err(AppError::invalid(
            "leaf insert received a node with children",
        ));
    }
    node.parent_id = Some(parent);
    let parent_node = map
        .nodes
        .get_mut(&parent)
        .ok_or_else(|| AppError::NotFound(format!("node {parent}")))?;
    let insertion = index.min(parent_node.children.len());
    parent_node.children.insert(insertion, node.id);
    map.nodes.insert(node.id, node);
    map.touch();
    Ok(())
}

fn detach_child(map: &mut MindMap, parent: Uuid, child: Uuid) -> Result<()> {
    let parent_node = map
        .nodes
        .get_mut(&parent)
        .ok_or_else(|| AppError::NotFound(format!("node {parent}")))?;
    let position = parent_node
        .children
        .iter()
        .position(|id| *id == child)
        .ok_or_else(|| AppError::invalid("child is not attached to parent"))?;
    parent_node.children.remove(position);
    Ok(())
}

/// Snapshot a subtree's nodes in pre-order and the root's index in its parent.
fn snapshot_subtree(map: &MindMap, root: Uuid) -> Result<(Vec<Node>, Option<usize>)> {
    let ids = map.subtree_ids(root)?;
    let nodes = ids
        .iter()
        .filter_map(|id| map.get(*id).cloned())
        .collect::<Vec<_>>();
    let index = map.parent(root).and_then(|parent| {
        map.get(parent)
            .and_then(|node| node.children.iter().position(|child| *child == root))
    });
    Ok((nodes, index))
}

fn normalize_title(title: &str) -> String {
    let title = sanitize_single_line(title);
    if title.is_empty() {
        "New idea".to_string()
    } else {
        title
    }
}

/// Build a command that inserts a fresh child.
pub fn create_child(
    map: &MindMap,
    parent: Uuid,
    title: &str,
    index: Option<usize>,
) -> Result<EditCommand> {
    map.node(parent)?;
    let position = index.unwrap_or(map.children(parent)?.len());
    let mut node = Node::new(normalize_title(title));
    if parent == map.root_id {
        node.style.foreground = Some(NodeColor::Named(
            crate::domain::style::BRANCH_PALETTE
                [position % crate::domain::style::BRANCH_PALETTE.len()],
        ));
    }
    Ok(EditCommand::CreateNode {
        parent,
        index: position,
        node,
    })
}

/// Build a command that inserts a sibling after `sibling`.
pub fn create_sibling(map: &MindMap, sibling: Uuid, title: &str) -> Result<EditCommand> {
    if sibling == map.root_id {
        return Err(AppError::invalid(
            "the root has no siblings; add a child instead",
        ));
    }
    let parent = map
        .parent(sibling)
        .ok_or_else(|| AppError::invalid("sibling has no parent"))?;
    let index = map
        .children(parent)?
        .iter()
        .position(|child| *child == sibling)
        .map(|position| position + 1)
        .ok_or_else(|| AppError::invalid("sibling is not attached to its parent"))?;
    create_child(map, parent, title, Some(index))
}

/// Build a delete command for a non-root node and all of its descendants.
pub fn delete_node(map: &MindMap, id: Uuid) -> Result<EditCommand> {
    if id == map.root_id {
        return Err(AppError::invalid("the primary root node cannot be deleted"));
    }
    let parent = map
        .parent(id)
        .ok_or_else(|| AppError::invalid("node has no parent"))?;
    let index = map
        .children(parent)?
        .iter()
        .position(|child| *child == id)
        .ok_or_else(|| AppError::invalid("node is not attached to its parent"))?;
    let (nodes, _) = snapshot_subtree(map, id)?;
    Ok(EditCommand::DeleteSubtree {
        parent,
        index,
        root: id,
        nodes,
    })
}

pub fn edit_title(map: &MindMap, id: Uuid, title: &str) -> Result<Option<EditCommand>> {
    let node = map.node(id)?;
    let after = normalize_title(title);
    if node.title == after {
        return Ok(None);
    }
    Ok(Some(EditCommand::EditTitle {
        id,
        before: node.title.clone(),
        after,
    }))
}

pub fn edit_description(
    map: &MindMap,
    id: Uuid,
    description: Option<String>,
) -> Result<Option<EditCommand>> {
    let node = map.node(id)?;
    let before = node.description.clone().filter(|d| !d.trim().is_empty());
    let after = description.filter(|d| !d.trim().is_empty());
    if before == after {
        return Ok(None);
    }
    Ok(Some(EditCommand::EditDescription { id, before, after }))
}

pub fn set_node_style(map: &MindMap, id: Uuid, after: NodeStyle) -> Result<Option<EditCommand>> {
    let node = map.node(id)?;
    if node.style == after {
        return Ok(None);
    }
    Ok(Some(EditCommand::SetStyle {
        id,
        before: node.style.clone(),
        after,
    }))
}

/// Change one color slot on a node, or on every node in a branch.
pub fn set_color(
    map: &MindMap,
    id: Uuid,
    slot: ColorSlot,
    color: Option<NodeColor>,
    branch: bool,
) -> Result<Vec<EditCommand>> {
    set_colors(map, [id], slot, color, branch)
}

/// Build a single undoable edit for a set of nodes or the union of their branches.
pub fn set_colors(
    map: &MindMap,
    roots: impl IntoIterator<Item = Uuid>,
    slot: ColorSlot,
    color: Option<NodeColor>,
    branch: bool,
) -> Result<Vec<EditCommand>> {
    set_colors_with_fill(map, roots, slot, color, None, branch)
}

/// A paired preset changes both fields in the same style edit, including on
/// overlapping marked branches. A default pair clears both overrides.
pub(crate) fn set_colors_with_fill(
    map: &MindMap,
    roots: impl IntoIterator<Item = Uuid>,
    slot: ColorSlot,
    color: Option<NodeColor>,
    fill: Option<NodeColor>,
    branch: bool,
) -> Result<Vec<EditCommand>> {
    edit_styles(map, roots, branch, |after| {
        match slot {
            ColorSlot::Pair | ColorSlot::Foreground => {
                after.foreground = color;
                if slot == ColorSlot::Pair {
                    after.background = fill;
                }
                if color.is_none() {
                    after.inherit_color = true;
                }
            }
            ColorSlot::Background => after.background = color,
            ColorSlot::Border => after.border = color,
            ColorSlot::Connection => after.connection = color,
            ColorSlot::Recently => {
                return Err(AppError::invalid(
                    "a recent combination requires a complete node style",
                ))
            }
        }
        Ok(())
    })
}

pub(crate) fn apply_node_style(
    map: &MindMap,
    roots: impl IntoIterator<Item = Uuid>,
    style: &NodeStyle,
    branch: bool,
) -> Result<Vec<EditCommand>> {
    edit_styles(map, roots, branch, |after| {
        after.clone_from(style);
        Ok(())
    })
}

fn edit_styles(
    map: &MindMap,
    roots: impl IntoIterator<Item = Uuid>,
    branch: bool,
    edit: impl Fn(&mut NodeStyle) -> Result<()>,
) -> Result<Vec<EditCommand>> {
    let mut pending: Vec<_> = roots.into_iter().collect();
    let mut visited = HashSet::new();
    let mut commands = Vec::new();
    while let Some(node_id) = pending.pop() {
        if !visited.insert(node_id) {
            continue;
        }
        let node = map.node(node_id)?;
        if branch {
            pending.extend(node.children.iter().rev().copied());
        }
        let mut after = node.style.clone();
        edit(&mut after)?;
        if after != node.style {
            commands.push(EditCommand::SetStyle {
                id: node_id,
                before: node.style.clone(),
                after,
            });
        }
    }
    Ok(commands)
}

/// Change the foreground of an entire branch.
pub fn set_branch_color(
    map: &MindMap,
    id: Uuid,
    color: Option<NodeColor>,
) -> Result<Vec<EditCommand>> {
    set_color(map, id, ColorSlot::Foreground, color, true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSlot {
    Recently,
    Pair,
    Foreground,
    Background,
    Border,
    Connection,
}

impl ColorSlot {
    pub const ALL: [ColorSlot; 6] = [
        ColorSlot::Recently,
        ColorSlot::Pair,
        ColorSlot::Foreground,
        ColorSlot::Background,
        ColorSlot::Border,
        ColorSlot::Connection,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColorSlot::Recently => "Recently",
            ColorSlot::Pair => "Pair",
            ColorSlot::Foreground => "Text",
            ColorSlot::Background => "Fill",
            ColorSlot::Border => "Border",
            ColorSlot::Connection => "Line",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ColorSlot::Recently => ColorSlot::Pair,
            ColorSlot::Pair => ColorSlot::Foreground,
            ColorSlot::Foreground => ColorSlot::Background,
            ColorSlot::Background => ColorSlot::Border,
            ColorSlot::Border => ColorSlot::Connection,
            ColorSlot::Connection => ColorSlot::Recently,
        }
    }

    pub fn previous(self) -> Self {
        match self {
            ColorSlot::Recently => ColorSlot::Connection,
            ColorSlot::Pair => ColorSlot::Recently,
            ColorSlot::Foreground => ColorSlot::Pair,
            ColorSlot::Background => ColorSlot::Foreground,
            ColorSlot::Border => ColorSlot::Background,
            ColorSlot::Connection => ColorSlot::Border,
        }
    }
}

/// Fold or unfold one node.
pub fn toggle_fold(map: &MindMap, id: Uuid) -> Result<Option<EditCommand>> {
    let node = map.node(id)?;
    if node.children.is_empty() {
        return Ok(None);
    }
    Ok(Some(EditCommand::SetCollapsed {
        id,
        before: node.collapsed,
        after: !node.collapsed,
    }))
}

/// Recursively fold or unfold a subtree. The subtree root is included.
pub fn set_collapsed_branch(map: &MindMap, id: Uuid, collapsed: bool) -> Result<Vec<EditCommand>> {
    let ids = map.subtree_ids(id)?;
    let mut commands = Vec::new();
    for node_id in ids {
        let node = map.node(node_id)?;
        if node.children.is_empty() || node.collapsed == collapsed {
            continue;
        }
        commands.push(EditCommand::SetCollapsed {
            id: node_id,
            before: node.collapsed,
            after: collapsed,
        });
    }
    Ok(commands)
}

/// Fold or unfold every branch, including the root.
pub fn set_all_folded(map: &MindMap, collapsed: bool) -> Vec<EditCommand> {
    map.nodes
        .values()
        .filter(|node| !node.children.is_empty() && node.collapsed != collapsed)
        .map(|node| EditCommand::SetCollapsed {
            id: node.id,
            before: node.collapsed,
            after: collapsed,
        })
        .collect()
}

/// Expand just enough branches to expose nodes up to `depth`.
pub fn expand_to_depth(map: &MindMap, depth: usize) -> Vec<EditCommand> {
    map.nodes
        .values()
        .filter(|node| !node.children.is_empty())
        .filter_map(|node| {
            let node_depth = map.depth(node.id);
            let should_collapse = node_depth >= depth;
            if node.collapsed == should_collapse {
                None
            } else {
                Some(EditCommand::SetCollapsed {
                    id: node.id,
                    before: node.collapsed,
                    after: should_collapse,
                })
            }
        })
        .collect()
}

/// Build a move command. `new_index` is the destination index after the node
/// has been removed from its old position.
pub fn move_node(
    map: &MindMap,
    id: Uuid,
    new_parent: Uuid,
    new_index: usize,
) -> Result<EditCommand> {
    if id == map.root_id {
        return Err(AppError::invalid("the primary root node cannot be moved"));
    }
    map.node(new_parent)?;
    if new_parent == id || map.is_descendant_of(new_parent, id) {
        return Err(AppError::invalid(
            "a node cannot be moved into its own descendant",
        ));
    }
    let old_parent = map
        .parent(id)
        .ok_or_else(|| AppError::invalid("node has no parent"))?;
    let old_index = map
        .children(old_parent)?
        .iter()
        .position(|child| *child == id)
        .ok_or_else(|| AppError::invalid("node is not attached to its parent"))?;
    let max_index = if old_parent == new_parent {
        map.children(new_parent)?.len().saturating_sub(1)
    } else {
        map.children(new_parent)?.len()
    };
    let new_index = new_index.min(max_index);
    if old_parent == new_parent && old_index == new_index {
        return Err(AppError::invalid("node is already at that position"));
    }
    Ok(EditCommand::Move {
        id,
        old_parent,
        old_index,
        new_parent,
        new_index,
    })
}

/// Place a subtree on a chosen side, keeping other automatic branches on
/// their displayed sides. A nested subtree first becomes a child of the root.
pub(crate) fn place_branch(
    map: &MindMap,
    id: Uuid,
    side: BranchSide,
    displayed: impl IntoIterator<Item = (Uuid, BranchSide)>,
) -> Result<Vec<EditCommand>> {
    let mut commands = Vec::new();
    if map.parent(id) != Some(map.root_id) {
        commands.push(move_node(map, id, map.root_id, map.root().children.len())?);
    }
    let siblings = displayed.into_iter().filter(|(other, _)| *other != id);
    for (branch, side) in siblings.chain(std::iter::once((id, side))) {
        let before = map.node(branch)?.branch_side;
        if before != Some(side) {
            commands.push(EditCommand::SetBranchSide {
                id: branch,
                before,
                after: Some(side),
            });
        }
    }
    Ok(commands)
}

/// Move a node up or down among its siblings.
pub fn reorder_sibling(map: &MindMap, id: Uuid, delta: isize) -> Result<Option<EditCommand>> {
    if id == map.root_id {
        return Ok(None);
    }
    let parent = map
        .parent(id)
        .ok_or_else(|| AppError::invalid("node has no parent"))?;
    let children = map.children(parent)?;
    let index = children
        .iter()
        .position(|child| *child == id)
        .ok_or_else(|| AppError::invalid("node is not attached to its parent"))?;
    let target = index as isize + delta;
    if target < 0 || target >= children.len() as isize {
        return Ok(None);
    }
    Ok(Some(move_node(map, id, parent, target as usize)?))
}

/// Build an insert command from a clipboard snapshot, with fresh ids.
pub fn paste_subtree(
    map: &MindMap,
    snapshot: &SubtreeSnapshot,
    parent: Uuid,
    index: Option<usize>,
) -> Result<EditCommand> {
    map.node(parent)?;
    if snapshot.nodes.is_empty() {
        return Err(AppError::invalid("clipboard is empty"));
    }
    let (root, nodes) = remap_snapshot(snapshot)?;
    let index = index.unwrap_or(map.children(parent)?.len());
    Ok(EditCommand::InsertSubtree {
        parent,
        index,
        root,
        nodes,
    })
}

/// Duplicate a subtree as a sibling of its original root.
pub fn duplicate_node(map: &MindMap, id: Uuid) -> Result<EditCommand> {
    if id == map.root_id {
        return Err(AppError::invalid(
            "duplicate the whole map from the home page",
        ));
    }
    let parent = map
        .parent(id)
        .ok_or_else(|| AppError::invalid("node has no parent"))?;
    let index = map
        .children(parent)?
        .iter()
        .position(|child| *child == id)
        .map(|position| position + 1)
        .ok_or_else(|| AppError::invalid("node is not attached to its parent"))?;
    let snapshot = map.subtree_snapshot(id)?;
    paste_subtree(map, &snapshot, parent, Some(index))
}

/// Duplicate all nodes under a selected parent at the end of its children.
pub fn duplicate_into(map: &MindMap, id: Uuid, parent: Uuid) -> Result<EditCommand> {
    let snapshot = map.subtree_snapshot(id)?;
    paste_subtree(map, &snapshot, parent, None)
}

/// Remap a snapshot to fresh ids. The returned nodes preserve internal order.
pub fn remap_snapshot(snapshot: &SubtreeSnapshot) -> Result<(Uuid, Vec<Node>)> {
    let mut mapping: HashMap<Uuid, Uuid> = HashMap::with_capacity(snapshot.nodes.len());
    for node in &snapshot.nodes {
        mapping.insert(node.id, Uuid::new_v4());
    }
    let root = *mapping
        .get(&snapshot.root)
        .ok_or_else(|| AppError::invalid("clipboard root is missing from snapshot"))?;
    let mut nodes = Vec::with_capacity(snapshot.nodes.len());
    for node in &snapshot.nodes {
        let mut copy = node.clone();
        copy.id = *mapping
            .get(&node.id)
            .ok_or_else(|| AppError::invalid("missing id mapping"))?;
        copy.parent_id = node
            .parent_id
            .and_then(|parent| mapping.get(&parent).copied());
        if node.id == snapshot.root {
            copy.parent_id = None;
        }
        copy.children = node
            .children
            .iter()
            .filter_map(|child| mapping.get(child).copied())
            .collect();
        // Generated copies always inherit from their new parent initially.
        copy.style.inherit_color = true;
        nodes.push(copy);
    }
    Ok((root, nodes))
}

/// Reveal ancestors of a node.
pub fn reveal_ancestors(map: &MindMap, id: Uuid) -> Vec<EditCommand> {
    map.ancestors(id)
        .into_iter()
        .filter_map(|ancestor| {
            let node = map.get(ancestor)?;
            if node.collapsed {
                Some(EditCommand::SetCollapsed {
                    id: ancestor,
                    before: true,
                    after: false,
                })
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::history::History;
    use crate::domain::style::NamedColor;

    fn setup() -> (MindMap, Uuid, Uuid) {
        let mut map = MindMap::new("Test");
        let a = map.add_child_direct(map.root_id, "A").unwrap();
        let a1 = map.add_child_direct(a, "A1").unwrap();
        (map, a, a1)
    }

    #[test]
    fn create_and_delete_are_reversible() {
        let (mut map, a, _) = setup();
        let root = map.root_id;
        let mut history = History::new(100);
        let command = create_child(&map, a, "A2", None).unwrap();
        let new_id = match &command {
            EditCommand::CreateNode { node, .. } => node.id,
            _ => panic!(),
        };
        crate::commands::history::execute(&mut map, &mut history, "add", vec![command]).unwrap();
        assert!(map.contains(new_id));
        history.undo(&mut map).unwrap();
        assert!(!map.contains(new_id));
        history.redo(&mut map).unwrap();
        assert!(map.contains(new_id));
        history.undo(&mut map).unwrap();
        assert_eq!(map.root_id, root);
        assert!(map.validate().is_ok());
    }

    #[test]
    fn delete_snapshot_restores_order_and_description() {
        let (mut map, a, a1) = setup();
        let sibling = map.add_child_direct(a, "A2").unwrap();
        map.nodes.get_mut(&a1).unwrap().description = Some("notes".into());
        let mut history = History::new(10);
        let command = delete_node(&map, a1).unwrap();
        crate::commands::history::execute(&mut map, &mut history, "delete", vec![command]).unwrap();
        assert!(!map.contains(a1));
        assert_eq!(map.children(a).unwrap(), &[sibling]);
        history.undo(&mut map).unwrap();
        assert_eq!(map.children(a).unwrap(), &[a1, sibling]);
        assert_eq!(map.get(a1).unwrap().description.as_deref(), Some("notes"));
        map.validate().unwrap();
    }

    #[test]
    fn move_prevents_cycles() {
        let (map, a, a1) = setup();
        assert!(move_node(&map, a, a1, 0).is_err());
        assert!(move_node(&map, map.root_id, a, 0).is_err());
        let command = move_node(&map, a1, map.root_id, 0).unwrap();
        let mut map = map;
        command.apply(&mut map).unwrap();
        assert_eq!(map.parent(a1), Some(map.root_id));
        map.validate().unwrap();
    }

    #[test]
    fn reorder_within_parent() {
        let (mut map, a, _) = setup();
        let b = map.add_child_direct(map.root_id, "B").unwrap();
        let _ = (a, b);
        let a_id = map.children(map.root_id).unwrap()[0];
        let command = reorder_sibling(&map, a_id, 1).unwrap().unwrap();
        let mut history = History::new(10);
        crate::commands::history::execute(&mut map, &mut history, "reorder", vec![command])
            .unwrap();
        assert_eq!(map.children(map.root_id).unwrap()[1], a_id);
        history.undo(&mut map).unwrap();
        assert_eq!(map.children(map.root_id).unwrap()[0], a_id);
        map.validate().unwrap();
    }

    #[test]
    fn paste_remaps_ids_and_preserves_notes() {
        let (mut map, a, a1) = setup();
        map.nodes.get_mut(&a1).unwrap().description = Some("nested".into());
        let snapshot = map.subtree_snapshot(a).unwrap();
        let root = map.root_id;
        let command = paste_subtree(&map, &snapshot, root, None).unwrap();
        let mut history = History::new(10);
        let before = map.node_count();
        crate::commands::history::execute(&mut map, &mut history, "paste", vec![command]).unwrap();
        assert_eq!(map.node_count(), before + 2);
        let copied = map
            .children(root)
            .unwrap()
            .iter()
            .copied()
            .find(|id| *id != a)
            .unwrap();
        assert_eq!(map.get(copied).unwrap().title, "A");
        let copied_child = map.children(copied).unwrap()[0];
        assert_eq!(
            map.get(copied_child).unwrap().description.as_deref(),
            Some("nested")
        );
        map.validate().unwrap();
        history.undo(&mut map).unwrap();
        assert_eq!(map.node_count(), before);
        map.validate().unwrap();
    }

    #[test]
    fn duplicate_inserts_sibling() {
        let (mut map, a, _) = setup();
        let root = map.root_id;
        let command = duplicate_node(&map, a).unwrap();
        command.apply(&mut map).unwrap();
        let children = map.children(root).unwrap();
        assert_eq!(children.len(), 2);
        assert_eq!(map.get(children[1]).unwrap().title, "A");
        map.validate().unwrap();
    }

    #[test]
    fn style_and_fold_commands_are_reversible() {
        let (mut map, a, _) = setup();
        let mut history = History::new(10);
        let commands = set_color(
            &map,
            a,
            ColorSlot::Foreground,
            Some(NodeColor::Named(NamedColor::Red)),
            false,
        )
        .unwrap();
        crate::commands::history::execute(&mut map, &mut history, "color", commands).unwrap();
        assert_eq!(
            map.get(a).unwrap().style.foreground,
            Some(NodeColor::Named(NamedColor::Red))
        );
        history.undo(&mut map).unwrap();
        assert_ne!(
            map.get(a).unwrap().style.foreground,
            Some(NodeColor::Named(NamedColor::Red))
        );
        let fold = toggle_fold(&map, a).unwrap().unwrap();
        crate::commands::history::execute(&mut map, &mut history, "fold", vec![fold]).unwrap();
        assert!(map.get(a).unwrap().collapsed);
        history.undo(&mut map).unwrap();
        assert!(!map.get(a).unwrap().collapsed);
    }

    #[test]
    fn branches_can_be_recolored() {
        let (mut map, a, a1) = setup();
        let commands =
            set_branch_color(&map, a, Some(NodeColor::Named(NamedColor::Purple))).unwrap();
        for command in &commands {
            command.apply(&mut map).unwrap();
        }
        assert_eq!(
            map.get(a).unwrap().style.foreground,
            Some(NodeColor::Named(NamedColor::Purple))
        );
        assert_eq!(
            map.get(a1).unwrap().style.foreground,
            Some(NodeColor::Named(NamedColor::Purple))
        );
    }

    #[test]
    fn commands_fail_cleanly_on_stale_deletes() {
        let (mut map, a, _) = setup();
        let command = delete_node(&map, a).unwrap();
        let _ = map.add_child_direct(a, "new").unwrap();
        let err = command.apply(&mut map).unwrap_err().to_string();
        assert!(err.contains("subtree changed"));
        assert!(map.contains(a));
    }

    #[test]
    fn expand_to_depth_builds_fold_commands() {
        let (map, a, _) = setup();
        let commands = expand_to_depth(&map, 1);
        assert!(commands.iter().any(|c| matches!(
            c,
            EditCommand::SetCollapsed { id, after: true, .. } if *id == a
        )));
    }

    #[test]
    fn execution_rolls_back_on_failure() {
        let (mut map, a, _) = setup();
        let root = map.root_id;
        let title = edit_title(&map, a, "Renamed").unwrap().unwrap();
        let bad_move = EditCommand::Move {
            id: a,
            old_parent: root,
            old_index: 0,
            new_parent: a,
            new_index: 0,
        };
        let mut history = History::new(10);
        let err =
            crate::commands::history::execute(&mut map, &mut history, "bad", vec![title, bad_move])
                .unwrap_err();
        assert!(!err.to_string().is_empty());
        assert_eq!(map.get(a).unwrap().title, "A");
        assert!(history.is_empty());
    }

    #[test]
    fn invalid_commands_are_rejected() {
        let (mut map, a, a1) = setup();
        let root = map.root_id;
        // CreateNode validation.
        let mut child_node = Node::new("Has children");
        child_node.children.push(Uuid::new_v4());
        let bad_create = EditCommand::CreateNode {
            parent: root,
            index: 0,
            node: child_node,
        };
        assert!(bad_create.apply(&mut map).is_err());
        let missing_parent = EditCommand::CreateNode {
            parent: Uuid::new_v4(),
            index: 0,
            node: Node::new("No parent"),
        };
        assert!(missing_parent.apply(&mut map).is_err());

        // Root deletion is always invalid.
        assert!(delete_node(&map, root).is_err());
        let snapshot = map.subtree_snapshot(a1).unwrap();
        let bad_root_delete = EditCommand::DeleteSubtree {
            parent: root,
            index: 0,
            root,
            nodes: snapshot.nodes.clone(),
        };
        assert!(bad_root_delete.apply(&mut map).is_err());
        let bad_snapshot = EditCommand::DeleteSubtree {
            parent: root,
            index: 0,
            root: a1,
            nodes: Vec::new(),
        };
        assert!(bad_snapshot.apply(&mut map).is_err());
        let wrong_parent = EditCommand::DeleteSubtree {
            parent: root,
            index: 0,
            root: a1,
            nodes: snapshot.nodes.clone(),
        };
        assert!(wrong_parent.apply(&mut map).is_err());

        // Invalid subtree insert snapshots.
        let mut snapshot = map.subtree_snapshot(a1).unwrap();
        snapshot.nodes.clear();
        assert!(paste_subtree(&map, &snapshot, root, None).is_err());
        let mut snapshot = map.subtree_snapshot(a1).unwrap();
        snapshot.root = Uuid::new_v4();
        assert!(paste_subtree(&map, &snapshot, root, None).is_err());
        let mut snapshot = map.subtree_snapshot(a1).unwrap();
        snapshot.nodes[0].children.push(Uuid::new_v4());
        assert!(paste_subtree(&map, &snapshot, root, None).is_ok());

        // Move validation: root, stale parent, stale index, missing target.
        assert!(move_node(&map, root, a, 0).is_err());
        let stale = EditCommand::Move {
            id: a1,
            old_parent: Uuid::new_v4(),
            old_index: 0,
            new_parent: root,
            new_index: 0,
        };
        assert!(stale.apply(&mut map).is_err());
        let stale_index = EditCommand::Move {
            id: a1,
            old_parent: a,
            old_index: 9,
            new_parent: root,
            new_index: 0,
        };
        assert!(stale_index.apply(&mut map).is_err());
        let missing_target = EditCommand::Move {
            id: a1,
            old_parent: a,
            old_index: 0,
            new_parent: Uuid::new_v4(),
            new_index: 0,
        };
        assert!(missing_target.apply(&mut map).is_err());

        // Same-position moves and sibling edges.
        assert!(move_node(&map, a1, a, 0).is_err());
        assert!(reorder_sibling(&map, root, 1).unwrap().is_none());
        assert!(reorder_sibling(&map, a, -1).unwrap().is_none());
        assert!(reorder_sibling(&map, a, 1).unwrap().is_none());
        assert!(duplicate_node(&map, root).is_err());
        assert!(create_sibling(&map, root, "Root sibling").is_err());

        let mut empty = SubtreeSnapshot {
            root: a1,
            nodes: Vec::new(),
        };
        empty.nodes.clear();
        assert!(paste_subtree(&map, &empty, root, None).is_err());
    }

    #[test]
    fn command_labels_and_style_helpers() {
        let (mut map, a, a1) = setup();
        let root = map.root_id;
        let create = create_child(&map, root, "Colored", None).unwrap();
        assert_eq!(create.label(), "create node");
        assert!(create.created_node_id().is_some());
        // Root children receive an automatic branch color.
        if let EditCommand::CreateNode { node, .. } = &create {
            assert!(node.style.foreground.is_some());
        }
        let _ = a;

        assert_eq!(
            create_sibling(&map, a1, "  ",).unwrap().label(),
            "create node"
        );
        let rename = edit_title(&map, a1, "Renamed").unwrap().unwrap();
        assert_eq!(rename.label(), "edit title");
        rename.apply(&mut map).unwrap();
        assert!(edit_title(&map, a1, "Renamed").unwrap().is_none());
        let notes = edit_description(&map, a1, Some("notes".into()))
            .unwrap()
            .unwrap();
        assert_eq!(notes.label(), "edit description");
        let colored = NodeStyle {
            foreground: Some(NodeColor::Named(NamedColor::Magenta)),
            ..NodeStyle::default()
        };
        let style = set_node_style(&map, a1, colored.clone()).unwrap().unwrap();
        assert_eq!(style.label(), "change color");
        style.apply(&mut map).unwrap();
        assert!(set_node_style(&map, a1, colored).unwrap().is_none());
        let fold = toggle_fold(&map, a).unwrap().unwrap();
        assert_eq!(fold.label(), "fold");
        let move_cmd = move_node(&map, a1, root, 0).unwrap();
        assert_eq!(move_cmd.label(), "move node");
        let delete = delete_node(&map, a1).unwrap();
        assert_eq!(delete.label(), "delete node");
        let snapshot = map.subtree_snapshot(a1).unwrap();
        let paste = paste_subtree(&map, &snapshot, root, None).unwrap();
        assert_eq!(paste.label(), "paste subtree");
        assert!(paste.created_node_id().is_none());

        // Every colour slot can be set and cycles in both directions.
        for slot in [
            ColorSlot::Foreground,
            ColorSlot::Background,
            ColorSlot::Border,
            ColorSlot::Connection,
        ] {
            assert_eq!(slot.next().previous(), slot);
            map.nodes.get_mut(&a1).unwrap().style = NodeStyle::default();
            let commands = set_color(
                &map,
                a1,
                slot,
                Some(NodeColor::Named(NamedColor::Magenta)),
                false,
            )
            .unwrap();
            assert!(!commands.is_empty());
        }
        let branch = set_color(
            &map,
            a,
            ColorSlot::Foreground,
            Some(NodeColor::Named(NamedColor::Cyan)),
            true,
        )
        .unwrap();
        assert!(branch.len() >= 2);

        // Reveal ancestors produces fold commands when needed.
        map.set_collapsed(a, true);
        let reveal = reveal_ancestors(&map, a1);
        assert!(reveal
            .iter()
            .any(|command| matches!(command, EditCommand::SetCollapsed { after: false, .. })));
        assert!(duplicate_into(&map, a1, root).is_ok());
        let mut history = History::new(10);
        let duplicate = duplicate_into(&map, a1, root).unwrap();
        crate::commands::history::execute(&mut map, &mut history, "duplicate", vec![duplicate])
            .unwrap();
        assert!(map.node_count() >= 4);
    }
}
