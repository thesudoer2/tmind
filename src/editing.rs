//! Unicode-aware editable text buffer shared by all input dialogs.
//!
//! The buffer stores UTF-8 text with a byte cursor kept on grapheme
//! boundaries. Selection, word movement, wrapping and scrolling are handled
//! here so the editor and the map notes editor behave identically.

use crate::text::{display_width, truncate_to_width};
use unicode_segmentation::UnicodeSegmentation;

/// One wrapped visual line of a text buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualLine {
    pub start: usize,
    pub end: usize,
    /// Trimmed text for display. `start`/`end` still cover the original bytes.
    pub text: String,
    /// True when the next visual line continues the same logical line.
    pub soft_wrap: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextArea {
    pub text: String,
    pub cursor: usize,
    pub anchor: Option<usize>,
    pub preferred_col: Option<usize>,
    pub multiline: bool,
    pub scroll: usize,
    pub scroll_col: usize,
    /// Width captured by the UI before key handling; keeps text editing logic
    /// independent from the render pass.
    last_width: Option<usize>,
}

impl Default for TextArea {
    fn default() -> Self {
        Self::new("", false)
    }
}

impl TextArea {
    pub fn new(text: impl Into<String>, multiline: bool) -> Self {
        let text = text.into();
        let cursor = text.len();
        Self {
            text,
            cursor,
            anchor: None,
            preferred_col: None,
            multiline,
            scroll: 0,
            scroll_col: 0,
            last_width: None,
        }
    }

    pub fn single_line(text: impl Into<String>) -> Self {
        Self::new(text, false)
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.text.len();
        self.anchor = None;
        self.preferred_col = None;
        self.scroll = 0;
        self.scroll_col = 0;
    }

    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        if anchor == self.cursor {
            None
        } else if anchor < self.cursor {
            Some((anchor, self.cursor))
        } else {
            Some((self.cursor, anchor))
        }
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selection().map(|(start, end)| &self.text[start..end])
    }

    pub fn has_selection(&self) -> bool {
        self.selection().is_some()
    }

    fn prev_boundary(&self, index: usize) -> usize {
        if index == 0 {
            return 0;
        }
        let mut iter = self.text[..index].grapheme_indices(true);
        iter.next_back().map(|(offset, _)| offset).unwrap_or(0)
    }

    fn next_boundary(&self, index: usize) -> usize {
        if index >= self.text.len() {
            return self.text.len();
        }
        self.text[index..]
            .grapheme_indices(true)
            .nth(1)
            .map(|(offset, _)| index + offset)
            .unwrap_or(self.text.len())
    }

    fn prev_word(&self, index: usize) -> usize {
        let mut position = index;
        while position > 0 {
            let prev = self.prev_boundary(position);
            let grapheme = &self.text[prev..position];
            if grapheme.chars().all(char::is_whitespace) {
                position = prev;
            } else {
                break;
            }
        }
        while position > 0 {
            let prev = self.prev_boundary(position);
            let grapheme = &self.text[prev..position];
            if grapheme.chars().all(char::is_whitespace) {
                break;
            }
            position = prev;
        }
        position
    }

    fn next_word(&self, index: usize) -> usize {
        let mut position = index;
        while position < self.text.len() {
            let next = self.next_boundary(position);
            let grapheme = &self.text[position..next];
            if grapheme.chars().all(char::is_whitespace) {
                break;
            }
            position = next;
        }
        while position < self.text.len() {
            let next = self.next_boundary(position);
            let grapheme = &self.text[position..next];
            if !grapheme.chars().all(char::is_whitespace) {
                break;
            }
            position = next;
        }
        position
    }

    fn begin_selection(&mut self, extend: bool) {
        if extend && self.anchor.is_none() {
            self.anchor = Some(self.cursor);
        } else if !extend {
            self.anchor = None;
        }
    }

    fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        self.text.replace_range(start..end, "");
        self.cursor = start;
        self.anchor = None;
        true
    }

    pub fn insert_str(&mut self, value: &str) {
        self.delete_selection();
        // A zero-length selection must not grow over the newly inserted text.
        self.clear_selection();
        let value = if self.multiline {
            value.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            value
                .chars()
                .filter_map(|ch| match ch {
                    '\n' | '\r' | '\t' => Some(' '),
                    ch if ch.is_control() => None,
                    ch => Some(ch),
                })
                .collect()
        };
        if value.is_empty() {
            return;
        }
        self.text.insert_str(self.cursor, &value);
        self.cursor += value.len();
        self.preferred_col = None;
    }

    pub fn insert_char(&mut self, ch: char) {
        if !self.multiline && (ch == '\n' || ch == '\r') {
            return;
        }
        let mut buffer = [0u8; 4];
        self.insert_str(ch.encode_utf8(&mut buffer));
    }

    pub fn newline(&mut self) {
        if self.multiline {
            self.insert_char('\n');
            self.preferred_col = Some(0);
        }
    }

    pub fn backspace(&mut self) {
        if self.delete_selection() {
            return;
        }
        let previous = self.prev_boundary(self.cursor);
        if previous < self.cursor {
            self.text.replace_range(previous..self.cursor, "");
            self.cursor = previous;
            self.preferred_col = None;
        }
    }

    pub fn delete(&mut self) {
        if self.delete_selection() {
            return;
        }
        let next = self.next_boundary(self.cursor);
        if next > self.cursor {
            self.text.replace_range(self.cursor..next, "");
            self.preferred_col = None;
        }
    }

    pub fn delete_word_left(&mut self) {
        if self.delete_selection() {
            return;
        }
        let previous = self.prev_word(self.cursor);
        if previous < self.cursor {
            self.text.replace_range(previous..self.cursor, "");
            self.cursor = previous;
            self.preferred_col = None;
        }
    }

    pub fn delete_word_right(&mut self) {
        if self.delete_selection() {
            return;
        }
        let next = self.next_word(self.cursor);
        if next > self.cursor {
            self.text.replace_range(self.cursor..next, "");
            self.preferred_col = None;
        }
    }

    pub fn move_left(&mut self, extend: bool, word: bool) {
        self.begin_selection(extend);
        self.cursor = if word {
            self.prev_word(self.cursor)
        } else {
            self.prev_boundary(self.cursor)
        };
        self.preferred_col = None;
    }

    pub fn move_right(&mut self, extend: bool, word: bool) {
        self.begin_selection(extend);
        self.cursor = if word {
            self.next_word(self.cursor)
        } else {
            self.next_boundary(self.cursor)
        };
        self.preferred_col = None;
    }

    pub fn move_home(&mut self, extend: bool, document: bool) {
        self.begin_selection(extend);
        if document || !self.multiline {
            self.cursor = 0;
        } else {
            let width = self.last_width.unwrap_or(usize::MAX);
            let (row, _) = self.cursor_position(width);
            let lines = self.visual_lines(width);
            self.cursor = lines.get(row).map(|line| line.start).unwrap_or(0);
        }
        self.preferred_col = None;
    }

    pub fn move_end(&mut self, extend: bool, document: bool) {
        self.begin_selection(extend);
        if document || !self.multiline {
            self.cursor = self.text.len();
        } else {
            let width = self.last_width.unwrap_or(usize::MAX);
            let (row, _) = self.cursor_position(width);
            let lines = self.visual_lines(width);
            self.cursor = lines
                .get(row)
                .map(|line| line.end)
                .unwrap_or(self.text.len());
        }
        self.preferred_col = None;
    }

    /// Move up/down between *visual* lines, preserving the preferred column.
    pub fn move_vertical(&mut self, delta: isize, extend: bool, width: usize) {
        self.begin_selection(extend);
        let lines = self.visual_lines(width);
        if lines.is_empty() {
            return;
        }
        let (row, col) = self.cursor_position(width);
        let preferred = self.preferred_col.unwrap_or(col);
        let target_row = if delta < 0 {
            row.saturating_sub(delta.unsigned_abs())
        } else {
            (row + delta as usize).min(lines.len() - 1)
        };
        if target_row == row {
            return;
        }
        let line = &lines[target_row];
        self.cursor = byte_at_column(&self.text, line, preferred);
        self.preferred_col = Some(preferred);
    }

    pub fn page_vertical(&mut self, delta: isize, extend: bool, width: usize, page: usize) {
        self.move_vertical(delta * page as isize, extend, width);
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.text.len();
        self.preferred_col = None;
    }

    pub fn cut(&mut self) -> Option<String> {
        let selected = self.selected_text()?.to_string();
        self.delete_selection();
        Some(selected)
    }

    pub fn copy(&self) -> Option<String> {
        self.selected_text().map(str::to_string)
    }

    pub fn replace_selection(&mut self, value: &str) {
        self.delete_selection();
        self.insert_str(value);
    }

    /// Byte offsets of visual lines for a given inner width.
    pub fn visual_lines(&self, width: usize) -> Vec<VisualLine> {
        let width = width.max(1);
        let mut lines = Vec::new();
        let mut logical_start = 0usize;
        for (index, ch) in self.text.char_indices() {
            if ch == '\n' {
                wrap_segment(&self.text, logical_start, index, width, &mut lines);
                logical_start = index + 1;
            }
        }
        wrap_segment(
            &self.text,
            logical_start,
            self.text.len(),
            width,
            &mut lines,
        );
        if lines.is_empty() {
            lines.push(VisualLine {
                start: 0,
                end: 0,
                text: String::new(),
                soft_wrap: false,
            });
        }
        lines
    }

    /// Cursor position as (visual row, display column).
    pub fn cursor_position(&self, width: usize) -> (usize, usize) {
        let width = width.max(1);
        let lines = self.visual_lines(width);
        let mut row = 0usize;
        for (index, line) in lines.iter().enumerate() {
            if self.cursor >= line.start && self.cursor <= line.end {
                row = index;
                if self.cursor == line.end && line.soft_wrap {
                    row = (index + 1).min(lines.len().saturating_sub(1));
                }
                break;
            }
            if line.start > self.cursor {
                break;
            }
            row = index;
        }
        let line = &lines[row.min(lines.len() - 1)];
        let offset = self.cursor.clamp(line.start, line.end);
        let col = display_width(&self.text[line.start..offset]);
        (row, col)
    }

    pub fn ensure_cursor_visible(&mut self, width: usize, height: usize) {
        let width = width.max(1);
        let height = height.max(1);
        self.last_width = Some(width);
        if self.multiline {
            let (row, _) = self.cursor_position(width);
            if row < self.scroll {
                self.scroll = row;
            } else if row >= self.scroll + height {
                self.scroll = row + 1 - height;
            }
        } else {
            let col = display_width(&self.text[..self.cursor]);
            if col < self.scroll_col {
                self.scroll_col = col;
            } else if col >= self.scroll_col + width {
                self.scroll_col = col + 1 - width;
            }
        }
    }

    /// Visible text for a single-line input, horizontally scrolled.
    pub fn single_line_window(&self, width: usize) -> (String, usize) {
        let width = width.max(1);
        let cursor_col = display_width(&self.text[..self.cursor]);
        let start_col = self
            .scroll_col
            .min(cursor_col)
            .max(cursor_col.saturating_sub(width));
        let mut prefix_width = 0usize;
        let mut start = 0usize;
        for (index, grapheme) in self.text.grapheme_indices(true) {
            let gw = display_width(grapheme);
            if prefix_width + gw > start_col {
                start = index;
                break;
            }
            prefix_width += gw;
            start = index + grapheme.len();
        }
        let visible = truncate_to_width(&self.text[start..], width, false);
        let cursor_col = display_width(&self.text[start..self.cursor.max(start)]);
        (visible, cursor_col)
    }
}

/// Wraps `text[start..end]`, preferring whitespace boundaries.
fn wrap_segment(text: &str, start: usize, end: usize, width: usize, out: &mut Vec<VisualLine>) {
    if start >= end {
        out.push(VisualLine {
            start,
            end,
            text: String::new(),
            soft_wrap: false,
        });
        return;
    }
    let segment = &text[start..end];
    let mut line_start = 0usize;
    while line_start < segment.len() {
        let mut line_width = 0usize;
        let mut fit_end = line_start;
        let mut last_space: Option<(usize, usize)> = None;
        let mut overflowed_space = false;
        for (offset, grapheme) in segment[line_start..].grapheme_indices(true) {
            let absolute = line_start + offset;
            let gw = display_width(grapheme);
            if line_width + gw > width {
                overflowed_space = grapheme.chars().all(char::is_whitespace);
                break;
            }
            line_width += gw;
            fit_end = absolute + grapheme.len();
            if grapheme.chars().all(char::is_whitespace) {
                last_space = Some((absolute, fit_end));
            }
        }
        if fit_end <= line_start {
            // A single grapheme wider than the field: consume it anyway so the
            // loop always makes progress.
            fit_end = segment[line_start..]
                .grapheme_indices(true)
                .next()
                .map(|(offset, grapheme)| line_start + offset + grapheme.len())
                .unwrap_or(segment.len());
        }
        let (visible_end, next_start) = if fit_end >= segment.len() {
            (segment.len(), segment.len())
        } else if overflowed_space {
            // The next character is whitespace: break after the last full word
            // and consume the whitespace into the previous visual line.
            let mut next = fit_end;
            while next < segment.len() {
                let end = segment[next..]
                    .grapheme_indices(true)
                    .next()
                    .map(|(offset, grapheme)| next + offset + grapheme.len())
                    .unwrap_or(segment.len());
                let grapheme = &segment[next..end];
                if grapheme.chars().all(char::is_whitespace) {
                    next = end;
                } else {
                    break;
                }
            }
            (fit_end, next)
        } else if let Some((space_start, space_end)) = last_space {
            if space_start > line_start && space_end <= fit_end {
                let mut next = space_end;
                while next < segment.len() {
                    let end = segment[next..]
                        .grapheme_indices(true)
                        .next()
                        .map(|(offset, grapheme)| next + offset + grapheme.len())
                        .unwrap_or(segment.len());
                    let grapheme = &segment[next..end];
                    if grapheme.chars().all(char::is_whitespace) {
                        next = end;
                    } else {
                        break;
                    }
                }
                (space_start, next)
            } else {
                (fit_end, fit_end)
            }
        } else {
            (fit_end, fit_end)
        };
        let visible = segment[line_start..visible_end].trim_end().to_string();
        out.push(VisualLine {
            start: start + line_start,
            end: start + next_start,
            text: visible,
            soft_wrap: next_start < segment.len(),
        });
        line_start = next_start;
    }
}

fn byte_at_column(text: &str, line: &VisualLine, column: usize) -> usize {
    let content = &text[line.start..line.end];
    let mut width = 0usize;
    for (offset, grapheme) in content.grapheme_indices(true) {
        let gw = display_width(grapheme);
        if width + gw > column {
            return line.start + offset;
        }
        width += gw;
    }
    line.end
}

// Small extension used by the selection test and paste handling. Keeping it
// explicit avoids a separate clipboard trait in the core buffer.
impl TextArea {
    pub fn paste_at_cursor(&mut self, value: &str) {
        self.insert_str(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insertion_and_deletion_are_grapheme_aware() {
        let mut area = TextArea::single_line("");
        area.insert_str("aé日");
        assert_eq!(area.cursor, area.text.len());
        area.backspace();
        assert_eq!(area.text, "aé");
        area.move_left(false, false);
        area.insert_char('x');
        assert_eq!(area.text, "axé");
        area.delete();
        assert_eq!(area.text, "ax");
    }

    #[test]
    fn selection_can_be_cut_and_pasted() {
        let mut area = TextArea::single_line("hello world");
        area.move_home(false, true);
        area.move_right(false, false);
        area.move_right(false, false);
        area.move_right(false, false);
        area.move_right(false, false);
        area.move_right(true, false);
        assert_eq!(area.selected_text(), Some("o"));
        let cut = area.cut().unwrap();
        assert_eq!(cut, "o");
        assert_eq!(area.text, "hell world");
        area.paste_at_cursor(&cut);
        assert_eq!(area.text, "hello world");
    }

    #[test]
    fn wrapping_tracks_offsets_and_unicode_width() {
        let area = TextArea::new("one two three", false);
        let lines = area.visual_lines(7);
        assert!(lines.len() >= 2);
        assert_eq!(lines[0].start, 0);
        assert_eq!(lines[0].text, "one two");
        assert!(lines[0].soft_wrap);
        let wide = TextArea::new("日本語テスト", false);
        let lines = wide.visual_lines(4);
        assert!(lines.len() >= 2);
        for line in &lines {
            assert!(display_width(&line.text) <= 4 || line.text.chars().count() == 1);
        }
    }

    #[test]
    fn vertical_navigation_preserves_column() {
        let mut area = TextArea::new("abcdef\nxy\nabcdef", true);
        area.move_home(false, true);
        for _ in 0..4 {
            area.move_right(false, false);
        }
        area.move_vertical(1, false, 20);
        assert_eq!(area.cursor, 9);
        area.move_vertical(1, false, 20);
        assert_eq!(area.cursor, 14);
        area.move_vertical(-1, false, 20);
        assert_eq!(area.cursor, 9);
    }

    #[test]
    fn cursor_visibility_scrolls() {
        let mut area = TextArea::new("1\n2\n3\n4\n5", true);
        area.move_home(false, true);
        area.move_vertical(4, false, 10);
        area.ensure_cursor_visible(10, 2);
        assert!(area.scroll > 0);
    }

    #[test]
    fn single_line_window_scrolls_horizontally() {
        let mut area = TextArea::single_line("abcdefghij");
        area.scroll_col = 6;
        let (visible, _) = area.single_line_window(4);
        assert_eq!(visible, "ghij");
    }

    #[test]
    fn newlines_are_ignored_in_single_line_mode() {
        let mut area = TextArea::single_line("a");
        area.insert_char('\n');
        assert_eq!(area.text, "a");
    }

    #[test]
    fn word_movement_and_deletion_skip_whitespace() {
        let mut area = TextArea::single_line("alpha   beta gamma");
        area.move_home(false, true);
        area.move_right(false, true);
        assert_eq!(area.cursor, 8);
        area.move_right(false, true);
        assert_eq!(area.cursor, 13);
        area.move_left(false, true);
        assert_eq!(area.cursor, 8);
        area.move_left(false, true);
        assert_eq!(area.cursor, 0);
        area.move_end(false, true);
        area.move_left(false, true);
        assert_eq!(area.cursor, 13);
        area.move_left(false, true);
        assert_eq!(area.cursor, 8);

        area.set_text("alpha   beta gamma");
        area.move_home(false, true);
        area.delete_word_right();
        assert_eq!(area.text, "beta gamma");
        area.delete_word_right();
        assert_eq!(area.text, "gamma");
        area.move_end(false, true);
        area.delete_word_left();
        assert_eq!(area.text, "");
        area.delete_word_left();
        area.delete_word_right();
        assert_eq!(area.text, "");

        // Deletion with an active selection removes the selection instead.
        let mut selected = TextArea::single_line("hello world");
        selected.select_all();
        selected.delete_word_left();
        assert_eq!(selected.text, "");
        selected.set_text("hello world again");
        selected.move_home(false, true);
        for _ in 0..5 {
            selected.move_right(true, false);
        }
        assert_eq!(selected.cut().as_deref(), Some("hello"));
        assert_eq!(selected.text, " world again");
        selected.select_all();
        selected.delete_word_right();
        assert_eq!(selected.text, "");
        selected.set_text("abc");
        selected.move_end(false, true);
        selected.move_left(true, true);
        selected.backspace();
        assert_eq!(selected.text, "");
        selected.set_text("abc");
        selected.move_home(false, true);
        selected.move_right(true, false);
        selected.delete();
        assert_eq!(selected.text, "bc");
    }

    #[test]
    fn visual_line_navigation_home_end_and_pages() {
        let mut area = TextArea::new("one two three\nfour five", true);
        area.ensure_cursor_visible(8, 2);
        area.move_end(false, true);
        area.move_home(false, false);
        // Home/end without the document flag operate on the visual line.
        let (row, _) = area.cursor_position(8);
        let lines = area.visual_lines(8);
        assert_eq!(area.cursor, lines[row].start);
        area.move_end(false, false);
        let (row, _) = area.cursor_position(8);
        let lines = area.visual_lines(8);
        assert_eq!(area.cursor, lines[row].end);
        area.move_vertical(-1, false, 8);
        area.move_vertical(1, false, 8);
        area.page_vertical(-1, false, 8, 2);
        area.page_vertical(1, false, 8, 2);
        // Moves beyond either boundary stay put.
        area.move_home(false, true);
        area.move_vertical(-5, false, 8);
        assert_eq!(area.cursor, 0);
        area.move_end(false, true);
        area.move_vertical(5, false, 8);
        assert_eq!(area.cursor, area.text.len());
        area.move_home(true, false);
        assert!(area.has_selection());
        area.clear_selection();
        assert!(!area.has_selection());
        assert_eq!(area.copy(), None);
        assert_eq!(area.cut(), None);
    }

    #[test]
    fn page_movement_and_lines_with_empty_text() {
        let area = TextArea::new("", true);
        assert!(area.visual_lines(10).len() == 1);
        assert!(area.is_empty());
        let mut blank = TextArea::default();
        assert!(!blank.multiline);
        assert!(blank.is_empty());
        blank.insert_str("x");
        blank.set_text("");
        assert!(blank.is_empty());

        let mut area = TextArea::new("a\nb\nc\nd\ne\nf", true);
        area.move_home(false, true);
        area.page_vertical(1, false, 10, 2);
        assert_eq!(area.cursor, 4);
        area.page_vertical(-1, false, 10, 2);
        assert_eq!(area.cursor, 0);
    }

    #[test]
    fn selection_replacement_and_sanitizing_inserts() {
        let mut area = TextArea::new("a\tb", false);
        area.move_home(false, true);
        area.move_right(true, false);
        area.replace_selection("\t\u{1}\n");
        assert_eq!(area.text, "  \tb");
        area.move_end(false, true);
        area.insert_str("\r\n");
        assert_eq!(area.text, "  \tb  ");
        area.insert_char('\n');
        area.insert_char('\r');
        assert_eq!(area.text, "  \tb  ");

        let mut multi = TextArea::new("", true);
        multi.insert_str("a\r\nb\rc");
        assert_eq!(multi.text, "a\nb\nc");
        multi.newline();
        assert_eq!(multi.cursor, multi.text.len());
        multi.move_home(false, true);
        multi.newline();
        assert!(multi.text.starts_with('\n'));
        let mut single = TextArea::new("x", false);
        single.newline();
        assert_eq!(single.text, "x");
    }

    #[test]
    fn cursor_visibility_scrolls_single_line_both_directions() {
        let mut area = TextArea::single_line("0123456789");
        area.scroll_col = 9;
        area.move_home(false, true);
        area.ensure_cursor_visible(3, 1);
        assert_eq!(area.scroll_col, 0);
        area.move_end(false, true);
        area.ensure_cursor_visible(3, 1);
        assert_eq!(area.scroll_col, 8);
        let (visible, col) = area.single_line_window(3);
        assert_eq!(visible, "89");
        assert_eq!(col, 2);

        let mut wrapped = TextArea::single_line("abcdef");
        wrapped.set_text("abcdef");
        wrapped.scroll_col = 0;
        let (visible, _) = wrapped.single_line_window(10);
        assert_eq!(visible, "abcdef");

        let mut multi = TextArea::new("1\n2\n3\n4", true);
        multi.ensure_cursor_visible(10, 2);
        multi.move_home(false, true);
        multi.move_vertical(3, false, 10);
        multi.ensure_cursor_visible(10, 2);
        assert_eq!(multi.scroll, 2);
        multi.move_home(false, true);
        multi.ensure_cursor_visible(10, 2);
        assert_eq!(multi.scroll, 0);
    }
}
