//! Integer geometry shared by terminal rendering, hit testing and SVG export.

use crate::domain::BranchSide;
use serde::{Deserialize, Serialize};

/// A rectangle in logical canvas units (terminal cells or SVG pixels).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct CellRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl CellRect {
    pub const fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.w as i32)
    }

    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h as i32)
    }

    pub fn center_x(&self) -> i32 {
        self.x + (self.w as i32) / 2
    }

    pub fn center_y(&self) -> i32 {
        self.y + (self.h as i32) / 2
    }

    pub fn center(&self) -> (i32, i32) {
        (self.center_x(), self.center_y())
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    pub fn intersects(&self, other: &CellRect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    pub fn inflate(&self, amount: i32) -> CellRect {
        let amount = amount.max(0);
        CellRect {
            x: self.x - amount,
            y: self.y - amount,
            w: self.w + amount as u32 * 2,
            h: self.h + amount as u32 * 2,
        }
    }

    /// Clamp this rectangle to a maximum extent, returning `None` when empty.
    pub fn intersection(&self, other: &CellRect) -> Option<CellRect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right <= x || bottom <= y {
            None
        } else {
            Some(CellRect::new(x, y, (right - x) as u32, (bottom - y) as u32))
        }
    }
}

/// Which side of a parent a branch grows toward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Bottom,
}

impl Side {
    pub fn is_left(self) -> bool {
        matches!(self, Side::Left)
    }

    pub fn branch_side(self) -> Option<BranchSide> {
        match self {
            Side::Left => Some(BranchSide::Left),
            Side::Right => Some(BranchSide::Right),
            Side::Bottom => None,
        }
    }
}

/// Cardinal direction used by keyboard navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    pub fn delta(self) -> (i32, i32) {
        match self {
            Direction::Up => (0, -1),
            Direction::Down => (0, 1),
            Direction::Left => (-1, 0),
            Direction::Right => (1, 0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_helpers() {
        let rect = CellRect::new(2, 3, 10, 5);
        assert_eq!(rect.right(), 12);
        assert_eq!(rect.bottom(), 8);
        assert!(rect.contains(2, 3));
        assert!(!rect.contains(12, 3));
        assert_eq!(rect.center_x(), 7);
    }

    #[test]
    fn intersections() {
        let a = CellRect::new(0, 0, 5, 5);
        let b = CellRect::new(3, 3, 5, 5);
        assert_eq!(a.intersection(&b), Some(CellRect::new(3, 3, 2, 2)));
        assert!(a.intersects(&b));
        assert_eq!(a.intersection(&CellRect::new(6, 6, 1, 1)), None);
    }
}
