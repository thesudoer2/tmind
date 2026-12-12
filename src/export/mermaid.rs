//! Mermaid mind-map syntax export.

use crate::domain::MindMap;
use uuid::Uuid;

/// Node text is normalized because Mermaid's mindmap grammar treats brackets
/// and parentheses as shape syntax.
pub fn sanitize(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for ch in crate::text::sanitize_single_line(text).chars() {
        let safe = !matches!(
            ch,
            '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | ';' | ':' | '#' | '<' | '>'
        );
        if safe {
            if ch.is_whitespace() {
                if !out.is_empty() {
                    space = true;
                }
            } else {
                if space {
                    out.push(' ');
                    space = false;
                }
                out.push(ch);
            }
        } else if !out.is_empty() {
            space = true;
        }
    }
    let trimmed = out.trim().to_string();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed
    }
}

pub fn render(map: &MindMap) -> String {
    let mut out = String::new();
    out.push_str("%% Mind map: ");
    out.push_str(&sanitize(&map.name));
    out.push('\n');
    out.push_str("mindmap\n");
    let mut stack: Vec<(Uuid, usize)> = vec![(map.root_id, 1)];
    while let Some((id, depth)) = stack.pop() {
        let Some(node) = map.get(id) else { continue };
        out.push_str(&"  ".repeat(depth));
        out.push_str(&sanitize(&node.title));
        out.push('\n');
        for child in node.children.iter().rev() {
            stack.push((*child, depth + 1));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_mermaid_indentation() {
        let mut map = MindMap::new("Mermaid");
        let root = map.root_id;
        let a = map.add_child_direct(root, "Alpha (core)").unwrap();
        map.add_child_direct(a, "Nested").unwrap();
        let rendered = render(&map);
        assert!(rendered.starts_with("%% Mind map: Mermaid\nmindmap\n"));
        assert!(rendered.contains("  Central idea"));
        assert!(rendered.contains("    Alpha core"));
        assert!(rendered.contains("      Nested"));
        assert!(!rendered.contains('('));
    }

    #[test]
    fn sanitizes_empty_titles() {
        assert_eq!(sanitize("  \n "), "Untitled");
        assert_eq!(sanitize("A  B"), "A B");
    }
}
