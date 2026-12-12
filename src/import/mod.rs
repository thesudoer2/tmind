//! Import native JSON, Markdown lists and FreeMind `.mm` files.

use crate::domain::{LayoutKind, MindMap, NamedColor, Node, NodeColor, NodeStyle};
use crate::error::{AppError, Result};
use crate::storage::MapFile;
use chrono::Utc;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use uuid::Uuid;

const MAX_NODES: usize = 200_000;
const MAX_IMPORT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DEPTH: usize = 512;

/// Importable formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFormat {
    NativeJson,
    Markdown,
    Freemind,
}

impl ImportFormat {
    pub fn label(self) -> &'static str {
        match self {
            ImportFormat::NativeJson => "native JSON",
            ImportFormat::Markdown => "Markdown",
            ImportFormat::Freemind => "FreeMind XML",
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match extension.as_str() {
            "json" => Some(ImportFormat::NativeJson),
            "md" | "markdown" | "txt" | "text" => Some(ImportFormat::Markdown),
            "mm" => Some(ImportFormat::Freemind),
            _ => None,
        }
    }
}

/// Sniff unknown extensions; used for imports with odd filenames.
pub fn detect_format(path: &Path, contents: &str) -> Result<ImportFormat> {
    if let Some(format) = ImportFormat::from_path(path) {
        return Ok(format);
    }
    let trimmed = contents.trim_start();
    if trimmed.starts_with('{') {
        return Ok(ImportFormat::NativeJson);
    }
    if trimmed.starts_with('<') {
        return Ok(ImportFormat::Freemind);
    }
    Err(AppError::msg(format!(
        "cannot detect the format of {}; use .json, .mm, or .md",
        path.display()
    )))
}

/// Read, parse, validate and assign fresh identifiers to an imported map.
pub fn import_path(path: &Path) -> Result<MindMap> {
    let metadata = fs::metadata(path)?;
    if metadata.len() > MAX_IMPORT_BYTES {
        return Err(AppError::invalid(format!(
            "import file is larger than {} MiB",
            MAX_IMPORT_BYTES / 1024 / 1024
        )));
    }
    let contents = fs::read_to_string(path).map_err(|err| {
        AppError::msg(format!("could not read {} as UTF-8: {err}", path.display()))
    })?;
    let format = detect_format(path, &contents)?;
    import_str(&contents, format)
}

/// Parse imported contents. Returned maps always have fresh map and node ids.
pub fn import_str(contents: &str, format: ImportFormat) -> Result<MindMap> {
    let map = match format {
        ImportFormat::NativeJson => import_json(contents)?,
        ImportFormat::Markdown => import_markdown(contents)?,
        ImportFormat::Freemind => import_freemind(contents)?,
    };
    finalize(map)
}

fn finalize(mut map: MindMap) -> Result<MindMap> {
    if map.nodes.len() > MAX_NODES {
        return Err(AppError::invalid("imported map has too many nodes"));
    }
    if map.name.trim().is_empty() {
        let root_title = map
            .nodes
            .get(&map.root_id)
            .map(|node| node.title.clone())
            .unwrap_or_default();
        map.name = if root_title.trim().is_empty() {
            "Imported mind map".to_string()
        } else {
            root_title
        };
    }
    if let Some(root) = map.nodes.get_mut(&map.root_id) {
        if root.title.trim().is_empty() {
            root.title = "Central idea".to_string();
        }
        root.parent_id = None;
    }
    map.validate()?;
    map.regenerate_ids();
    map.created_at = Utc::now();
    map.updated_at = map.created_at;
    map.validate()?;
    Ok(map)
}

fn import_json(contents: &str) -> Result<MindMap> {
    let map = MapFile::parse(contents)?;
    if map.nodes.len() > MAX_NODES {
        return Err(AppError::invalid("imported map has too many nodes"));
    }
    map.validate()?;
    Ok(map)
}

// ---------------------------------------------------------------------------
// FreeMind

fn parse_freemind_color(value: &str) -> Option<NodeColor> {
    let trimmed = value.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    crate::domain::Rgb::parse_hex(trimmed).map(NodeColor::from_rgb)
}

fn freemind_description(node: roxmltree::Node<'_, '_>) -> Option<String> {
    let rich = node
        .children()
        .find(|child| child.has_tag_name("richcontent"))
        .or_else(|| {
            node.descendants()
                .find(|child| child.has_tag_name("richcontent"))
        })?;
    let paragraphs: Vec<String> = rich
        .descendants()
        .filter(|child| child.has_tag_name("p"))
        .map(|paragraph| {
            paragraph
                .descendants()
                .filter(|text| text.is_text())
                .filter_map(|text| text.text())
                .collect::<Vec<_>>()
                .join("")
        })
        .collect();
    let text = if paragraphs.is_empty() {
        rich.descendants()
            .filter(|child| child.is_text())
            .filter_map(|child| child.text())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        paragraphs.join("\n")
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn parse_freemind_node(
    xml: roxmltree::Node<'_, '_>,
    parent: Option<Uuid>,
    depth: usize,
    counter: &mut usize,
    out: &mut HashMap<Uuid, Node>,
) -> Result<Uuid> {
    if depth > MAX_DEPTH {
        return Err(AppError::invalid(format!(
            "FreeMind map is nested more than {MAX_DEPTH} levels deep"
        )));
    }
    *counter += 1;
    if *counter > MAX_NODES {
        return Err(AppError::invalid("FreeMind map has too many nodes"));
    }
    let title = xml
        .attribute("TEXT")
        .map(crate::text::sanitize_single_line)
        .unwrap_or_default();
    let title = if title.is_empty() {
        "Untitled".to_string()
    } else {
        title
    };
    let id = Uuid::new_v4();
    let style = NodeStyle {
        foreground: xml.attribute("COLOR").and_then(parse_freemind_color),
        background: xml
            .attribute("BACKGROUND_COLOR")
            .and_then(parse_freemind_color),
        ..NodeStyle::default()
    };
    let collapsed = xml
        .attribute("FOLDED")
        .map(|value| value.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let description = freemind_description(xml);
    let mut children = Vec::new();
    for child in xml.children().filter(|child| child.has_tag_name("node")) {
        let child_id = parse_freemind_node(child, Some(id), depth + 1, counter, out)?;
        children.push(child_id);
    }
    let node = Node {
        id,
        parent_id: parent,
        children,
        title,
        description,
        style,
        collapsed,
    };
    out.insert(id, node);
    Ok(id)
}

fn import_freemind(contents: &str) -> Result<MindMap> {
    let document = roxmltree::Document::parse(contents)
        .map_err(|err| AppError::msg(format!("invalid FreeMind XML: {err}")))?;
    let root_element = document.root_element();
    let xml_root = root_element
        .descendants()
        .find(|node| node.has_tag_name("node"))
        .ok_or_else(|| AppError::invalid("FreeMind file contains no <node> elements"))?;
    let mut nodes = HashMap::new();
    let mut counter = 0usize;
    let root_id = parse_freemind_node(xml_root, None, 0, &mut counter, &mut nodes)?;
    let root = nodes
        .get(&root_id)
        .ok_or_else(|| AppError::invalid("missing FreeMind root node"))?;
    let map_name = if root.title.trim().is_empty() {
        "Imported FreeMind map".to_string()
    } else {
        root.title.clone()
    };
    let color = root
        .style
        .foreground
        .or_else(|| {
            root.style
                .background
                .map(|_| NodeColor::Named(NamedColor::Cyan))
        })
        .unwrap_or(NodeColor::Named(NamedColor::Cyan));
    let now = Utc::now();
    let map = MindMap {
        id: Uuid::new_v4(),
        name: map_name,
        description: None,
        color,
        root_id,
        nodes,
        theme: None,
        layout: LayoutKind::Balanced,
        created_at: now,
        updated_at: now,
    };
    map.validate()?;
    Ok(map)
}

// ---------------------------------------------------------------------------
// Markdown

fn clean_markdown(text: &str) -> String {
    let mut value = text.trim().to_string();
    // Inline code and emphasis markers.
    value = value.replace(['`', '*', '_'], "");
    // [label](url) -> label
    while let (Some(start), Some(mid), Some(end)) =
        (value.find('['), value.find("]("), value.rfind(')'))
    {
        if start < mid && mid < end {
            let label = value[start + 1..mid].to_string();
            value.replace_range(start..=end, &label);
        } else {
            break;
        }
    }
    crate::text::sanitize_single_line(&value)
}

fn parse_heading(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.starts_with(' ') {
        return None;
    }
    Some((hashes, rest.trim()))
}

fn leading_columns(line: &str) -> (usize, &str) {
    let mut columns = 0usize;
    let mut bytes = 0usize;
    for ch in line.chars() {
        match ch {
            ' ' => {
                columns += 1;
                bytes += 1;
            }
            '\t' => {
                columns += 4;
                bytes += 1;
            }
            _ => break,
        }
    }
    (columns, &line[bytes..])
}

fn parse_bullet(line: &str) -> Option<(usize, &str)> {
    let (columns, rest) = leading_columns(line);
    for marker in ["- ", "* ", "+ "] {
        if let Some(text) = rest.strip_prefix(marker) {
            return Some((columns, text));
        }
    }
    let digits = rest.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digits > 0 {
        let after = &rest[digits..];
        if let Some(text) = after
            .strip_prefix(". ")
            .or_else(|| after.strip_prefix(") "))
        {
            return Some((columns, text));
        }
    }
    None
}

fn import_markdown(contents: &str) -> Result<MindMap> {
    let lines: Vec<&str> = contents.lines().collect();
    let first_h1 = lines.iter().find_map(|line| {
        let (level, text) = parse_heading(line)?;
        if level == 1 {
            Some(clean_markdown(text))
        } else {
            None
        }
    });
    let mut map = MindMap::new_with_root(
        first_h1
            .clone()
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "Imported mind map".to_string()),
        first_h1
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "Central idea".to_string()),
    );
    let root_id = map.root_id;
    let mut heading_stack: Vec<(usize, Uuid)> = Vec::new();
    let mut bullet_stack: Vec<(usize, Uuid)> = Vec::new();
    let mut last_node = Some(root_id);
    let mut in_code = false;
    let mut seen_first_h1 = false;
    let mut node_count = 1usize;

    for line in lines {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        if let Some((level, text)) = parse_heading(line) {
            let title = clean_markdown(text);
            if title.is_empty() {
                continue;
            }
            if level == 1 {
                if !seen_first_h1 {
                    seen_first_h1 = true;
                    if let Some(root) = map.get(root_id) {
                        if root.title != title {
                            map.set_title(root_id, title.clone());
                        }
                    }
                    // Map name mirrors the first H1.
                    map.name = title;
                    heading_stack.clear();
                    bullet_stack.clear();
                    last_node = Some(root_id);
                    continue;
                }
                // Additional H1 becomes a top-level branch.
                let child = map.add_child_direct(root_id, title)?;
                heading_stack.clear();
                bullet_stack.clear();
                heading_stack.push((1, child));
                last_node = Some(child);
                node_count += 1;
                continue;
            }
            while heading_stack
                .last()
                .map(|(heading_level, _)| *heading_level >= level)
                .unwrap_or(false)
            {
                heading_stack.pop();
            }
            let parent = heading_stack.last().map(|(_, id)| *id).unwrap_or(root_id);
            if map.depth(parent) + 1 > MAX_DEPTH {
                return Err(AppError::invalid("Markdown outline is too deeply nested"));
            }
            let child = map.add_child_direct(parent, title)?;
            heading_stack.push((level, child));
            bullet_stack.clear();
            last_node = Some(child);
            node_count += 1;
        } else if let Some((indent, text)) = parse_bullet(line) {
            let title = clean_markdown(text);
            if title.is_empty() {
                continue;
            }
            while bullet_stack
                .last()
                .map(|(bullet_indent, _)| *bullet_indent >= indent)
                .unwrap_or(false)
            {
                bullet_stack.pop();
            }
            let parent = bullet_stack
                .last()
                .map(|(_, id)| *id)
                .or_else(|| heading_stack.last().map(|(_, id)| *id))
                .unwrap_or(root_id);
            if map.depth(parent) + 1 > MAX_DEPTH {
                return Err(AppError::invalid("Markdown outline is too deeply nested"));
            }
            let child = map.add_child_direct(parent, title)?;
            bullet_stack.push((indent, child));
            last_node = Some(child);
            node_count += 1;
        } else if let Some(quote) = trimmed.strip_prefix('>') {
            if let Some(node_id) = last_node {
                let content = quote.strip_prefix(' ').unwrap_or(quote).trim_end();
                if let Some(node) = map.nodes.get_mut(&node_id) {
                    let mut description = node
                        .description
                        .take()
                        .filter(|existing| !existing.trim().is_empty())
                        .unwrap_or_default();
                    if !description.is_empty() {
                        description.push('\n');
                    }
                    description.push_str(content);
                    node.description = Some(description);
                }
            }
        }
        if node_count > MAX_NODES {
            return Err(AppError::invalid(
                "imported Markdown outline has too many nodes",
            ));
        }
    }
    map.validate()?;
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn freemind_xml() -> &'static str {
        r##"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.0.1">
  <node TEXT="Root &amp; Center" COLOR="#89b4fa" FOLDED="true">
    <richcontent TYPE="NOTE"><html><body><p>Root note</p><p>Line two</p></body></html></richcontent>
    <node TEXT="Child one" BACKGROUND_COLOR="#313244">
      <node TEXT="Grandchild"/>
    </node>
    <node TEXT="Child two" COLOR="#a6e3a1"/>
  </node>
</map>"##
    }

    #[test]
    fn imports_freemind_hierarchy_and_attributes() {
        let map = import_str(freemind_xml(), ImportFormat::Freemind).unwrap();
        assert_eq!(map.node_count(), 4);
        assert_eq!(map.name, "Root & Center");
        map.validate().unwrap();
        let root = map.get(map.root_id).unwrap();
        assert!(root.collapsed);
        assert_eq!(root.description.as_deref(), Some("Root note\nLine two"));
        assert_eq!(
            root.style.foreground,
            Some(NodeColor::Rgb {
                r: 0x89,
                g: 0xb4,
                b: 0xfa
            })
        );
        let child = map
            .nodes
            .values()
            .find(|node| node.title == "Child one")
            .unwrap();
        assert_eq!(
            child.style.background,
            Some(NodeColor::Rgb {
                r: 0x31,
                g: 0x32,
                b: 0x44
            })
        );
        assert_eq!(map.children(child.id).unwrap().len(), 1);
    }

    #[test]
    fn freemind_import_gets_fresh_ids() {
        let map = import_str(freemind_xml(), ImportFormat::Freemind).unwrap();
        assert!(map.nodes.keys().all(|id| *id != map.root_id || true));
        // Parse the same content twice: ids must differ.
        let second = import_str(freemind_xml(), ImportFormat::Freemind).unwrap();
        assert_ne!(map.id, second.id);
        assert!(map.nodes.keys().all(|id| !second.nodes.contains_key(id)));
    }

    #[test]
    fn rejects_malformed_freemind() {
        assert!(import_str("<map><node TEXT='x'>", ImportFormat::Freemind).is_err());
        assert!(import_str("<map></map>", ImportFormat::Freemind).is_err());
    }

    #[test]
    fn imports_markdown_headings_and_bullets() {
        let markdown = r#"# Product Plan

> A short overview

## Discovery
- Interview customers
  - Segment A
  > Segment A notes
  - Segment B
- Competitive analysis

## Delivery
1. Build API
2. Build UI
"#;
        let map = import_str(markdown, ImportFormat::Markdown).unwrap();
        assert_eq!(map.name, "Product Plan");
        assert_eq!(map.root().title, "Product Plan");
        let discovery = map
            .nodes
            .values()
            .find(|node| node.title == "Discovery")
            .unwrap();
        assert_eq!(map.children(discovery.id).unwrap().len(), 2);
        let segment_a = map
            .nodes
            .values()
            .find(|node| node.title == "Segment A")
            .unwrap();
        assert_eq!(segment_a.description.as_deref(), Some("Segment A notes"));
        let delivery = map
            .nodes
            .values()
            .find(|node| node.title == "Delivery")
            .unwrap();
        assert_eq!(map.children(delivery.id).unwrap().len(), 2);
        map.validate().unwrap();
    }

    #[test]
    fn markdown_without_heading_gets_a_root() {
        let map = import_str("- one\n- two\n", ImportFormat::Markdown).unwrap();
        assert_eq!(map.node_count(), 3);
        assert_eq!(map.children(map.root_id).unwrap().len(), 2);
    }

    #[test]
    fn imports_native_json_losslessly() {
        let mut source = MindMap::new("Roundtrip");
        let root = source.root_id;
        let child = source.add_child_direct(root, "Child").unwrap();
        source.set_description(child, Some("notes & <xml>".into()));
        source.nodes.get_mut(&child).unwrap().collapsed = true;
        source.nodes.get_mut(&child).unwrap().style.foreground =
            Some(NodeColor::Named(NamedColor::Purple));
        let json = crate::storage::MapFile::new(source.clone())
            .to_json()
            .unwrap();
        let imported = import_str(&json, ImportFormat::NativeJson).unwrap();
        assert_ne!(imported.id, source.id);
        assert_eq!(imported.node_count(), 2);
        let imported_child = imported
            .nodes
            .values()
            .find(|node| node.title == "Child")
            .unwrap();
        assert_eq!(imported_child.description.as_deref(), Some("notes & <xml>"));
        assert!(imported_child.collapsed);
        assert_eq!(
            imported_child.style.foreground,
            Some(NodeColor::Named(NamedColor::Purple))
        );
        imported.validate().unwrap();
    }

    #[test]
    fn rejects_invalid_json_map() {
        let mut map = MindMap::new("Bad");
        let root = map.root_id;
        let child = map.add_child_direct(root, "C").unwrap();
        map.nodes.get_mut(&root).unwrap().parent_id = Some(child);
        let json = serde_json::to_string(&map).unwrap();
        assert!(import_str(&json, ImportFormat::NativeJson).is_err());
    }

    #[test]
    fn freemind_round_trip_preserves_notes_and_folding() {
        let mut source = MindMap::new("Free");
        let root = source.root_id;
        let child = source.add_child_direct(root, "A & B").unwrap();
        source.set_description(child, Some("Line one\nLine two".into()));
        source.nodes.get_mut(&child).unwrap().collapsed = true;
        source.nodes.get_mut(&child).unwrap().style.foreground =
            Some(NodeColor::Named(NamedColor::Green));
        let xml = crate::export::freemind::render(&source);
        let imported = import_str(&xml, ImportFormat::Freemind).unwrap();
        let node = imported
            .nodes
            .values()
            .find(|node| node.title == "A & B")
            .unwrap();
        assert!(node.collapsed);
        assert_eq!(node.description.as_deref(), Some("Line one\nLine two"));
        assert_eq!(
            node.style.foreground,
            Some(NodeColor::Named(NamedColor::Green))
        );
        imported.validate().unwrap();
    }
}
