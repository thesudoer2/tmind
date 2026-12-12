//! Mouse hit-testing helpers shared by the home page and editor.

use crate::layout::{CellRect, Layout, NodeIndicator, Viewport};
use ratatui::layout::Rect;

/// True when a screen position falls inside a Ratatui rectangle.
pub fn inside(rect: Rect, x: u16, y: u16) -> bool {
    x >= rect.x
        && y >= rect.y
        && x < rect.x.saturating_add(rect.width)
        && y < rect.y.saturating_add(rect.height)
}

/// Convert a terminal cell inside the canvas viewport to a logical canvas cell.
pub fn canvas_cell(area: Rect, viewport: &Viewport, x: u16, y: u16) -> Option<(i32, i32)> {
    if !inside(area, x, y) {
        return None;
    }
    let local_x = x - area.x;
    let local_y = y - area.y;
    Some(viewport.screen_to_canvas(local_x, local_y))
}

/// Logical canvas rectangle for a visible node, if the node is in the layout.
pub fn node_rect(layout: &Layout, id: uuid::Uuid) -> Option<CellRect> {
    layout.get(id).map(|node| node.rect)
}

/// Hit-test a logical canvas position. Returns the node and optional indicator.
pub fn node_hit(layout: &Layout, x: i32, y: i32) -> Option<(uuid::Uuid, Option<NodeIndicator>)> {
    let node = layout.node_at(x, y)?;
    let indicator = node.regions().indicator_at(x, y);
    Some((node.id, indicator))
}

/// Pick the row index of a list given its area, first row and row height.
pub fn list_row(area: Rect, first_y: u16, row_height: u16, x: u16, y: u16) -> Option<usize> {
    if x < area.x || x >= area.x.saturating_add(area.width) {
        return None;
    }
    if y < first_y || y >= area.y.saturating_add(area.height) {
        return None;
    }
    Some(usize::from((y - first_y) / row_height.max(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_works() {
        let rect = Rect::new(2, 3, 4, 5);
        assert!(inside(rect, 2, 3));
        assert!(inside(rect, 5, 7));
        assert!(!inside(rect, 6, 7));
        assert!(!inside(rect, 2, 8));
    }

    #[test]
    fn list_rows_are_computed() {
        let area = Rect::new(0, 5, 30, 20);
        assert_eq!(list_row(area, 6, 2, 3, 6), Some(0));
        assert_eq!(list_row(area, 6, 2, 3, 9), Some(1));
        assert_eq!(list_row(area, 6, 2, 3, 5), None);
        assert_eq!(list_row(area, 6, 2, 31, 6), None);
    }

    #[test]
    fn canvas_translation_respects_viewport() {
        let mut viewport = Viewport::new(20, 10);
        viewport.x = 5;
        viewport.y = 3;
        let area = Rect::new(2, 4, 20, 10);
        assert_eq!(canvas_cell(area, &viewport, 2, 4), Some((5, 3)));
        assert_eq!(canvas_cell(area, &viewport, 1, 4), None);
    }
}
