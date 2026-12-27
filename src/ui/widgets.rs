//! Shared drawing helpers and mouse hit targets.
//!
//! The UI is rendered directly into the Ratatui buffer for the canvas, while
//! dialogs use small reusable helpers. Every interactive element records a
//! [`UiHit`] so mouse handling never duplicates layout maths.

use crate::commands::ColorSlot;
use crate::editing::TextArea;
use crate::input::Action;
use crate::layout::NodeIndicator;
use crate::text::{display_width, truncate_to_width};
use crate::themes::UiTheme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use uuid::Uuid;

/// A mouse target recorded during rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiHit {
    /// A row in the home list, indexed into the currently visible list.
    HomeRow(usize),
    /// A node or one of its inline indicators.
    Node(Uuid, Option<NodeIndicator>),
    /// Empty canvas space.
    Canvas,
    /// A toolbar/menu action, routed through the same dispatcher as keys.
    Action(Action),
    /// A row inside the active picker/dialog list.
    Row(usize),
    ColorSlot(ColorSlot),
    /// A dialog button.
    Button(Button),
    /// The notes panel.
    DescriptionPanel,
    /// The minimap overlay.
    Minimap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Confirm,
    Cancel,
    Browse,
    Next,
    Previous,
}

/// Record a hit rectangle. Zero-size rectangles are ignored.
pub fn record(hits: &mut Vec<(Rect, UiHit)>, area: Rect, hit: UiHit) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    hits.push((area, hit));
}

pub fn inside(area: Rect, x: u16, y: u16) -> bool {
    x >= area.x
        && y >= area.y
        && x < area.x.saturating_add(area.width)
        && y < area.y.saturating_add(area.height)
}

/// Find the top-most hit at a screen coordinate. Later records win.
pub fn hit_at(hits: &[(Rect, UiHit)], x: u16, y: u16) -> Option<UiHit> {
    hits.iter()
        .rev()
        .find(|(rect, _)| inside(*rect, x, y))
        .map(|(_, hit)| *hit)
}

/// Center a dialog of at most `preferred_width` × `preferred_height` cells.
pub fn centered(area: Rect, preferred_width: u16, preferred_height: u16) -> Rect {
    let width = preferred_width
        .min(area.width.saturating_sub(2))
        .max(10.min(area.width));
    let height = preferred_height
        .min(area.height.saturating_sub(2))
        .max(3.min(area.height));
    Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    }
}

pub fn panel_style(theme: &UiTheme) -> Style {
    Style::default().fg(theme.foreground).bg(theme.surface)
}

/// Clear a region and draw a rounded bordered panel with a title.
pub fn panel(frame: &mut ratatui::Frame, area: Rect, title: &str, theme: &UiTheme, focused: bool) {
    frame.render_widget(Clear, area);
    let border = if focused { theme.accent } else { theme.border };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border))
        .style(panel_style(theme))
        .title(format!(" {title} "));
    frame.render_widget(block, area);
}

/// Small label line used in dialogs.
pub fn label(frame: &mut ratatui::Frame, area: Rect, text: &str, theme: &UiTheme) {
    let widget =
        Paragraph::new(text.to_string()).style(Style::default().fg(theme.muted).bg(theme.surface));
    frame.render_widget(widget, area);
}

/// Render a single-line input and return the cursor cell.
pub fn single_line_input(
    frame: &mut ratatui::Frame,
    area: Rect,
    input: &TextArea,
    focused: bool,
    theme: &UiTheme,
    placeholder: &str,
) -> Option<(u16, u16)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let bg = theme.surface_alt;
    let fg = theme.foreground;
    frame.render_widget(
        Paragraph::new("").style(Style::default().fg(fg).bg(bg)),
        area,
    );
    let width = usize::from(area.width.saturating_sub(1));
    if width == 0 {
        return None;
    }
    let (visible, cursor_col) = input.single_line_window(width);
    let text = if input.text.is_empty() && !focused {
        placeholder.to_string()
    } else {
        visible
    };
    let style = if input.text.is_empty() && !focused {
        Style::default().fg(theme.muted).bg(bg)
    } else {
        Style::default().fg(fg).bg(bg)
    };
    frame.render_widget(Paragraph::new(text).style(style), area);
    if focused {
        return Some((
            area.x + (cursor_col as u16).min(area.width.saturating_sub(1)),
            area.y,
        ));
    }
    None
}

/// Render a multiline text area with word wrapping and a visible cursor.
///
/// The function is read-only with respect to the buffer; scrolling is stored in
/// [`TextArea`] and updated by the keyboard handlers.
pub fn text_area(
    frame: &mut ratatui::Frame,
    area: Rect,
    input: &TextArea,
    focused: bool,
    theme: &UiTheme,
) -> Option<(u16, u16)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let bg = theme.surface_alt;
    frame.render_widget(
        Paragraph::new("").style(Style::default().fg(theme.foreground).bg(bg)),
        area,
    );
    let width = usize::from(area.width.saturating_sub(1).max(1));
    let height = usize::from(area.height);
    let lines = input.visual_lines(width);
    let (cursor_row, cursor_col) = input.cursor_position(width);
    let scroll = if cursor_row < input.scroll {
        cursor_row
    } else if cursor_row >= input.scroll + height {
        cursor_row + 1 - height
    } else {
        input.scroll
    };
    let mut visible = String::new();
    for line in lines.iter().skip(scroll).take(height) {
        visible.push_str(&line.text);
        visible.push('\n');
    }
    let style = Style::default().fg(theme.foreground).bg(bg);
    frame.render_widget(Paragraph::new(visible).style(style), area);
    if focused {
        let row = cursor_row.saturating_sub(scroll);
        if row < height {
            return Some((
                area.x + (cursor_col as u16).min(area.width.saturating_sub(1)),
                area.y + row as u16,
            ));
        }
    }
    None
}

/// Draw a clickable button. Returns its rectangle.
pub fn button(
    frame: &mut ratatui::Frame,
    area: Rect,
    text: &str,
    theme: &UiTheme,
    primary: bool,
) -> Rect {
    if area.width == 0 || area.height == 0 {
        return area;
    }
    let label = format!(" {text} ");
    let width = (display_width(&label) as u16).min(area.width);
    let rect = Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y,
        width,
        height: 1,
    };
    let style = if primary {
        Style::default()
            .fg(theme.on_selection)
            .bg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.foreground).bg(theme.surface_alt)
    };
    frame.render_widget(
        Paragraph::new(truncate_to_width(&label, usize::from(rect.width), false)).style(style),
        rect,
    );
    rect
}

/// Fill a rectangle with a solid style.
pub fn fill(frame: &mut ratatui::Frame, area: Rect, style: Style) {
    frame.render_widget(Paragraph::new("").style(style), area);
}

/// Write text into a buffer, clipped to `clip`, using display-width-aware
/// truncation. Returns the number of columns written.
pub fn put_text(buf: &mut Buffer, clip: Rect, x: u16, y: u16, text: &str, style: Style) -> u16 {
    put_text_at(buf, clip, i32::from(x), y, text, style)
}

/// A panned node can start to the left of the terminal.
pub(crate) fn put_text_at(
    buf: &mut Buffer,
    clip: Rect,
    x: i32,
    y: u16,
    text: &str,
    style: Style,
) -> u16 {
    if y < clip.y || y >= clip.y.saturating_add(clip.height) {
        return 0;
    }
    let right = clip.x.saturating_add(clip.width);
    if x >= i32::from(right) {
        return 0;
    }
    let start = x.max(i32::from(clip.x)) as u16;
    let skip = (i32::from(start) - x) as usize;
    let mut skipped = 0;
    let mut bytes = 0;
    for grapheme in unicode_segmentation::UnicodeSegmentation::graphemes(text, true) {
        if skipped >= skip {
            break;
        }
        skipped += display_width(grapheme);
        bytes += grapheme.len();
    }
    if skipped < skip {
        return 0;
    }
    let mut cell_x = start.saturating_add((skipped - skip) as u16);
    let rendered = truncate_to_width(
        &text[bytes..],
        usize::from(right.saturating_sub(cell_x)),
        false,
    );
    for ch in rendered.chars() {
        if cell_x >= right {
            break;
        }
        if let Some(cell) = buf.cell_mut((cell_x, y)) {
            cell.set_symbol(&ch.to_string()).set_style(style);
        }
        let width = crate::text::char_width(ch) as u16;
        if width > 1 {
            for extra in 1..width {
                if let Some(cell) = buf.cell_mut((cell_x + extra, y)) {
                    cell.set_symbol("").set_style(style);
                }
            }
        }
        cell_x = cell_x.saturating_add(width);
    }
    cell_x.saturating_sub(start)
}

/// Fit a string to a width, appending an ellipsis when shortened.
pub fn fit(text: &str, width: u16) -> String {
    truncate_to_width(text, usize::from(width), true)
}

/// Style for the currently selected row.
pub fn selection_style(theme: &UiTheme) -> Style {
    Style::default()
        .fg(theme.on_selection)
        .bg(theme.selection_bg)
        .add_modifier(Modifier::BOLD)
}

/// Muted style used for hints.
pub fn hint_style(theme: &UiTheme) -> Style {
    Style::default().fg(theme.muted).bg(theme.background)
}
