//! Plain-text Unicode tree export.

use crate::domain::MindMap;
use uuid::Uuid;

/// Render a readable tree. Folding states are annotated but hidden nodes are
/// still included so no content is lost.
pub fn render(map: &MindMap) -> String {
    let mut out = String::new();
    out.push_str(&map.name);
    out.push('\n');
    out.push_str(&"=".repeat(crate::text::display_width(&map.name).min(100)));
    out.push('\n');
    if let Some(description) = map.description.as_deref().filter(|d| !d.trim().is_empty()) {
        for line in description.lines() {
            out.push_str("  ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push('\n');

    let root = map.root();
    let hidden = if root.collapsed {
        map.descendant_count(root.id)
    } else {
        0
    };
    let marker = root
        .fold_label(hidden)
        .map(|label| format!(" {label}"))
        .unwrap_or_default();
    out.push_str(&root.title);
    out.push_str(&marker);
    out.push('\n');
    render_description(&mut out, root.description.as_deref(), "    ");
    if !root.children.is_empty() {
        render_children(&mut out, map, &root.children, "", true);
    }
    out
}

fn render_children(out: &mut String, map: &MindMap, children: &[Uuid], prefix: &str, root: bool) {
    for (index, child) in children.iter().enumerate() {
        let Some(node) = map.get(*child) else {
            continue;
        };
        let last = index + 1 == children.len();
        let connector = if last { "└── " } else { "├── " };
        out.push_str(prefix);
        out.push_str(connector);
        out.push_str(&node.title);
        if node.collapsed {
            out.push_str(&format!(" [+{}]", map.descendant_count(node.id)));
        }
        out.push('\n');
        let child_prefix = format!("{prefix}{}", if last { "    " } else { "│   " });
        render_description(out, node.description.as_deref(), &child_prefix);
        if !node.children.is_empty() {
            render_children(out, map, &node.children, &child_prefix, false);
        }
    }
    let _ = root;
}

fn render_description(out: &mut String, description: Option<&str>, prefix: &str) {
    let Some(description) = description.filter(|d| !d.trim().is_empty()) else {
        return;
    };
    for line in description.lines() {
        out.push_str(prefix);
        out.push_str("· ");
        out.push_str(line);
        out.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_branches_unicode_and_notes() {
        let mut map = MindMap::new("Tree");
        let root = map.root_id;
        let a = map.add_child_direct(root, "Alpha").unwrap();
        map.add_child_direct(a, "あ").unwrap();
        map.add_child_direct(root, "Beta").unwrap();
        map.set_description(a, Some("note".into()));
        let rendered = render(&map);
        assert!(rendered.contains("Central idea"));
        assert!(rendered.contains("├── Alpha"));
        assert!(rendered.contains("│   └── あ"));
        assert!(rendered.contains("└── Beta"));
        assert!(rendered.contains("· note"));
    }

    #[test]
    fn folded_marker_but_children_still_present() {
        let mut map = MindMap::new("Fold");
        let root = map.root_id;
        let a = map.add_child_direct(root, "A").unwrap();
        map.add_child_direct(a, "Hidden").unwrap();
        map.nodes.get_mut(&a).unwrap().collapsed = true;
        let rendered = render(&map);
        assert!(rendered.contains("A [+1]"));
        assert!(rendered.contains("Hidden"));
    }
}
