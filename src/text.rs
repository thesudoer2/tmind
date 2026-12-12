//! Unicode-aware text measurement and wrapping helpers.
//!
//! Terminal layout and SVG text layout both use these routines so that
//! titles behave consistently in both renderers.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Display width (terminal columns / approximate monospace cells).
pub fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// Collapse control characters into spaces while preserving ordinary text.
pub fn sanitize_single_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\n' | '\r' | '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

/// Return the first part of `text` that fits in `max_width` columns.
pub fn truncate_to_width(text: &str, max_width: usize, ellipsis: bool) -> String {
    if max_width == 0 {
        return String::new();
    }
    if display_width(text) <= max_width {
        return text.to_string();
    }
    let budget = if ellipsis {
        max_width.saturating_sub(1)
    } else {
        max_width
    };
    let mut out = String::new();
    let mut width = 0usize;
    for grapheme in text.graphemes(true) {
        let gw = display_width(grapheme);
        if width + gw > budget {
            break;
        }
        out.push_str(grapheme);
        width += gw;
    }
    if ellipsis {
        out.push('…');
    }
    out
}

/// Pad `text` on the right with spaces to `width` display columns.
pub fn pad_to_width(text: &str, width: usize) -> String {
    let mut out = truncate_to_width(text, width, true);
    let used = display_width(&out);
    if used < width {
        out.push_str(&" ".repeat(width - used));
    }
    out
}

/// Wrap a single paragraph without explicit newlines.
fn wrap_line(line: &str, max_width: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    if line.is_empty() {
        return vec![String::new()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    let mut current_width = 0usize;

    for word in line.split_whitespace() {
        let word_width = display_width(word).max(1);
        if current.is_empty() {
            if word_width <= max_width {
                current.push_str(word);
                current_width = word_width;
            } else {
                // Break a very long token across lines.
                let mut rest = word.to_string();
                while display_width(&rest) > max_width {
                    let chunk = truncate_to_width(&rest, max_width, false);
                    if chunk.is_empty() {
                        break;
                    }
                    let cut = chunk.as_str();
                    out.push(cut.to_string());
                    rest = rest[cut.len()..].to_string();
                }
                current = rest;
                current_width = display_width(&current);
            }
        } else if current_width + 1 + word_width <= max_width {
            current.push(' ');
            current.push_str(word);
            current_width += 1 + word_width;
        } else {
            out.push(std::mem::take(&mut current));
            if word_width <= max_width {
                current.push_str(word);
                current_width = word_width;
            } else {
                let mut rest = word.to_string();
                while display_width(&rest) > max_width {
                    let chunk = truncate_to_width(&rest, max_width, false);
                    if chunk.is_empty() {
                        break;
                    }
                    let cut = chunk.as_str();
                    out.push(cut.to_string());
                    rest = rest[cut.len()..].to_string();
                }
                current = rest;
                current_width = display_width(&current);
            }
        }
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}

/// Wrap text to `max_width` columns. Explicit newlines are preserved.
///
/// If `max_lines` is exceeded, the final line is shortened and receives an
/// ellipsis rather than silently dropping text without a visual marker.
pub fn wrap_text(text: &str, max_width: usize, max_lines: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let max_lines = max_lines.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        for wrapped in wrap_line(paragraph, max_width) {
            lines.push(wrapped);
            if lines.len() >= max_lines {
                break;
            }
        }
        if lines.len() >= max_lines {
            break;
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    let was_truncated = {
        let total: usize = text
            .split('\n')
            .map(|p| wrap_line(p, max_width).len())
            .sum();
        total > max_lines
    };
    if was_truncated {
        if let Some(last) = lines.last_mut() {
            if display_width(last) >= max_width {
                *last = truncate_to_width(last, max_width, true);
            } else if !last.ends_with('…') {
                last.push('…');
            }
        }
    }
    lines.truncate(max_lines);
    lines
}

/// Total wrapped line count for a piece of text.
pub fn wrapped_line_count(text: &str, max_width: usize) -> usize {
    let max_width = max_width.max(1);
    text.split('\n')
        .map(|p| wrap_line(p, max_width).len())
        .sum::<usize>()
        .max(1)
}

/// Split `text` into graphemes for editing operations.
pub fn graphemes(text: &str) -> Vec<&str> {
    text.graphemes(true).collect()
}

/// Width of a single grapheme, clamped to at least one cell for control-ish
/// glyphs that report zero width.
pub fn grapheme_width(grapheme: &str) -> usize {
    let w = display_width(grapheme);
    if w == 0 && !grapheme.is_empty() {
        1
    } else {
        w
    }
}

/// Width of a single character. Used by layout for border columns.
pub fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(1).max(1)
}

/// Escape XML text content and attribute values.
pub fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// Escape a string for a JSON value embedded in XML metadata.
pub fn xml_escape_json(text: &str) -> String {
    xml_escape(&text.replace('\u{0}', ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_wide_unicode() {
        assert_eq!(display_width("hello"), 5);
        assert_eq!(display_width("日本"), 4);
        assert_eq!(display_width("e\u{301}"), 1);
    }

    #[test]
    fn truncates_with_ellipsis() {
        assert_eq!(truncate_to_width("abcdef", 4, true), "abc…");
        assert_eq!(truncate_to_width("abc", 4, true), "abc");
        assert_eq!(truncate_to_width("日本語", 5, false), "日本");
    }

    #[test]
    fn wraps_words_and_long_tokens() {
        assert_eq!(wrap_text("one two three", 7, 10), vec!["one two", "three"]);
        let wrapped = wrap_text("abcdefghij", 4, 10);
        assert_eq!(wrapped, vec!["abcd", "efgh", "ij"]);
    }

    #[test]
    fn respects_explicit_newlines_and_limit() {
        assert_eq!(wrap_text("a\nb", 10, 10), vec!["a", "b"]);
        let limited = wrap_text("one two three four", 7, 2);
        assert_eq!(limited.len(), 2);
        assert!(limited.last().unwrap().ends_with('…'));
    }

    #[test]
    fn escapes_xml() {
        assert_eq!(xml_escape("a<b & \"c\""), "a&lt;b &amp; &quot;c&quot;");
    }

    #[test]
    fn sanitizes_control_chars() {
        assert_eq!(sanitize_single_line("a\nb\tc"), "a b c");
    }
}
