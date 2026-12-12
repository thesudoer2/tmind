//! Viewport translation between logical canvas cells and screen cells.

use super::geometry::CellRect;

/// The top-left cell of the visible logical canvas and its screen size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub x: i32,
    pub y: i32,
    pub width: u16,
    pub height: u16,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 80,
            height: 24,
        }
    }
}

impl Viewport {
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    pub fn set_size(&mut self, width: u16, height: u16) {
        self.width = width;
        self.height = height;
    }

    pub fn content_rect(&self) -> CellRect {
        CellRect::new(
            self.x,
            self.y,
            u32::from(self.width),
            u32::from(self.height),
        )
    }

    /// Convert a logical cell to a screen cell, if visible.
    pub fn canvas_to_screen(&self, x: i32, y: i32) -> Option<(u16, u16)> {
        let sx = x - self.x;
        let sy = y - self.y;
        if sx >= 0 && sy >= 0 && sx < i32::from(self.width) && sy < i32::from(self.height) {
            Some((sx as u16, sy as u16))
        } else {
            None
        }
    }

    /// Convert a screen cell to a logical canvas cell.
    pub fn screen_to_canvas(&self, sx: u16, sy: u16) -> (i32, i32) {
        (self.x + i32::from(sx), self.y + i32::from(sy))
    }

    /// Translate and clip a rectangle to screen-relative coordinates.
    pub fn rect_to_screen(&self, rect: &CellRect) -> Option<CellRect> {
        let screen = CellRect::new(rect.x - self.x, rect.y - self.y, rect.w, rect.h);
        let view = CellRect::new(0, 0, u32::from(self.width), u32::from(self.height));
        screen.intersection(&view)
    }

    pub fn pan(&mut self, dx: i32, dy: i32) {
        self.x = self.x.saturating_add(dx);
        self.y = self.y.saturating_add(dy);
    }

    pub fn center_on(&mut self, rect: &CellRect) {
        let center_x = rect.center_x();
        let center_y = rect.center_y();
        self.x = center_x - i32::from(self.width) / 2;
        self.y = center_y - i32::from(self.height) / 2;
    }

    /// Scroll just enough to keep `rect` visible with a small margin.
    pub fn ensure_visible(&mut self, rect: &CellRect, margin: i32) {
        let margin = margin.max(0);
        let width = i32::from(self.width);
        let height = i32::from(self.height);
        let margin_x = margin.min((width.saturating_sub(4)) / 2);
        let margin_y = margin.min((height.saturating_sub(2)) / 2);

        if rect.x - self.x < margin_x {
            self.x = rect.x - margin_x;
        }
        let right = rect.right() - self.x;
        if right > width - margin_x {
            self.x += right - (width - margin_x);
        }
        if rect.y - self.y < margin_y {
            self.y = rect.y - margin_y;
        }
        let bottom = rect.bottom() - self.y;
        if bottom > height - margin_y {
            self.y += bottom - (height - margin_y);
        }
        if rect.w as i32 > width {
            self.x = rect.x;
        }
        if rect.h as i32 > height {
            self.y = rect.y;
        }
    }

    /// Keep the viewport near the map bounds. Small maps are centered.
    pub fn clamp_to_bounds(&mut self, bounds: &CellRect, padding: i32) {
        if bounds.w as i32 <= i32::from(self.width) {
            self.x = bounds.x - (i32::from(self.width) - bounds.w as i32) / 2;
        } else {
            let min_x = bounds.x - padding;
            let max_x = bounds.right() - i32::from(self.width) + padding;
            self.x = self.x.max(min_x).min(max_x);
        }
        if bounds.h as i32 <= i32::from(self.height) {
            self.y = bounds.y - (i32::from(self.height) - bounds.h as i32) / 2;
        } else {
            let min_y = bounds.y - padding;
            let max_y = bounds.bottom() - i32::from(self.height) + padding;
            self.y = self.y.max(min_y).min(max_y);
        }
    }

    /// Place the top-left bounds corner on screen (used by fit-to-view).
    pub fn show_from(&mut self, bounds: &CellRect) {
        self.x = bounds.x;
        self.y = bounds.y;
    }

    pub fn visible_cell_count(&self) -> usize {
        usize::from(self.width) * usize::from(self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_cells() {
        let mut viewport = Viewport::new(20, 10);
        viewport.x = 5;
        viewport.y = 3;
        assert_eq!(viewport.canvas_to_screen(5, 3), Some((0, 0)));
        assert_eq!(viewport.canvas_to_screen(4, 3), None);
        assert_eq!(viewport.screen_to_canvas(2, 4), (7, 7));
    }

    #[test]
    fn centers_on_node() {
        let mut viewport = Viewport::new(20, 10);
        viewport.center_on(&CellRect::new(100, 50, 10, 4));
        assert_eq!(viewport.x, 95);
        assert_eq!(viewport.y, 47);
    }

    #[test]
    fn ensures_selected_node_visible() {
        let mut viewport = Viewport::new(20, 10);
        viewport.ensure_visible(&CellRect::new(50, 30, 10, 4), 2);
        assert!(viewport.x <= 48);
        assert!(viewport.y <= 28);
        let rect = CellRect::new(50, 30, 10, 4);
        let screen = viewport.rect_to_screen(&rect).unwrap();
        assert!(screen.x >= 0 && screen.y >= 0);
        assert!(screen.right() <= 19);
        assert!(screen.bottom() <= 9);
    }

    #[test]
    fn clamps_small_maps_centered() {
        let mut viewport = Viewport::new(40, 20);
        viewport.clamp_to_bounds(&CellRect::new(0, 0, 20, 10), 2);
        assert_eq!(viewport.x, -10);
        assert_eq!(viewport.y, -5);
    }

    #[test]
    fn large_maps_can_pan() {
        let mut viewport = Viewport::new(40, 20);
        viewport.clamp_to_bounds(&CellRect::new(0, 0, 200, 100), 2);
        assert!(viewport.x <= 0);
        viewport.pan(-500, -500);
        viewport.clamp_to_bounds(&CellRect::new(0, 0, 200, 100), 2);
        assert_eq!(viewport.x, -2);
        assert_eq!(viewport.y, -2);
    }
}
