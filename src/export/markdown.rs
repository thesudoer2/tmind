//! Markdown hierarchical-list export.

use crate::domain::MindMap;
use crate::text::sanitize_single_line;
use uuid::Uuid;

fn escape_markdown(text: &str) -> String {
    let mut out = String::new();
    for ch in sanitize_single_line(text).chars() {
        match ch {
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn description_lines(description: &str) -> Vec<&str> {
    description.lines().map(|line| line.trim_end()).collect()
}

/// Render the whole map (folding is intentionally ignored so no data is lost).
pub fn render(map: &MindMap) -> String {
    let mut out = String::new();
    out.push_str("# ");
    out.push_str(&escape_markdown(&map.name));
    out.push_str("\n\n");
    if let Some(description) = map.description.as_deref().filter(|d| !d.trim().is_empty()) {
        for line in description_lines(description) {
            out.push_str("> ");
            out.push_str(line);
            out.push('\n');
        }
        out.push('\n');
    }

    let mut stack: Vec<(Uuid, usize)> = vec![(map.root_id, 0)];
    while let Some((id, depth)) = stack.pop() {
        let Some(node) = map.get(id) else { continue };
        let indent = "  ".repeat(depth);
        out.push_str(&indent);
        out.push_str("- ");
        out.push_str(&escape_markdown(&node.title));
        out.push('\n');
        if let Some(description) = node.description.as_deref().filter(|d| !d.trim().is_empty()) {
            for line in description_lines(description) {
                out.push_str(&indent);
                out.push_str("  > ");
                out.push_str(line);
                out.push('\n');
            }
        }
        for child in node.children.iter().rev() {
            stack.push((*child, depth + 1));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> MindMap {
        let mut map = MindMap::new("Plan * One");
        let root = map.root_id;
        map.set_description(root, Some("Root notes\nsecond line".into()));
        let a = map.add_child_direct(root, "Alpha [draft]").unwrap();
        let a1 = map.add_child_direct(a, "Nested").unwrap();
        map.set_description(a1, Some("child note".into()));
        map.add_child_direct(root, "Beta").unwrap();
        map.nodes.get_mut(&a).unwrap().collapsed = true;
        map
    }

    #[test]
    fn renders_headings_lists_and_descriptions() {
        let rendered = render(&map());
        assert!(rendered.starts_with("# Plan \\* One"));
        assert!(rendered.contains("> Root notes"));
        assert!(rendered.contains("- Alpha \\[draft\\]"));
        assert!(rendered.contains("  - Nested"));
        assert!(rendered.contains("    > child note"));
        assert!(rendered.contains("- Beta"));
        // Folded descendants are still exported (no data loss).
        assert!(rendered.contains("Nested"));
    }
}
