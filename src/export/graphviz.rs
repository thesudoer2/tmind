//! Graphviz DOT export.

use crate::domain::{LayoutKind, MindMap, NodeColor};
use crate::export::{ConnectionStyle, ExportSettings};
use crate::themes::Theme;
use uuid::Uuid;

fn escape_dot(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn node_id(id: Uuid) -> String {
    format!("n_{}", id.simple())
}

fn node_color(map: &MindMap, id: Uuid, theme: &Theme) -> crate::domain::Rgb {
    if let Some(color) = map.get(id).and_then(|node| node.style.foreground) {
        return color.rgb();
    }
    if let Some(color) = map.effective_foreground(id) {
        return color.rgb();
    }
    if id == map.root_id {
        return theme.root;
    }
    let top = map.top_level_ancestor(id);
    let index = map
        .children(map.root_id)
        .ok()
        .and_then(|children| children.iter().position(|child| *child == top))
        .unwrap_or(0);
    theme
        .palette
        .get(index % theme.palette.len().max(1))
        .copied()
        .unwrap_or(theme.accent)
}

pub fn render(map: &MindMap, settings: &ExportSettings, current_theme: &Theme) -> String {
    let theme = settings.theme.resolve(current_theme);
    let rankdir = match map.layout {
        LayoutKind::Balanced | LayoutKind::LeftToRight => "LR",
        LayoutKind::RightToLeft => "RL",
        LayoutKind::TopToBottom => "TB",
    };
    let splines = match settings.connections {
        ConnectionStyle::Curved => "spline",
        ConnectionStyle::Orthogonal => "ortho",
        ConnectionStyle::Straight => "line",
    };
    let mut out = String::new();
    out.push_str("digraph ");
    out.push('"');
    out.push_str(&escape_dot(&map.name));
    out.push_str("\" {\n");
    out.push_str(&format!(
        "  graph [rankdir={rankdir}, splines={splines}, bgcolor=\"{}\", pad=\"0.35\", nodesep=\"0.45\", ranksep=\"0.8\", fontname=\"Sans-Serif\"];\n",
        theme.background.hex()
    ));
    out.push_str("  node [shape=box, style=\"rounded,filled\", penwidth=\"1.6\", margin=\"0.14,0.09\", fontname=\"Sans-Serif\"];\n");
    out.push_str("  edge [penwidth=\"1.6\", arrowhead=\"none\"];\n");

    for id in map.subtree_ids(map.root_id).unwrap_or_default() {
        let Some(node) = map.get(id) else { continue };
        let is_root = id == map.root_id;
        let text = node_color(map, id, &theme);
        let border = node.style.border.map(NodeColor::rgb).unwrap_or(text);
        let fill = node
            .style
            .background
            .map(NodeColor::rgb)
            .unwrap_or(if is_root {
                theme.surface_alt
            } else {
                theme.surface
            });
        let mut label = node.title.clone();
        if node.collapsed && !node.children.is_empty() {
            label.push_str(&format!("\\n[+{} hidden]", map.descendant_count(node.id)));
        }
        out.push_str(&format!(
            "  {} [label=\"{}\", color=\"{}\", fillcolor=\"{}\", fontcolor=\"{}\", penwidth=\"{}\"",
            node_id(id),
            escape_dot(&label),
            border.hex(),
            fill.hex(),
            text.hex(),
            if is_root { "2.4" } else { "1.6" }
        ));
        if let Some(description) = node.description.as_deref().filter(|d| !d.trim().is_empty()) {
            out.push_str(&format!(", tooltip=\"{}\"", escape_dot(description)));
        }
        out.push_str("];\n");
    }
    for id in map.subtree_ids(map.root_id).unwrap_or_default() {
        let Some(node) = map.get(id) else { continue };
        if node.collapsed {
            continue;
        }
        let color = node_color(map, id, &theme);
        for child in &node.children {
            out.push_str(&format!(
                "  {} -> {} [color=\"{}\"];\n",
                node_id(id),
                node_id(*child),
                color.hex()
            ));
        }
    }
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::ExportSettings;

    #[test]
    fn renders_valid_looking_dot_and_escapes() {
        let mut map = MindMap::new("A \"quoted\" map");
        let root = map.root_id;
        let child = map
            .add_child_direct(root, "Line \"one\"\nLine two")
            .unwrap();
        map.set_description(child, Some("tooltip \"x\"".into()));
        map.nodes.get_mut(&child).unwrap().collapsed = true;
        map.add_child_direct(child, "Hidden").unwrap();
        let theme = Theme::builtin("dark").unwrap();
        let dot = render(&map, &ExportSettings::default(), &theme);
        assert!(dot.starts_with("digraph \"A \\\"quoted\\\" map\""));
        assert!(dot.contains("tooltip=\"tooltip \\\"x\\\"\""));
        assert!(dot.contains("[+1 hidden]"));
        assert!(dot.contains("->"));
        // Hidden children are still emitted as nodes, though their edge is not.
        assert!(dot.matches("label=").count() >= 3);
        assert!(!dot.contains("Line \"one\""));
    }

    #[test]
    fn rankdir_follows_layout() {
        let mut map = MindMap::new("Map");
        map.layout = LayoutKind::TopToBottom;
        let theme = Theme::builtin("dark").unwrap();
        let dot = render(&map, &ExportSettings::default(), &theme);
        assert!(dot.contains("rankdir=TB"));
    }
}
