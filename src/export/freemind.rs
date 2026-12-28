//! FreeMind `.mm` XML export.

use crate::domain::{BranchSide, MindMap};
use crate::text::xml_escape;
use uuid::Uuid;

fn node_xml(node: &crate::domain::Node, map: &MindMap, depth: usize) -> String {
    let mut out = String::new();
    let indent = "  ".repeat(depth);
    out.push_str(&indent);
    out.push_str("<node TEXT=\"");
    out.push_str(&xml_escape(&node.title));
    out.push('"');
    if node.parent_id == Some(map.root_id) {
        match node.branch_side {
            Some(BranchSide::Left) => out.push_str(" POSITION=\"left\""),
            Some(BranchSide::Right) => out.push_str(" POSITION=\"right\""),
            None => {}
        }
    }
    if let Some(color) = node.style.foreground {
        out.push_str(&format!(" COLOR=\"{}\"", color.rgb().hex()));
    }
    if let Some(color) = node.style.background {
        out.push_str(&format!(" BACKGROUND_COLOR=\"{}\"", color.rgb().hex()));
    }
    if node.collapsed {
        out.push_str(" FOLDED=\"true\"");
    }
    let has_description = node
        .description
        .as_deref()
        .map(|d| !d.trim().is_empty())
        .unwrap_or(false);
    if !node.children.is_empty() || has_description {
        out.push_str(">\n");
        if let Some(description) = node.description.as_deref().filter(|d| !d.trim().is_empty()) {
            out.push_str(&indent);
            out.push_str("  <richcontent TYPE=\"NOTE\"><html><head></head><body>");
            for line in description.lines() {
                out.push_str("<p>");
                out.push_str(&xml_escape(line));
                out.push_str("</p>");
            }
            out.push_str("</body></html></richcontent>\n");
        }
        for child in &node.children {
            if let Some(child_node) = map.get(*child) {
                out.push_str(&node_xml(child_node, map, depth + 1));
            }
        }
        out.push_str(&indent);
        out.push_str("</node>\n");
    } else {
        out.push_str("/>\n");
    }
    out
}

pub fn render(map: &MindMap) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<map version=\"1.0.1\">\n");
    if let Some(root) = map.get(map.root_id) {
        out.push_str(&node_xml(root, map, 1));
    }
    out.push_str("</map>\n");
    out
}

/// Ordered node ids used by importers/tests.
pub fn preorder(map: &MindMap) -> Vec<Uuid> {
    map.subtree_ids(map.root_id).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_xml_with_notes_colors_and_folding() {
        let mut map = MindMap::new("Free");
        let root = map.root_id;
        let child = map.add_child_direct(root, "A & <B>").unwrap();
        map.set_description(child, Some("Line one\nLine two & more".into()));
        map.nodes.get_mut(&child).unwrap().collapsed = true;
        let xml = render(&map);
        let parsed = roxmltree::Document::parse(&xml).unwrap();
        assert_eq!(parsed.root_element().tag_name().name(), "map");
        let nodes = parsed
            .descendants()
            .filter(|node| node.has_tag_name("node"))
            .count();
        assert_eq!(nodes, 2);
        assert!(xml.contains("TEXT=\"A &amp; &lt;B&gt;\""));
        assert!(xml.contains("FOLDED=\"true\""));
        assert!(xml.contains("<p>Line one</p>"));
        assert!(xml.contains("&amp; more"));
    }
}
