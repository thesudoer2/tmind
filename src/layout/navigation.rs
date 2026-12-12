//! Spatial keyboard navigation between visible nodes.

use super::engine::Layout;
use super::geometry::Direction;
use uuid::Uuid;

/// Find the nearest visible node in a cardinal direction.
///
/// Candidates must lie primarily in the chosen direction. The score combines
/// distance with perpendicular offset, producing natural movement through
/// spatial mind maps while remaining fully deterministic.
pub fn find_in_direction(layout: &Layout, current: Uuid, direction: Direction) -> Option<Uuid> {
    let current_rect = layout.get(current)?.rect;
    let (cx, cy) = current_rect.center();
    let mut best: Option<(i64, Uuid)> = None;

    for (id, node) in &layout.nodes {
        if *id == current {
            continue;
        }
        let (nx, ny) = node.rect.center();
        let dx = i64::from(nx - cx);
        let dy = i64::from(ny - cy);
        let (primary, perpendicular) = match direction {
            Direction::Up => (-dy, dx),
            Direction::Down => (dy, dx),
            Direction::Left => (-dx, dy),
            Direction::Right => (dx, dy),
        };
        if primary <= 0 {
            continue;
        }
        // Prefer nodes inside a broad cone in the requested direction.
        // Fall back gracefully when no candidate qualifies.
        let in_cone = perpendicular.abs() <= primary * 2 + 4;
        let score = primary * 4 + perpendicular.abs() * (if in_cone { 1 } else { 3 });
        if best
            .map(|(best_score, _)| score < best_score)
            .unwrap_or(true)
        {
            best = Some((score, *id));
        }
    }
    best.map(|(_, id)| id)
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
    fn no_candidate_returns_none() {
        let (map, _, _, _) = map();
        let layout = compute_layout(&map, LayoutKind::LeftToRight, &Sizer);
        assert_eq!(
            find_in_direction(&layout, map.root_id, Direction::Left),
            None
        );
    }
}
