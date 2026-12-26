//! Spatial keyboard navigation between visible nodes.

use super::engine::Layout;
use super::geometry::{CellRect, Direction, Side};
use uuid::Uuid;

/// Follow the tree along its growth axis and move between neighbors across it.
pub fn find_in_direction(layout: &Layout, current: Uuid, direction: Direction) -> Option<Uuid> {
    let node = layout.get(current)?;
    let vertical = node.side == Side::Bottom;
    let (dx, dy) = direction.delta();
    let across = if vertical { dx } else { dy };
    let position = |rect: &CellRect| {
        if vertical {
            rect.center_x()
        } else {
            rect.center_y()
        }
    };
    let origin = position(&node.rect);

    if across != 0 {
        // Stay in the same column (or row), even with different title widths.
        return layout
            .order
            .iter()
            .filter_map(|id| layout.get(*id))
            .filter(|other| other.depth == node.depth && other.side == node.side)
            .filter_map(|other| {
                let distance = (position(&other.rect) - origin) * across;
                (distance > 0).then_some((distance, other.id))
            })
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, id)| id);
    }

    let outward = match direction {
        Direction::Left => Some(Side::Left),
        Direction::Right => Some(Side::Right),
        Direction::Down => Some(Side::Bottom),
        Direction::Up => None,
    };
    if current != layout.root && outward != Some(node.side) {
        return layout
            .connections
            .iter()
            .find(|edge| edge.child == current)
            .map(|edge| edge.parent);
    }

    // The connections follow map order, so equally aligned children keep a
    // stable tie break. Folded descendants have no visible connections.
    layout
        .connections
        .iter()
        .filter(|edge| edge.parent == current && Some(edge.side) == outward)
        .filter_map(|edge| layout.get(edge.child))
        .min_by_key(|child| position(&child.rect).abs_diff(origin))
        .map(|child| child.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Node;
    use crate::domain::{LayoutKind, MindMap};
    use crate::layout::engine::{compute_layout, MeasureContext, MeasuredNode, NodeSizer};

    struct Sizer;
    impl NodeSizer for Sizer {
        fn measure(&self, node: &Node, _c: MeasureContext) -> MeasuredNode {
            let title_lines = vec![node.title.clone()];
            MeasuredNode {
                width: 12 + title_lines[0].len() as u32,
                height: 4,
                title_lines,
            }
        }
        fn horizontal_gap(&self) -> u32 {
            4
        }
        fn vertical_gap(&self) -> u32 {
            1
        }
    }

    fn map() -> (MindMap, Uuid, Uuid, Uuid) {
        let mut map = MindMap::new("Nav");
        let a = map.add_child_direct(map.root_id, "A").unwrap();
        let b = map.add_child_direct(map.root_id, "B").unwrap();
        let a1 = map.add_child_direct(a, "A1").unwrap();
        (map, a, b, a1)
    }

    #[test]
    fn moves_right_to_child() {
        let (map, a, _, _) = map();
        let layout = compute_layout(&map, LayoutKind::LeftToRight, &Sizer);
        let next = find_in_direction(&layout, map.root_id, Direction::Right).unwrap();
        assert_eq!(next, a);
    }

    #[test]
    fn moves_between_siblings() {
        let (map, a, b, _) = map();
        let layout = compute_layout(&map, LayoutKind::LeftToRight, &Sizer);
        assert_eq!(find_in_direction(&layout, a, Direction::Down), Some(b));
        assert_eq!(find_in_direction(&layout, b, Direction::Up), Some(a));
    }

    #[test]
    fn moves_back_toward_parent() {
        let (map, a, _, a1) = map();
        let layout = compute_layout(&map, LayoutKind::LeftToRight, &Sizer);
        assert_eq!(find_in_direction(&layout, a1, Direction::Left), Some(a));
    }

    #[test]
    fn follows_the_parent_even_when_another_branch_is_closer() {
        let (mut map, a, b, a1) = map();
        for i in 0..20 {
            map.add_child_direct(a, format!("Child {i}")).unwrap();
        }
        let last = *map.get(a).unwrap().children.last().unwrap();
        let other = map.add_child_direct(b, "Other").unwrap();
        for (kind, inward, outward, next) in [
            (
                LayoutKind::LeftToRight,
                Direction::Left,
                Direction::Right,
                Direction::Down,
            ),
            (
                LayoutKind::RightToLeft,
                Direction::Right,
                Direction::Left,
                Direction::Down,
            ),
            (
                LayoutKind::TopToBottom,
                Direction::Up,
                Direction::Down,
                Direction::Right,
            ),
        ] {
            let layout = compute_layout(&map, kind, &Sizer);
            assert_eq!(find_in_direction(&layout, last, inward), Some(a));
            assert_eq!(find_in_direction(&layout, a1, inward), Some(a));
            assert_eq!(find_in_direction(&layout, last, outward), None);
            assert_eq!(find_in_direction(&layout, last, next), Some(other));
            assert_eq!(
                find_in_direction(&layout, a, outward),
                Some(map.get(a).unwrap().children[10])
            );
        }
    }

    #[test]
    fn balanced_root_chooses_the_requested_side_and_stays_on_it() {
        let (map, a, b, _) = map();
        let layout = compute_layout(&map, LayoutKind::Balanced, &Sizer);
        assert_eq!(
            find_in_direction(&layout, map.root_id, Direction::Left),
            Some(a)
        );
        assert_eq!(
            find_in_direction(&layout, map.root_id, Direction::Right),
            Some(b)
        );
        assert_eq!(
            find_in_direction(&layout, a, Direction::Right),
            Some(map.root_id)
        );
        assert_eq!(find_in_direction(&layout, a, Direction::Down), None);
        assert_eq!(
            find_in_direction(&layout, b, Direction::Left),
            Some(map.root_id)
        );
    }

    #[test]
    fn no_candidate_returns_none() {
        let (map, _, _, _) = map();
        let layout = compute_layout(&map, LayoutKind::LeftToRight, &Sizer);
        assert_eq!(
            find_in_direction(&layout, map.root_id, Direction::Left),
            None
        );
    }
}
