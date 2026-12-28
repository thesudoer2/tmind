//! Size-independent mind-map layout engine.
//!
//! A [`NodeSizer`] supplies node dimensions and wrapped title lines. The same
//! engine therefore drives both the terminal (cell units) and SVG (pixel
//! units) renderers, satisfying the shared-layout architecture.

use super::geometry::{CellRect, Side};
use crate::domain::{BranchSide, LayoutKind, MindMap, Node};
use std::collections::HashMap;
use uuid::Uuid;

/// Measurement context for one visible node.
#[derive(Debug, Clone, Copy)]
pub struct MeasureContext {
    pub visible_children: usize,
    pub hidden_count: usize,
}

/// A node measurement in the sizer's units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasuredNode {
    pub width: u32,
    pub height: u32,
    pub title_lines: Vec<String>,
}

/// Converts a node into physical dimensions.
pub trait NodeSizer {
    fn measure(&self, node: &Node, context: MeasureContext) -> MeasuredNode;
    fn horizontal_gap(&self) -> u32;
    fn vertical_gap(&self) -> u32;
    fn margin(&self) -> u32 {
        2
    }
}

/// A positioned visible node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutNode {
    pub id: Uuid,
    pub rect: CellRect,
    pub side: Side,
    pub depth: usize,
    pub title_lines: Vec<String>,
    pub fold_text: Option<String>,
    pub has_description: bool,
    pub hidden_count: usize,
    pub has_children: bool,
    pub collapsed: bool,
}

impl LayoutNode {
    /// Precisely located clickable regions inside the node box.
    pub fn regions(&self) -> NodeRegions {
        let inner_x = self.rect.x + 2;
        let meta_y = self.rect.y + 1 + self.title_lines.len() as i32;
        let mut cursor = inner_x;
        let fold = self.fold_text.as_ref().map(|text| {
            let width = crate::text::display_width(text).max(1) as u32;
            let rect = CellRect::new(cursor, meta_y, width, 1);
            cursor += width as i32 + 1;
            rect
        });
        let desc = if self.has_description {
            let rect = CellRect::new(cursor, meta_y, 1, 1);
            cursor += 2;
            Some(rect)
        } else {
            None
        };
        let _ = cursor;
        let color = Some(CellRect::new(
            (self.rect.x + self.rect.w as i32 - 3).max(self.rect.x + 1),
            meta_y,
            1,
            1,
        ));
        NodeRegions {
            body: self.rect,
            fold,
            desc,
            color,
        }
    }

    pub fn meta_row(&self) -> i32 {
        self.rect.y + 1 + self.title_lines.len() as i32
    }
}

/// Clickable regions of a node box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeRegions {
    pub body: CellRect,
    pub fold: Option<CellRect>,
    pub desc: Option<CellRect>,
    pub color: Option<CellRect>,
}

impl NodeRegions {
    pub fn indicator_at(&self, x: i32, y: i32) -> Option<NodeIndicator> {
        if let Some(fold) = self.fold {
            if fold.contains(x, y) {
                return Some(NodeIndicator::Fold);
            }
        }
        if let Some(desc) = self.desc {
            if desc.contains(x, y) {
                return Some(NodeIndicator::Description);
            }
        }
        if let Some(color) = self.color {
            if color.contains(x, y) {
                return Some(NodeIndicator::Color);
            }
        }
        None
    }
}

/// A small marker inside a node's meta row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeIndicator {
    Fold,
    Description,
    Color,
}

/// An orthogonal parent-child connector as a polyline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutConnection {
    pub parent: Uuid,
    pub child: Uuid,
    pub points: Vec<(i32, i32)>,
    pub side: Side,
}

impl LayoutConnection {
    pub fn start(&self) -> (i32, i32) {
        self.points.first().copied().unwrap_or((0, 0))
    }

    pub fn end(&self) -> (i32, i32) {
        self.points.last().copied().unwrap_or((0, 0))
    }
}

/// The complete computed layout.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layout {
    pub nodes: HashMap<Uuid, LayoutNode>,
    pub order: Vec<Uuid>,
    pub connections: Vec<LayoutConnection>,
    pub bounds: CellRect,
    pub root: Uuid,
}

impl Layout {
    pub fn get(&self, id: Uuid) -> Option<&LayoutNode> {
        self.nodes.get(&id)
    }

    pub fn node_at(&self, x: i32, y: i32) -> Option<&LayoutNode> {
        // Nodes never overlap by construction. Searching the visible order in
        // reverse matches visual stacking (children are drawn after parents).
        self.order
            .iter()
            .rev()
            .filter_map(|id| self.nodes.get(id))
            .find(|node| node.rect.contains(x, y))
    }

    pub fn region_at(
        &self,
        x: i32,
        y: i32,
    ) -> Option<(&LayoutNode, NodeRegions, Option<NodeIndicator>)> {
        let node = self.node_at(x, y)?;
        let regions = node.regions();
        let indicator = regions.indicator_at(x, y);
        Some((node, regions, indicator))
    }

    pub fn visible_node_ids(&self) -> &[Uuid] {
        &self.order
    }
}

/// Compute a folding-aware layout.
pub fn compute_layout(map: &MindMap, kind: LayoutKind, sizer: &dyn NodeSizer) -> Layout {
    let mut engine = Engine::new(map, kind, sizer);
    engine.run()
}

struct Engine<'a> {
    map: &'a MindMap,
    kind: LayoutKind,
    sizer: &'a dyn NodeSizer,
    measured: HashMap<Uuid, MeasuredNode>,
    heights: HashMap<Uuid, u32>,
    widths: HashMap<Uuid, u32>,
    shapes: HashMap<Uuid, LayoutNode>,
    order: Vec<Uuid>,
}

impl<'a> Engine<'a> {
    fn new(map: &'a MindMap, kind: LayoutKind, sizer: &'a dyn NodeSizer) -> Self {
        Self {
            map,
            kind,
            sizer,
            measured: HashMap::new(),
            heights: HashMap::new(),
            widths: HashMap::new(),
            shapes: HashMap::new(),
            order: Vec::new(),
        }
    }

    fn run(&mut self) -> Layout {
        if !self.map.contains(self.map.root_id) {
            return Layout {
                root: self.map.root_id,
                ..Layout::default()
            };
        }
        self.measure_visible(self.map.root_id, 0);
        if !self.measured.contains_key(&self.map.root_id) {
            return Layout {
                root: self.map.root_id,
                ..Layout::default()
            };
        }
        self.compute_extents(self.map.root_id);

        let root_measure = self
            .measured
            .get(&self.map.root_id)
            .cloned()
            .unwrap_or(MeasuredNode {
                width: 10,
                height: 3,
                title_lines: vec![String::new()],
            });
        let root_center_y = root_measure.height as i32 / 2;
        let root_center_x = root_measure.width as i32 / 2;

        match self.kind {
            LayoutKind::TopToBottom => {
                self.place_vertical(self.map.root_id, root_center_x, 0);
            }
            LayoutKind::Balanced => {
                self.place_balanced_root(&root_measure);
            }
            LayoutKind::LeftToRight => {
                self.place_horizontal_root(&root_measure, false);
            }
            LayoutKind::RightToLeft => {
                self.place_horizontal_root(&root_measure, true);
            }
        }

        self.finish(root_center_x, root_center_y)
    }

    fn measure_visible(&mut self, id: Uuid, depth: usize) {
        let Some(node) = self.map.get(id) else {
            return;
        };
        let visible_children = if node.collapsed {
            0
        } else {
            node.children.len()
        };
        let hidden_count = if node.collapsed {
            self.map.descendant_count(id)
        } else {
            0
        };
        let measured = self.sizer.measure(
            node,
            MeasureContext {
                visible_children,
                hidden_count,
            },
        );
        let measured = MeasuredNode {
            width: measured.width.max(3),
            height: measured.height.max(1),
            title_lines: if measured.title_lines.is_empty() {
                vec![String::new()]
            } else {
                measured.title_lines
            },
        };
        self.measured.insert(id, measured.clone());
        self.shapes.insert(
            id,
            LayoutNode {
                id,
                rect: CellRect::new(0, 0, measured.width, measured.height),
                side: Side::Right,
                depth,
                title_lines: measured.title_lines.clone(),
                fold_text: node.fold_label(hidden_count),
                has_description: node.has_description(),
                hidden_count,
                has_children: !node.children.is_empty(),
                collapsed: node.collapsed,
            },
        );
        self.order.push(id);
        if !node.collapsed {
            let children = node.children.clone();
            for child in children {
                self.measure_visible(child, depth + 1);
            }
        }
    }

    fn compute_extents(&mut self, id: Uuid) {
        let Some(node) = self.map.get(id) else {
            return;
        };
        let measured = match self.measured.get(&id) {
            Some(measured) => measured.clone(),
            None => return,
        };
        let children: Vec<Uuid> = if node.collapsed {
            Vec::new()
        } else {
            node.children
                .iter()
                .copied()
                .filter(|child| self.measured.contains_key(child))
                .collect()
        };
        for child in &children {
            self.compute_extents(*child);
        }
        match self.kind {
            LayoutKind::TopToBottom => {
                let mut width = 0u32;
                for (index, child) in children.iter().enumerate() {
                    if index > 0 {
                        width = width.saturating_add(self.sizer.horizontal_gap());
                    }
                    width = width.saturating_add(self.widths.get(child).copied().unwrap_or(3));
                }
                let width = width.max(measured.width);
                self.widths.insert(id, width);
                self.heights.insert(id, measured.height);
            }
            _ => {
                let mut height = 0u32;
                for (index, child) in children.iter().enumerate() {
                    if index > 0 {
                        height = height.saturating_add(self.sizer.vertical_gap());
                    }
                    height = height.saturating_add(self.heights.get(child).copied().unwrap_or(1));
                }
                let height = height.max(measured.height);
                self.heights.insert(id, height);
                self.widths.insert(id, measured.width);
            }
        }
    }

    fn place_horizontal_root(&mut self, root: &MeasuredNode, left: bool) {
        let root_id = self.map.root_id;
        if let Some(shape) = self.shapes.get_mut(&root_id) {
            shape.rect = CellRect::new(0, 0, root.width, root.height);
            shape.side = if left { Side::Left } else { Side::Right };
        }
        let children = self.visible_children(root_id);
        if children.is_empty() {
            return;
        }
        let total: u32 = children
            .iter()
            .map(|id| self.heights.get(id).copied().unwrap_or(1))
            .sum::<u32>()
            + self.sizer.vertical_gap() * (children.len() as u32 - 1);
        let mut start_center = root.height as i32 / 2 - total as i32 / 2;
        for child in children {
            let child_height = self.heights.get(&child).copied().unwrap_or(1);
            let center = start_center + child_height as i32 / 2;
            let child_width = self.measured.get(&child).map(|m| m.width).unwrap_or(10);
            let x = if left {
                -(self.sizer.horizontal_gap() as i32) - child_width as i32
            } else {
                root.width as i32 + self.sizer.horizontal_gap() as i32
            };
            self.place_horizontal(
                child,
                x,
                center,
                if left { Side::Left } else { Side::Right },
            );
            start_center += child_height as i32 + self.sizer.vertical_gap() as i32;
        }
    }

    fn place_balanced_root(&mut self, root: &MeasuredNode) {
        let root_id = self.map.root_id;
        if let Some(shape) = self.shapes.get_mut(&root_id) {
            shape.rect = CellRect::new(0, 0, root.width, root.height);
            shape.side = Side::Right;
        }
        let children = self.visible_children(root_id);
        if children.is_empty() {
            return;
        }
        let mut left = Vec::new();
        let mut right = Vec::new();
        let mut left_height = 0u32;
        let mut right_height = 0u32;
        // Reserve space for explicit choices before assigning automatic branches.
        // Including one trailing gap on both sides preserves the usual height comparison.
        let height = |id: &Uuid| self.heights[id].saturating_add(self.sizer.vertical_gap());
        let preferred = |id: &Uuid| self.map.nodes[id].branch_side;
        for child in &children {
            match preferred(child) {
                Some(BranchSide::Left) => left_height = left_height.saturating_add(height(child)),
                Some(BranchSide::Right) => {
                    right_height = right_height.saturating_add(height(child))
                }
                None => {}
            }
        }
        for child in children {
            match preferred(&child) {
                Some(BranchSide::Left) => left.push(child),
                Some(BranchSide::Right) => right.push(child),
                None if left_height <= right_height => {
                    left.push(child);
                    left_height = left_height.saturating_add(height(&child));
                }
                None => {
                    right.push(child);
                    right_height = right_height.saturating_add(height(&child));
                }
            }
        }
        self.place_side(&left, root, true);
        self.place_side(&right, root, false);
    }

    fn place_side(&mut self, children: &[Uuid], root: &MeasuredNode, left: bool) {
        if children.is_empty() {
            return;
        }
        let total: u32 = children
            .iter()
            .map(|id| self.heights.get(id).copied().unwrap_or(1))
            .sum::<u32>()
            + self.sizer.vertical_gap() * (children.len() as u32 - 1);
        let mut center = root.height as i32 / 2 - total as i32 / 2;
        for child in children {
            let child_height = self.heights.get(child).copied().unwrap_or(1);
            let child_width = self.measured.get(child).map(|m| m.width).unwrap_or(10);
            let x = if left {
                -(self.sizer.horizontal_gap() as i32) - child_width as i32
            } else {
                root.width as i32 + self.sizer.horizontal_gap() as i32
            };
            self.place_horizontal(
                *child,
                x,
                center + child_height as i32 / 2,
                if left { Side::Left } else { Side::Right },
            );
            center += child_height as i32 + self.sizer.vertical_gap() as i32;
        }
    }

    fn place_horizontal(&mut self, id: Uuid, x: i32, center_y: i32, side: Side) {
        let Some(measured) = self.measured.get(&id).cloned() else {
            return;
        };
        let top = center_y - measured.height as i32 / 2;
        if let Some(shape) = self.shapes.get_mut(&id) {
            shape.rect = CellRect::new(x, top, measured.width, measured.height);
            shape.side = side;
        }
        let children = self.visible_children(id);
        if children.is_empty() {
            return;
        }
        let total: u32 = children
            .iter()
            .map(|child| self.heights.get(child).copied().unwrap_or(1))
            .sum::<u32>()
            + self.sizer.vertical_gap() * (children.len() as u32 - 1);
        let mut center = center_y - total as i32 / 2;
        for child in children {
            let child_height = self.heights.get(&child).copied().unwrap_or(1);
            let child_width = self.measured.get(&child).map(|m| m.width).unwrap_or(10);
            let child_x = if side.is_left() {
                x - self.sizer.horizontal_gap() as i32 - child_width as i32
            } else {
                x + measured.width as i32 + self.sizer.horizontal_gap() as i32
            };
            self.place_horizontal(child, child_x, center + child_height as i32 / 2, side);
            center += child_height as i32 + self.sizer.vertical_gap() as i32;
        }
    }

    fn place_vertical(&mut self, id: Uuid, center_x: i32, y: i32) {
        let Some(measured) = self.measured.get(&id).cloned() else {
            return;
        };
        let left = center_x - measured.width as i32 / 2;
        if let Some(shape) = self.shapes.get_mut(&id) {
            shape.rect = CellRect::new(left, y, measured.width, measured.height);
            shape.side = Side::Bottom;
        }
        let children = self.visible_children(id);
        if children.is_empty() {
            return;
        }
        let total: u32 = children
            .iter()
            .map(|child| self.widths.get(child).copied().unwrap_or(3))
            .sum::<u32>()
            + self.sizer.horizontal_gap() * (children.len() as u32 - 1);
        let mut cursor = center_x - total as i32 / 2;
        for child in children {
            let child_width = self.widths.get(&child).copied().unwrap_or(3);
            let child_center_x = cursor + child_width as i32 / 2;
            self.place_vertical(
                child,
                child_center_x,
                y + measured.height as i32 + self.sizer.vertical_gap() as i32,
            );
            cursor += child_width as i32 + self.sizer.horizontal_gap() as i32;
        }
    }

    fn visible_children(&self, id: Uuid) -> Vec<Uuid> {
        self.map
            .get(id)
            .filter(|node| !node.collapsed)
            .map(|node| {
                node.children
                    .iter()
                    .copied()
                    .filter(|child| self.measured.contains_key(child))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn finish(&mut self, root_center_x: i32, root_center_y: i32) -> Layout {
        let margin = self.sizer.margin().max(1) as i32;
        if self.shapes.is_empty() {
            return Layout {
                root: self.map.root_id,
                ..Layout::default()
            };
        }
        let min_x = self
            .shapes
            .values()
            .map(|shape| shape.rect.x)
            .min()
            .unwrap_or(0);
        let min_y = self
            .shapes
            .values()
            .map(|shape| shape.rect.y)
            .min()
            .unwrap_or(0);
        let max_x = self
            .shapes
            .values()
            .map(|shape| shape.rect.right())
            .max()
            .unwrap_or(1);
        let max_y = self
            .shapes
            .values()
            .map(|shape| shape.rect.bottom())
            .max()
            .unwrap_or(1);
        let offset_x = margin - min_x;
        let offset_y = margin - min_y;
        for shape in self.shapes.values_mut() {
            shape.rect.x += offset_x;
            shape.rect.y += offset_y;
        }
        let bounds = CellRect::new(
            0,
            0,
            (max_x - min_x) as u32 + margin as u32 * 2,
            (max_y - min_y) as u32 + margin as u32 * 2,
        );
        let mut connections = Vec::new();
        for id in &self.order {
            let Some(node) = self.map.get(*id) else {
                continue;
            };
            if node.collapsed {
                continue;
            }
            let Some(parent_shape) = self.shapes.get(id) else {
                continue;
            };
            for child in &node.children {
                let (Some(child_shape), Some(child_node)) =
                    (self.shapes.get(child), self.map.get(*child))
                else {
                    continue;
                };
                let _ = child_node;
                if self.map.get(*id).map(|n| n.collapsed).unwrap_or(false) {
                    continue;
                }
                let side = child_shape.side;
                // Connections from root are colored by the child's branch but
                // follow the side assigned to the child.
                let points = if side == Side::Bottom || self.kind == LayoutKind::TopToBottom {
                    let start = (parent_shape.rect.center_x(), parent_shape.rect.bottom());
                    let end = (child_shape.rect.center_x(), child_shape.rect.y);
                    let mid_y = (start.1 + end.1) / 2;
                    dedup(vec![start, (start.0, mid_y), (end.0, mid_y), end])
                } else {
                    let start = if side.is_left() {
                        (parent_shape.rect.x - 1, parent_shape.rect.center_y())
                    } else {
                        (parent_shape.rect.right(), parent_shape.rect.center_y())
                    };
                    let end = if side.is_left() {
                        (child_shape.rect.right(), child_shape.rect.center_y())
                    } else {
                        (child_shape.rect.x, child_shape.rect.center_y())
                    };
                    let mid_x = (start.0 + end.0) / 2;
                    dedup(vec![start, (mid_x, start.1), (mid_x, end.1), end])
                };
                connections.push(LayoutConnection {
                    parent: *id,
                    child: *child,
                    points,
                    side,
                });
            }
        }
        let root_center = self
            .shapes
            .get(&self.map.root_id)
            .map(|shape| shape.rect.center())
            .unwrap_or((root_center_x + offset_x, root_center_y + offset_y));
        let _ = root_center;
        Layout {
            nodes: std::mem::take(&mut self.shapes),
            order: std::mem::take(&mut self.order),
            connections,
            bounds,
            root: self.map.root_id,
        }
    }
}

fn dedup(points: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::with_capacity(points.len());
    for point in points {
        if out.last().copied() != Some(point) {
            out.push(point);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{MindMap, Node};

    struct TestSizer;

    impl NodeSizer for TestSizer {
        fn measure(&self, node: &Node, _context: MeasureContext) -> MeasuredNode {
            let lines = crate::text::wrap_text(&node.title, 16, 3);
            let width = lines
                .iter()
                .map(|line| crate::text::display_width(line))
                .max()
                .unwrap_or(10) as u32
                + 6;
            MeasuredNode {
                width: width.max(12),
                height: lines.len() as u32 + 3,
                title_lines: lines,
            }
        }

        fn horizontal_gap(&self) -> u32 {
            5
        }

        fn vertical_gap(&self) -> u32 {
            1
        }
    }

    fn sample(kind: LayoutKind) -> MindMap {
        let mut map = MindMap::new("Layout");
        map.layout = kind;
        let a = map
            .add_child_direct(map.root_id, "Alpha with a long title")
            .unwrap();
        let b = map.add_child_direct(map.root_id, "Beta").unwrap();
        let c = map.add_child_direct(map.root_id, "Gamma").unwrap();
        map.add_child_direct(a, "A1").unwrap();
        map.add_child_direct(a, "A2").unwrap();
        map.add_child_direct(b, "B1").unwrap();
        map.add_child_direct(c, "C1").unwrap();
        map
    }

    #[test]
    fn visible_layout_has_no_overlap() {
        for kind in LayoutKind::ALL {
            let map = sample(kind);
            let layout = compute_layout(&map, kind, &TestSizer);
            let nodes: Vec<_> = layout.nodes.values().collect();
            for (index, a) in nodes.iter().enumerate() {
                for b in nodes.iter().skip(index + 1) {
                    assert!(
                        !a.rect.intersects(&b.rect),
                        "{kind:?}: {:?} overlaps {:?}",
                        a.rect,
                        b.rect
                    );
                }
            }
            assert_eq!(layout.order.len(), map.visible_node_count());
        }
    }

    #[test]
    fn balanced_uses_both_sides_of_root() {
        let map = sample(LayoutKind::Balanced);
        let layout = compute_layout(&map, LayoutKind::Balanced, &TestSizer);
        let root = layout.get(map.root_id).unwrap();
        let left = layout
            .nodes
            .values()
            .filter(|n| n.rect.right() <= root.rect.x)
            .count();
        let right = layout
            .nodes
            .values()
            .filter(|n| n.rect.x >= root.rect.right())
            .count();
        assert!(left > 0, "expected left branches");
        assert!(right > 0, "expected right branches");
    }

    #[test]
    fn collapsed_nodes_are_hidden() {
        let mut map = sample(LayoutKind::Balanced);
        let a = map.children(map.root_id).unwrap()[0];
        map.nodes.get_mut(&a).unwrap().collapsed = true;
        let layout = compute_layout(&map, LayoutKind::Balanced, &TestSizer);
        assert!(layout.get(a).is_some());
        assert_eq!(layout.order.len(), 6);
        assert!(!layout.order.iter().any(|id| map.is_descendant_of(*id, a)));
        let node = layout.get(a).unwrap();
        assert_eq!(node.fold_text.as_deref(), Some("[+2]"));
    }

    #[test]
    fn top_to_bottom_places_children_below() {
        let map = sample(LayoutKind::TopToBottom);
        let layout = compute_layout(&map, LayoutKind::TopToBottom, &TestSizer);
        let root = layout.get(map.root_id).unwrap();
        for node in layout.nodes.values().filter(|n| n.id != map.root_id) {
            assert!(node.rect.y >= root.rect.bottom());
        }
    }

    #[test]
    fn bounds_contain_every_node() {
        let map = sample(LayoutKind::Balanced);
        let layout = compute_layout(&map, LayoutKind::Balanced, &TestSizer);
        for node in layout.nodes.values() {
            assert!(node.rect.x >= layout.bounds.x);
            assert!(node.rect.y >= layout.bounds.y);
            assert!(node.rect.right() <= layout.bounds.right());
            assert!(node.rect.bottom() <= layout.bounds.bottom());
        }
    }

    #[test]
    fn connection_endpoints_touch_nodes() {
        let map = sample(LayoutKind::Balanced);
        let layout = compute_layout(&map, LayoutKind::Balanced, &TestSizer);
        assert_eq!(
            layout.connections.len(),
            map.visible_node_count().saturating_sub(1)
        );
        for connection in &layout.connections {
            let parent = layout.get(connection.parent).unwrap();
            let child = layout.get(connection.child).unwrap();
            let start = connection.start();
            let end = connection.end();
            assert!(
                start.0 == parent.rect.x - 1
                    || start.0 == parent.rect.right()
                    || start.1 == parent.rect.bottom()
            );
            assert!(end.0 == child.rect.x || end.0 == child.rect.right() || end.1 == child.rect.y);
        }
    }

    #[test]
    fn small_maps_never_overlap_root() {
        let mut map = MindMap::new("One branch");
        map.add_child_direct(map.root_id, "Only").unwrap();
        let layout = compute_layout(&map, LayoutKind::Balanced, &TestSizer);
        assert_eq!(layout.order.len(), 2);
        let root = layout.get(map.root_id).unwrap();
        let child = layout.nodes.values().find(|n| n.id != map.root_id).unwrap();
        assert!(!root.rect.intersects(&child.rect));
    }

    #[test]
    fn hit_testing_finds_nodes_and_indicators() {
        let mut map = sample(LayoutKind::LeftToRight);
        let a = map.children(map.root_id).unwrap()[0];
        map.nodes.get_mut(&a).unwrap().collapsed = true;
        let layout = compute_layout(&map, LayoutKind::LeftToRight, &TestSizer);
        let node = layout.get(a).unwrap();
        assert_eq!(
            layout
                .node_at(node.rect.center_x(), node.rect.center_y())
                .map(|n| n.id),
            Some(a)
        );
        let regions = node.regions();
        let fold = regions.fold.unwrap();
        assert_eq!(
            regions.indicator_at(fold.center_x(), fold.center_y()),
            Some(NodeIndicator::Fold)
        );
    }
}
