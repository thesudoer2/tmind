//! Import and export formats.

pub mod freemind;
pub mod graphviz;
pub mod markdown;
pub mod mermaid;
pub mod plain;
pub mod svg;

use crate::domain::MindMap;
use crate::error::{AppError, Result};
use crate::themes::Theme;
use clap::ValueEnum;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Supported export formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ExportFormat {
    #[value(name = "svg")]
    Svg,
    #[value(name = "json")]
    Json,
    #[value(name = "markdown", alias = "md")]
    Markdown,
    #[value(name = "text", alias = "txt")]
    Text,
    #[value(name = "mermaid")]
    Mermaid,
    #[value(name = "dot", alias = "graphviz")]
    Graphviz,
    #[value(name = "mm", alias = "freemind")]
    Freemind,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 7] = [
        ExportFormat::Svg,
        ExportFormat::Json,
        ExportFormat::Markdown,
        ExportFormat::Text,
        ExportFormat::Mermaid,
        ExportFormat::Graphviz,
        ExportFormat::Freemind,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Svg => "SVG",
            ExportFormat::Json => "JSON",
            ExportFormat::Markdown => "Markdown",
            ExportFormat::Text => "Text tree",
            ExportFormat::Mermaid => "Mermaid",
            ExportFormat::Graphviz => "Graphviz DOT",
            ExportFormat::Freemind => "FreeMind",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Svg => "svg",
            ExportFormat::Json => "json",
            ExportFormat::Markdown => "md",
            ExportFormat::Text => "txt",
            ExportFormat::Mermaid => "mmd",
            ExportFormat::Graphviz => "dot",
            ExportFormat::Freemind => "mm",
        }
    }

    pub fn supports_theme(self) -> bool {
        matches!(self, ExportFormat::Svg | ExportFormat::Graphviz)
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str()
        {
            "svg" => Some(ExportFormat::Svg),
            "json" => Some(ExportFormat::Json),
            "md" | "markdown" => Some(ExportFormat::Markdown),
            "txt" | "text" => Some(ExportFormat::Text),
            "mmd" | "mermaid" => Some(ExportFormat::Mermaid),
            "dot" | "gv" => Some(ExportFormat::Graphviz),
            "mm" => Some(ExportFormat::Freemind),
            _ => None,
        }
    }
}

/// What portion of the map is exported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SvgScope {
    #[value(name = "entire")]
    Entire,
    #[value(name = "visible")]
    Visible,
    #[value(name = "subtree")]
    Subtree,
}

impl SvgScope {
    pub fn label(self) -> &'static str {
        match self {
            SvgScope::Entire => "Entire map",
            SvgScope::Visible => "Visible nodes",
            SvgScope::Subtree => "Selected subtree",
        }
    }

    pub fn next(self) -> Self {
        match self {
            SvgScope::Entire => SvgScope::Visible,
            SvgScope::Visible => SvgScope::Subtree,
            SvgScope::Subtree => SvgScope::Entire,
        }
    }
}

/// Theme choice for export; "current" uses the active application theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SvgThemeChoice {
    #[value(name = "current")]
    Current,
    #[value(name = "light")]
    Light,
    #[value(name = "dark")]
    Dark,
}

impl SvgThemeChoice {
    pub fn label(self) -> &'static str {
        match self {
            SvgThemeChoice::Current => "Current",
            SvgThemeChoice::Light => "Light",
            SvgThemeChoice::Dark => "Dark",
        }
    }

    pub fn next(self) -> Self {
        match self {
            SvgThemeChoice::Current => SvgThemeChoice::Light,
            SvgThemeChoice::Light => SvgThemeChoice::Dark,
            SvgThemeChoice::Dark => SvgThemeChoice::Current,
        }
    }

    pub fn resolve(self, current: &Theme) -> Theme {
        match self {
            SvgThemeChoice::Current => current.clone(),
            SvgThemeChoice::Light => Theme::builtin("light").unwrap_or_else(|| current.clone()),
            SvgThemeChoice::Dark => Theme::builtin("dark").unwrap_or_else(|| current.clone()),
        }
    }
}

/// Connection visual style in SVG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ConnectionStyle {
    #[value(name = "curved")]
    Curved,
    #[value(name = "orthogonal")]
    Orthogonal,
    #[value(name = "straight")]
    Straight,
}

impl ConnectionStyle {
    pub fn label(self) -> &'static str {
        match self {
            ConnectionStyle::Curved => "Curved",
            ConnectionStyle::Orthogonal => "Orthogonal",
            ConnectionStyle::Straight => "Straight",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ConnectionStyle::Curved => ConnectionStyle::Orthogonal,
            ConnectionStyle::Orthogonal => ConnectionStyle::Straight,
            ConnectionStyle::Straight => ConnectionStyle::Curved,
        }
    }
}

/// SVG background mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SvgBackground {
    #[value(name = "solid")]
    Solid,
    #[value(name = "transparent")]
    Transparent,
}

impl SvgBackground {
    pub fn label(self) -> &'static str {
        match self {
            SvgBackground::Solid => "Solid",
            SvgBackground::Transparent => "Transparent",
        }
    }

    pub fn next(self) -> Self {
        match self {
            SvgBackground::Solid => SvgBackground::Transparent,
            SvgBackground::Transparent => SvgBackground::Solid,
        }
    }
}

/// All presentation choices for export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportSettings {
    pub scope: SvgScope,
    /// Node used by [`SvgScope::Subtree`]. `None` exports from the root.
    pub subtree_root: Option<Uuid>,
    pub expand_all: bool,
    pub include_descriptions: bool,
    pub include_title: bool,
    pub include_dates: bool,
    pub include_fold_indicators: bool,
    pub background: SvgBackground,
    pub theme: SvgThemeChoice,
    pub connections: ConnectionStyle,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            scope: SvgScope::Entire,
            subtree_root: None,
            expand_all: true,
            include_descriptions: false,
            include_title: true,
            include_dates: true,
            include_fold_indicators: true,
            background: SvgBackground::Solid,
            theme: SvgThemeChoice::Current,
            connections: ConnectionStyle::Curved,
        }
    }
}

/// A fully resolved export request.
#[derive(Debug, Clone)]
pub struct ExportRequest {
    pub map_id: Uuid,
    pub map_name: String,
    pub format: ExportFormat,
    pub path: PathBuf,
    pub settings: ExportSettings,
}

/// Render an export in memory. Current theme is used for "current" color
/// choices and for formats with a color fallback.
pub fn render_export(
    map: &MindMap,
    format: ExportFormat,
    settings: &ExportSettings,
    current_theme: &Theme,
) -> Result<String> {
    match format {
        ExportFormat::Svg => {
            let prepared = prepare_svg_map(map, settings)?;
            let theme = settings.theme.resolve(current_theme);
            Ok(svg::render(&prepared, settings, &theme))
        }
        ExportFormat::Json => {
            let map = map.clone();
            map.validate()?;
            let mut rendered = serde_json::to_string_pretty(&crate::storage::MapFile::new(map))?;
            rendered.push('\n');
            Ok(rendered)
        }
        ExportFormat::Markdown => Ok(markdown::render(map)),
        ExportFormat::Text => Ok(plain::render(map)),
        ExportFormat::Mermaid => Ok(mermaid::render(map)),
        ExportFormat::Graphviz => Ok(graphviz::render(map, settings, current_theme)),
        ExportFormat::Freemind => Ok(freemind::render(map)),
    }
}

/// Build the map actually used by the SVG renderer.
fn prepare_svg_map(map: &MindMap, settings: &ExportSettings) -> Result<MindMap> {
    let selected = settings.subtree_root.unwrap_or(map.root_id);
    let mut prepared = match settings.scope {
        SvgScope::Entire => map.clone(),
        SvgScope::Visible => visible_only_map(map),
        SvgScope::Subtree => map.subtree_as_map(selected)?,
    };
    if settings.expand_all {
        prepared.unfold_all();
    }
    prepared.validate()?;
    Ok(prepared)
}

/// Keep only currently visible nodes, dropping descendants of folded branches.
fn visible_only_map(map: &MindMap) -> MindMap {
    let mut visible: HashSet<Uuid> = HashSet::new();
    let mut stack = vec![map.root_id];
    while let Some(id) = stack.pop() {
        if !visible.insert(id) {
            continue;
        }
        if let Some(node) = map.get(id) {
            if !node.collapsed {
                stack.extend(node.children.iter().copied());
            }
        }
    }
    let mut result = map.clone();
    result.nodes.retain(|id, node| {
        if !visible.contains(id) {
            return false;
        }
        node.children.retain(|child| visible.contains(child));
        // A folded node has no exported children in "visible" mode, so it is a
        // leaf in the output.
        if node.collapsed {
            node.children.clear();
        }
        node.collapsed = false;
        true
    });
    result
}

/// Export a map to disk atomically.
pub fn export_to_file(
    map: &MindMap,
    format: ExportFormat,
    settings: &ExportSettings,
    current_theme: &Theme,
    path: &Path,
) -> Result<()> {
    let rendered = render_export(map, format, settings, current_theme)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            return Err(AppError::NotFound(format!(
                "export directory {}",
                parent.display()
            )));
        }
    }
    crate::storage::persistence::atomic_write(path, rendered.as_bytes())
}

/// Suggested filename safe for all common filesystems.
pub fn default_filename(map_name: &str, format: ExportFormat) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in map_name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug = "mindmap".to_string();
    }
    format!("{slug}.{}", format.extension())
}

/// Replace a filename extension when the user switches export format.
pub fn with_format_extension(path: &Path, format: ExportFormat) -> PathBuf {
    if path.extension().and_then(|ext| ext.to_str()).is_some() {
        path.with_extension(format.extension())
    } else {
        let mut path = path.to_path_buf();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("mindmap");
        path.set_file_name(format!("{name}.{}", format.extension()));
        path
    }
}

pub fn path_exists(path: &Path) -> bool {
    fs::metadata(path).is_ok()
}

/// True when exporting will overwrite a file.
pub fn would_overwrite(path: &Path) -> bool {
    path.is_file()
}

/// Human-readable format compatibility notes shown in the export dialog/help.
pub fn format_notes(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Svg => {
            "Vector output with colors, descriptions, folding and themes. Fully offline and standalone."
        }
        ExportFormat::Json => {
            "Native lossless format: hierarchy, descriptions, colors, folding and timestamps."
        }
        ExportFormat::Markdown => {
            "Hierarchical list with descriptions. Node colors and folding are not represented."
        }
        ExportFormat::Text => {
            "Readable Unicode tree with descriptions. Colors and folding states are omitted."
        }
        ExportFormat::Mermaid => {
            "Mermaid mindmap diagram. Descriptions, colors and folding are omitted."
        }
        ExportFormat::Graphviz => {
            "DOT graph preserves hierarchy, colors and descriptions as tooltips. Folding is shown as labels."
        }
        ExportFormat::Freemind => {
            "FreeMind .mm preserves hierarchy, descriptions, colors and folded branches."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_and_detection() {
        for format in ExportFormat::ALL {
            assert_eq!(
                ExportFormat::from_extension(format.extension()),
                Some(format)
            );
        }
        assert_eq!(
            ExportFormat::from_extension("markdown"),
            Some(ExportFormat::Markdown)
        );
        assert_eq!(ExportFormat::from_extension("xyz"), None);
    }

    #[test]
    fn default_filenames_are_safe() {
        assert_eq!(
            default_filename("My Project: Plan #1", ExportFormat::Svg),
            "my-project-plan-1.svg"
        );
        assert_eq!(
            default_filename("日本語", ExportFormat::Markdown),
            "mindmap.md"
        );
    }

    #[test]
    fn format_switching_replaces_extension() {
        let path = Path::new("out/map.svg");
        assert_eq!(
            with_format_extension(path, ExportFormat::Markdown),
            PathBuf::from("out/map.md")
        );
        assert_eq!(
            with_format_extension(Path::new("out/map"), ExportFormat::Json),
            PathBuf::from("out/map.json")
        );
    }

    #[test]
    fn visible_scope_drops_hidden_descendants() {
        let mut map = MindMap::new("Visible");
        let root = map.root_id;
        let child = map.add_child_direct(root, "Child").unwrap();
        map.add_child_direct(child, "Hidden").unwrap();
        map.nodes.get_mut(&child).unwrap().collapsed = true;
        let prepared = visible_only_map(&map);
        assert_eq!(prepared.nodes.len(), 2);
        assert!(prepared.nodes.values().all(|node| node.title != "Hidden"));
        prepared.validate().unwrap();
    }
}
