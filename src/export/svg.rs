//! Standalone SVG vector export.
//!
//! The renderer reuses the shared layout engine with a pixel-based
//! [`NodeSizer`]. Output contains native SVG rectangles, text, paths and
//! Bezier curves only — never terminal box-drawing art or screenshots.

use crate::domain::{MindMap, Node, NodeColor, Rgb};
use crate::export::{ConnectionStyle, ExportSettings, SvgBackground};
use crate::layout::{
    compute_layout, CellRect, Layout, LayoutConnection, LayoutNode, MeasureContext, MeasuredNode,
    NodeSizer,
};
use crate::text::{display_width, wrap_text, xml_escape};
use crate::themes::Theme;
use std::fmt::Write as _;

const TITLE_FONT: f64 = 14.0;
const TITLE_LINE_HEIGHT: f64 = 20.0;
const META_FONT: f64 = 11.0;
const META_LINE_HEIGHT: f64 = 18.0;
const DESC_FONT: f64 = 11.0;
const DESC_LINE_HEIGHT: f64 = 16.0;
const CHAR_WIDTH: f64 = 8.4;
const PAD_X: u32 = 18;
const PAD_Y: u32 = 14;
const MIN_WIDTH: u32 = 150;
const MAX_TITLE_COLUMNS: usize = 34;
const MAX_DESC_COLUMNS: usize = 38;
const MAX_DESC_LINES: usize = 10;
const PAGE_PAD: u32 = 16;

/// Pixel-based node measurement for SVG.
struct SvgSizer {
    include_descriptions: bool,
    include_fold: bool,
}

impl NodeSizer for SvgSizer {
    fn measure(&self, node: &Node, context: MeasureContext) -> MeasuredNode {
        let title_lines = wrap_text(&node.title, MAX_TITLE_COLUMNS, 3);
        let title_width = title_lines
            .iter()
            .map(|line| display_width(line) as f64 * CHAR_WIDTH)
            .fold(0.0, f64::max);
        let fold_text = if self.include_fold {
            node.fold_label(context.hidden_count)
        } else {
            None
        };
        let has_meta = fold_text.is_some() || (self.include_descriptions && node.has_description());
        let meta_width = fold_text
            .as_ref()
            .map(|text| display_width(text) as f64 * 7.0 + 20.0)
            .unwrap_or(0.0)
            + if self.include_descriptions && node.has_description() {
                18.0
            } else {
                0.0
            };
        let desc_lines = if self.include_descriptions {
            node.description_text()
                .map(|description| wrap_text(description, MAX_DESC_COLUMNS, MAX_DESC_LINES))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let desc_width = desc_lines
            .iter()
            .map(|line| display_width(line) as f64 * CHAR_WIDTH)
            .fold(0.0, f64::max);
        let width =
            (title_width.max(meta_width).max(desc_width) + f64::from(PAD_X) * 2.0).ceil() as u32;
        let height = f64::from(PAD_Y) * 2.0
            + title_lines.len() as f64 * TITLE_LINE_HEIGHT
            + if has_meta { META_LINE_HEIGHT } else { 0.0 }
            + desc_lines.len() as f64 * DESC_LINE_HEIGHT
            + if desc_lines.is_empty() { 0.0 } else { 6.0 };
        MeasuredNode {
            width: width.max(MIN_WIDTH),
            height: height.ceil() as u32,
            title_lines,
        }
    }

    fn horizontal_gap(&self) -> u32 {
        84
    }

    fn vertical_gap(&self) -> u32 {
        26
    }

    fn margin(&self) -> u32 {
        48
    }
}

fn node_color(map: &MindMap, node: &Node, theme: &Theme) -> Rgb {
    if let Some(color) = node.style.foreground {
        return color.rgb();
    }
    if let Some(color) = map.effective_foreground(node.id) {
        return color.rgb();
    }
    if node.id == map.root_id {
        return theme.root;
    }
    let top = map.top_level_ancestor(node.id);
    let index = map
        .children(map.root_id)
        .ok()
        .and_then(|children| children.iter().position(|child| *child == top))
        .unwrap_or(0);
    if theme.palette.is_empty() {
        theme.accent
    } else {
        theme.palette[index % theme.palette.len()]
    }
}

fn connection_color(map: &MindMap, connection: &LayoutConnection, theme: &Theme) -> Rgb {
    map.get(connection.child)
        .and_then(|node| node.style.connection)
        .map(NodeColor::rgb)
        .or_else(|| {
            map.effective_connection_color(connection.child)
                .map(NodeColor::rgb)
        })
        .unwrap_or_else(|| {
            map.get(connection.child)
                .map(|node| node_color(map, node, theme))
                .unwrap_or(theme.connection)
        })
}

fn connection_path(connection: &LayoutConnection, style: ConnectionStyle) -> String {
    let start = connection.start();
    let end = connection.end();
    match style {
        ConnectionStyle::Orthogonal => {
            let mut path = format!("M {} {}", start.0, start.1);
            for point in connection.points.iter().skip(1) {
                let _ = write!(path, " L {} {}", point.0, point.1);
            }
            path
        }
        ConnectionStyle::Straight => format!("M {} {} L {} {}", start.0, start.1, end.0, end.1),
        ConnectionStyle::Curved => {
            let (c1, c2) = if connection.side == crate::layout::Side::Bottom {
                let mid = (start.1 + end.1) / 2;
                ((start.0, mid), (end.0, mid))
            } else {
                let mid = (start.0 + end.0) / 2;
                ((mid, start.1), (mid, end.1))
            };
            format!(
                "M {} {} C {} {}, {} {}, {} {}",
                start.0, start.1, c1.0, c1.1, c2.0, c2.1, end.0, end.1
            )
        }
    }
}

fn render_node(
    out: &mut String,
    map: &MindMap,
    layout_node: &LayoutNode,
    settings: &ExportSettings,
    theme: &Theme,
) {
    let Some(node) = map.get(layout_node.id) else {
        return;
    };
    let rect = layout_node.rect;
    let color = node_color(map, node, theme);
    let fill = node
        .style
        .background
        .map(NodeColor::rgb)
        .unwrap_or(if node.id == map.root_id {
            theme.surface_alt
        } else {
            theme.surface
        });
    let border = node.style.border.map(NodeColor::rgb).unwrap_or(color);
    let is_root = node.id == map.root_id;
    let radius = if is_root { 10 } else { 7 };
    let _ = writeln!(
        out,
        "  <g class=\"node{}\" data-node-id=\"{}\">",
        if is_root { " root" } else { "" },
        node.id
    );
    let _ = writeln!(
        out,
        "    <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>",
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        fill.hex(),
        border.hex(),
        if is_root { 2.6 } else { 1.8 }
    );

    let center_x = f64::from(rect.x) + f64::from(rect.w) / 2.0;
    let mut baseline = f64::from(rect.y) + f64::from(PAD_Y) + TITLE_FONT * 0.82;
    let weight = if is_root { 700 } else { 600 };
    let _ = writeln!(
        out,
        "    <text x=\"{center_x:.1}\" y=\"{baseline:.1}\" fill=\"{}\" font-size=\"{TITLE_FONT}\" font-weight=\"{weight}\" text-anchor=\"middle\">",
        color.hex()
    );
    for (index, line) in layout_node.title_lines.iter().enumerate() {
        let _ = writeln!(
            out,
            "      <tspan x=\"{center_x:.1}\" dy=\"{}\">{}</tspan>",
            if index == 0 { 0.0 } else { TITLE_LINE_HEIGHT },
            xml_escape(line)
        );
    }
    let _ = writeln!(out, "    </text>");
    baseline += TITLE_LINE_HEIGHT * layout_node.title_lines.len().saturating_sub(1) as f64;
    baseline += TITLE_LINE_HEIGHT;

    let fold_text = if settings.include_fold_indicators {
        layout_node.fold_text.clone()
    } else {
        None
    };
    let has_meta = fold_text.is_some() || (settings.include_descriptions && node.has_description());
    if has_meta {
        let mut meta = String::new();
        if let Some(fold) = &fold_text {
            meta.push_str(fold);
        }
        if settings.include_descriptions && node.has_description() {
            if !meta.is_empty() {
                meta.push_str("  ");
            }
            meta.push('▤');
        }
        let _ = writeln!(
            out,
            "    <text x=\"{center_x:.1}\" y=\"{:.1}\" fill=\"{}\" font-size=\"{META_FONT}\" text-anchor=\"middle\" opacity=\"0.9\">{}</text>",
            baseline - 2.0,
            color.hex(),
            xml_escape(&meta)
        );
        baseline += META_LINE_HEIGHT;
    }

    if settings.include_descriptions {
        if let Some(description) = node.description_text() {
            let lines = wrap_text(description, MAX_DESC_COLUMNS, MAX_DESC_LINES);
            let y = baseline + DESC_FONT * 0.9 + 2.0;
            let text_x = f64::from(rect.x) + f64::from(PAD_X);
            let _ = writeln!(
                out,
                "    <text x=\"{text_x:.1}\" y=\"{y:.1}\" fill=\"{}\" font-size=\"{DESC_FONT}\" text-anchor=\"start\" opacity=\"0.82\">",
                theme.muted.hex()
            );
            for (index, line) in lines.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "      <tspan x=\"{text_x:.1}\" dy=\"{}\">{}</tspan>",
                    if index == 0 { 0.0 } else { DESC_LINE_HEIGHT },
                    xml_escape(line)
                );
            }
            let _ = writeln!(out, "    </text>");
        }
    }
    let _ = writeln!(out, "  </g>");
}

/// Render a complete standalone SVG document.
pub fn render(map: &MindMap, settings: &ExportSettings, theme: &Theme) -> String {
    let sizer = SvgSizer {
        include_descriptions: settings.include_descriptions,
        include_fold: settings.include_fold_indicators,
    };
    let layout = compute_layout(map, map.layout, &sizer);
    let include_header = settings.include_title || settings.include_dates;
    let header_height = if include_header { 72 } else { 0 };
    let title_estimate = (display_width(&map.name) as f64 * 15.0 + 90.0).ceil() as u32;
    let document_width = (layout.bounds.w + PAGE_PAD * 2).max(title_estimate.min(2400));
    let document_height = header_height + layout.bounds.h + PAGE_PAD * 2;
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{document_width}\" height=\"{document_height}\" viewBox=\"0 0 {document_width} {document_height}\" role=\"img\" aria-labelledby=\"mindmap-title mindmap-desc\" font-family=\"ui-monospace, SFMono-Regular, Menlo, Consolas, 'DejaVu Sans Mono', monospace\">"
    );
    let _ = writeln!(
        out,
        "  <title id=\"mindmap-title\">{}</title>",
        xml_escape(&map.name)
    );
    let _ = writeln!(
        out,
        "  <desc id=\"mindmap-desc\">Mind map {} generated offline by mindmap. {} nodes.</desc>",
        xml_escape(&map.name),
        map.node_count()
    );
    if let Ok(metadata) = serde_json::to_string(map) {
        let _ = writeln!(
            out,
            "  <metadata id=\"mindmap-data\">{}</metadata>",
            xml_escape(&metadata)
        );
    }
    out.push_str("  <defs><style>text { white-space: pre; }</style></defs>\n");
    if settings.background == SvgBackground::Solid {
        let _ = writeln!(
            out,
            "  <rect x=\"0\" y=\"0\" width=\"{document_width}\" height=\"{document_height}\" fill=\"{}\"/>",
            theme.background.hex()
        );
    }
    let map_title = if settings.include_title {
        Some(map.name.clone())
    } else {
        None
    };
    if let Some(title) = map_title {
        let _ = writeln!(
            out,
            "  <text x=\"{}\" y=\"42\" fill=\"{}\" font-size=\"25\" font-weight=\"700\">{}</text>",
            PAGE_PAD,
            theme.foreground.hex(),
            xml_escape(&title)
        );
    }
    if settings.include_dates {
        let node_word = if map.node_count() == 1 {
            "node"
        } else {
            "nodes"
        };
        let _ = writeln!(
            out,
            "  <text x=\"{}\" y=\"63\" fill=\"{}\" font-size=\"12\">Created {} · Updated {} · {} {node_word}</text>",
            PAGE_PAD,
            theme.muted.hex(),
            map.created_at.format("%Y-%m-%d %H:%M UTC"),
            map.updated_at.format("%Y-%m-%d %H:%M UTC"),
            map.node_count()
        );
    }
    let _ = writeln!(
        out,
        "  <g class=\"diagram\" transform=\"translate({PAGE_PAD},{})\">",
        header_height + PAGE_PAD
    );
    out.push_str("    <g class=\"connections\" fill=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n");
    for connection in &layout.connections {
        let color = connection_color(map, connection, theme);
        let path = connection_path(connection, settings.connections);
        let _ = writeln!(
            out,
            "      <path d=\"{}\" stroke=\"{}\" stroke-width=\"2.2\" opacity=\"0.88\"/>",
            path,
            color.hex()
        );
    }
    out.push_str("    </g>\n");
    out.push_str("    <g class=\"nodes\">\n");
    for id in &layout.order {
        if let Some(node) = layout.get(*id) {
            render_node(&mut out, map, node, settings, theme);
        }
    }
    out.push_str("    </g>\n");
    out.push_str("  </g>\n");
    out.push_str("</svg>\n");
    out
}

/// Layout exposed for tests and advanced callers.
pub fn layout_map(map: &MindMap, include_descriptions: bool) -> Layout {
    let sizer = SvgSizer {
        include_descriptions,
        include_fold: true,
    };
    compute_layout(map, map.layout, &sizer)
}

/// Compute the absolute canvas rectangle of every node; used in tests.
pub fn node_rects(map: &MindMap, include_descriptions: bool) -> Vec<CellRect> {
    layout_map(map, include_descriptions)
        .nodes
        .values()
        .map(|node| node.rect)
        .collect()
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::domain::LayoutKind;
    use crate::export::{ExportSettings, SvgScope};

    fn sample() -> MindMap {
        let mut map = MindMap::new_with_root("My <Project> & Stuff", "Central \"idea\"");
        map.created_at = chrono::DateTime::parse_from_rfc3339("2026-01-02T03:04:05Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        map.updated_at = map.created_at;
        let root = map.root_id;
        let backend = map.add_child_direct(root, "Backend").unwrap();
        let auth = map.add_child_direct(backend, "Auth ✓").unwrap();
        map.set_description(
            auth,
            Some("Token handling & edge cases\n日本語のテスト".into()),
        );
        let db = map.add_child_direct(backend, "Database").unwrap();
        map.nodes.get_mut(&db).unwrap().style.foreground =
            Some(NodeColor::Named(crate::domain::NamedColor::Red));
        map.add_child_direct(root, "Frontend").unwrap();
        map
    }

    fn parse(svg: &str) -> roxmltree::Document<'_> {
        roxmltree::Document::parse(svg).expect("valid SVG XML")
    }

    #[test]
    fn produces_valid_standalone_svg() {
        let map = sample();
        let theme = Theme::builtin("catppuccin").unwrap();
        let svg = render(&map, &ExportSettings::default(), &theme);
        let doc = parse(&svg);
        assert_eq!(doc.root_element().tag_name().name(), "svg");
        assert!(doc.root_element().attribute("viewBox").is_some());
        assert!(svg.starts_with("<?xml"));
        assert!(!svg.contains("<script"));
        assert!(svg.contains("Backend"));
        assert!(svg.contains("Auth ✓"));
        assert!(svg.contains("Frontend"));
    }

    #[test]
    fn escapes_xml_text_and_metadata() {
        let map = sample();
        let theme = Theme::builtin("dark").unwrap();
        let svg = render(&map, &ExportSettings::default(), &theme);
        assert!(svg.contains("My &lt;Project&gt; &amp; Stuff"));
        assert!(svg.contains("Central &quot;idea&quot;"));
        parse(&svg);
    }

    #[test]
    fn includes_descriptions_only_when_requested() {
        let map = sample();
        let theme = Theme::builtin("dark").unwrap();
        let mut settings = ExportSettings::default();
        settings.include_descriptions = false;
        let without = render(&map, &settings, &theme);
        settings.include_descriptions = true;
        let with = render(&map, &settings, &theme);
        let visible_desc = "font-size=\"11\" text-anchor=\"start\"";
        assert!(!without.contains(visible_desc));
        assert!(with.contains(visible_desc));
        assert!(with.contains("Token handling"));
        assert!(with.contains("日本語のテスト"));
        // Metadata always preserves descriptions.
        assert!(without.contains("Token handling"));
        parse(&without);
        parse(&with);
    }

    #[test]
    fn exports_complete_map_even_when_folded() {
        let mut map = sample();
        let backend = map.children(map.root_id).unwrap()[0];
        map.nodes.get_mut(&backend).unwrap().collapsed = true;
        let theme = Theme::builtin("dark").unwrap();
        let mut settings = ExportSettings::default();
        settings.expand_all = true;
        let svg = render(&map, &settings, &theme);
        assert!(svg.contains("Auth ✓"));
        assert!(svg.contains("Database"));
        // Exporting must not mutate folding.
        assert!(map.get(backend).unwrap().collapsed);
    }

    #[test]
    fn honors_current_folding_when_not_expanded() {
        let mut map = sample();
        let backend = map.children(map.root_id).unwrap()[0];
        map.nodes.get_mut(&backend).unwrap().collapsed = true;
        let theme = Theme::builtin("dark").unwrap();
        let mut settings = ExportSettings::default();
        settings.expand_all = false;
        let svg = render(&map, &settings, &theme);
        let sizer = SvgSizer {
            include_descriptions: false,
            include_fold: true,
        };
        let layout = compute_layout(&map, map.layout, &sizer);
        assert!(!layout
            .nodes
            .values()
            .any(|node| node.title_lines.join(" ").contains("Auth")));
        assert!(svg.contains("[+2]"));
    }

    #[test]
    fn visible_scope_is_prepared_before_rendering() {
        let mut map = sample();
        let backend = map.children(map.root_id).unwrap()[0];
        map.nodes.get_mut(&backend).unwrap().collapsed = true;
        let mut settings = ExportSettings::default();
        settings.scope = SvgScope::Visible;
        let prepared = super::super::prepare_svg_map(&map, &settings).unwrap();
        let theme = Theme::builtin("dark").unwrap();
        let svg = render(&prepared, &settings, &theme);
        assert!(!svg.contains("Auth ✓"));
        assert!(svg.contains("Backend"));
    }

    #[test]
    fn subtree_scope_exports_requested_branch() {
        let map = sample();
        let backend = map.children(map.root_id).unwrap()[0];
        let mut settings = ExportSettings::default();
        settings.scope = SvgScope::Subtree;
        settings.subtree_root = Some(backend);
        let prepared = super::super::prepare_svg_map(&map, &settings).unwrap();
        assert_eq!(prepared.root_id, backend);
        assert_eq!(prepared.node_count(), 3);
        let theme = Theme::builtin("dark").unwrap();
        let svg = render(&prepared, &settings, &theme);
        assert!(svg.contains("Auth ✓"));
        assert!(!svg.contains("Frontend"));
    }

    #[test]
    fn custom_colors_appear_in_output() {
        let map = sample();
        let theme = Theme::builtin("dark").unwrap();
        let svg = render(&map, &ExportSettings::default(), &theme);
        // Red Database node.
        assert!(svg.contains("#ef4444"));
    }

    #[test]
    fn nodes_never_overlap_in_svg_layout() {
        for layout_kind in LayoutKind::ALL {
            let mut map = sample();
            map.layout = layout_kind;
            let rects = node_rects(&map, true);
            for (index, a) in rects.iter().enumerate() {
                for b in rects.iter().skip(index + 1) {
                    assert!(!a.intersects(b), "{layout_kind:?}: overlap");
                }
            }
        }
    }

    #[test]
    fn connection_styles_render() {
        let map = sample();
        let theme = Theme::builtin("dark").unwrap();
        for style in [
            ConnectionStyle::Curved,
            ConnectionStyle::Orthogonal,
            ConnectionStyle::Straight,
        ] {
            let mut settings = ExportSettings::default();
            settings.connections = style;
            let svg = render(&map, &settings, &theme);
            assert!(svg.contains("<path"));
            parse(&svg);
        }
    }

    #[test]
    fn transparent_background_omits_full_page_rect() {
        let map = sample();
        let theme = Theme::builtin("dark").unwrap();
        let mut settings = ExportSettings::default();
        settings.background = SvgBackground::Transparent;
        let svg = render(&map, &settings, &theme);
        // The page background color is only used by the full-page rect.
        assert!(!svg.contains(&format!("fill=\"{}\"", theme.background.hex())));
        parse(&svg);
    }

    #[test]
    fn unicode_titles_are_preserved() {
        let mut map = MindMap::new("日本語");
        map.add_child_direct(map.root_id, "プロジェクト").unwrap();
        let theme = Theme::builtin("dark").unwrap();
        let svg = render(&map, &ExportSettings::default(), &theme);
        assert!(svg.contains("プロジェクト"));
        assert!(svg.contains("日本語"));
    }
}
