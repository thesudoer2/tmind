//! Mouse gesture helpers: double click, drag threshold and scrolling.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use std::time::{Duration, Instant};

/// Tracks click timing without relying on terminal-specific double-click events.
#[derive(Debug, Default)]
pub struct ClickTracker {
    last: Option<(Instant, u16, u16, MouseButton)>,
    threshold: Duration,
}

impl ClickTracker {
    pub fn new() -> Self {
        Self {
            last: None,
            threshold: Duration::from_millis(420),
        }
    }

    /// Register a press; returns true when it is a double click.
    pub fn register(&mut self, event: &MouseEvent) -> bool {
        if !matches!(event.kind, MouseEventKind::Down(_)) {
            return false;
        }
        let button = match event.kind {
            MouseEventKind::Down(button) => button,
            _ => return false,
        };
        let now = Instant::now();
        let double = self
            .last
            .map(|(time, x, y, last_button)| {
                last_button == button
                    && now.duration_since(time) <= self.threshold
                    && x == event.column
                    && y == event.row
            })
            .unwrap_or(false);
        self.last = if double {
            None
        } else {
            Some((now, event.column, event.row, button))
        };
        double
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}

/// A small drag state machine. A press does not become a drag until the pointer
/// moves, so simple clicks remain clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DragTracker {
    pub start: (u16, u16),
    pub last: (u16, u16),
    pub active: bool,
    pub pressed: bool,
}

impl DragTracker {
    pub fn begin(&mut self, x: u16, y: u16) {
        self.start = (x, y);
        self.last = (x, y);
        self.pressed = true;
        self.active = false;
    }

    pub fn update(&mut self, x: u16, y: u16) -> bool {
        self.last = (x, y);
        if self.pressed && !self.active {
            let dx = i32::from(x) - i32::from(self.start.0);
            let dy = i32::from(y) - i32::from(self.start.1);
            if dx.abs() + dy.abs() >= 2 {
                self.active = true;
            }
        }
        self.active
    }

    pub fn finish(&mut self) -> bool {
        let was_active = self.active;
        self.pressed = false;
        self.active = false;
        was_active
    }

    pub fn delta(&self) -> (i32, i32) {
        (
            i32::from(self.last.0) - i32::from(self.start.0),
            i32::from(self.last.1) - i32::from(self.start.1),
        )
    }
}

/// Translate a scroll event into (horizontal, vertical) cell deltas.
pub fn scroll_delta(event: &MouseEvent, horizontal: bool, vertical: i32) -> (i32, i32) {
    match event.kind {
        MouseEventKind::ScrollUp => {
            if horizontal {
                (-vertical, 0)
            } else {
                (0, -vertical)
            }
        }
        MouseEventKind::ScrollDown => {
            if horizontal {
                (vertical, 0)
            } else {
                (0, vertical)
            }
        }
        MouseEventKind::ScrollLeft => (-1, 0),
        MouseEventKind::ScrollRight => (1, 0),
        _ => (0, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: MouseEventKind, x: u16, y: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        }
    }

    #[test]
    fn click_tracker_detects_double_click() {
        let mut tracker = ClickTracker::new();
        assert!(!tracker.register(&event(MouseEventKind::Down(MouseButton::Left), 4, 5)));
        assert!(tracker.register(&event(MouseEventKind::Down(MouseButton::Left), 4, 5)));
    }

    #[test]
    fn drag_requires_movement() {
        let mut drag = DragTracker::default();
        drag.begin(10, 10);
        assert!(!drag.update(10, 10));
        assert!(drag.update(11, 12));
        assert!(drag.finish());
    }

    #[test]
    fn scroll_maps_modifiers() {
        let e = event(MouseEventKind::ScrollDown, 0, 0);
        assert_eq!(scroll_delta(&e, false, 3), (0, 3));
        assert_eq!(scroll_delta(&e, true, 6), (6, 0));
        let e = event(MouseEventKind::ScrollLeft, 0, 0);
        assert_eq!(scroll_delta(&e, false, 3), (-1, 0));
    }
}
