//! Application state, command dispatch and shared keyboard/mouse routing.
//!
//! Every interaction (keyboard, mouse, context menu, CLI-triggered editor
//! opening) funnels through this module. Rendering lives in [`crate::ui`] and
//! only reads application state.

use crate::commands::operations::{apply_node_style, place_branch, set_colors_with_fill};
use crate::commands::{
    create_child, create_sibling, delete_node, duplicate_node, edit_description, edit_title,
    expand_to_depth, history, move_node, paste_subtree, reorder_sibling, reveal_ancestors,
    set_all_folded, set_collapsed_branch, set_colors, toggle_fold, ColorSlot, EditCommand,
};
use crate::config::{Config, Paths};
use crate::domain::{
    BranchSide, LayoutKind, MindMap, NamedColor, NodeColor, NodeStyle, Rgb, SearchHit,
    SubtreeSnapshot,
};
use crate::editing::TextArea;
use crate::error::{AppError, Result};
use crate::export::{
    default_filename, export_to_file, with_format_extension, ConnectionStyle, ExportFormat,
    ExportSettings, SvgScope,
};
use crate::import;
use crate::import::suggestions::{self, Suggestions};
use crate::input::keyboard::{resolve_sequence, SequenceResult};
use crate::input::{
    keymap::{Action, KeyCombo, KeyContext, Keymaps},
    ClickTracker,
};
use crate::layout::{find_in_direction, Direction, NodeIndicator, Viewport};
use crate::storage::{MapEntry, MapSummary, Store};
use crate::themes::{ColorCapability, ColorPair, Theme, UiTheme};
use crate::ui::canvas::{DetailLevel, TerminalSizer};
use crate::ui::widgets::{Button, UiHit};
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use uuid::Uuid;

const AUTOSAVE_MIN_INTERVAL: Duration = Duration::from_millis(200);
const NOTICE_TTL: Duration = Duration::from_secs(6);
const PAN_STEP: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Editor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeLevel {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct Notice {
    pub text: String,
    pub level: NoticeLevel,
    pub created: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortMode {
    #[default]
    Updated,
    Name,
    Created,
}

impl SortMode {
    pub const ALL: [SortMode; 3] = [SortMode::Updated, SortMode::Name, SortMode::Created];

    pub fn label(self) -> &'static str {
        match self {
            SortMode::Updated => "Recently modified",
            SortMode::Name => "Name",
            SortMode::Created => "Date created",
        }
    }

    pub fn next(self) -> Self {
        match self {
            SortMode::Updated => SortMode::Name,
            SortMode::Name => SortMode::Created,
            SortMode::Created => SortMode::Updated,
        }
    }
}

#[derive(Debug, Default)]
pub struct HomeState {
    pub entries: Vec<MapEntry>,
    pub order: Vec<usize>,
    pub selected: usize,
    pub query: String,
    pub sort: SortMode,
    pub error: Option<String>,
}

impl HomeState {
    pub fn rebuild(&mut self) {
        let query = self.query.trim().to_lowercase();
        self.order = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                if query.is_empty() {
                    return true;
                }
                match entry {
                    MapEntry::Valid(summary) => {
                        summary.name.to_lowercase().contains(&query)
                            || summary
                                .description
                                .as_deref()
                                .map(|description| description.to_lowercase().contains(&query))
                                .unwrap_or(false)
                    }
                    MapEntry::Broken(broken) => broken
                        .path
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&query),
                }
            })
            .map(|(index, _)| index)
            .collect();
        let entries = &self.entries;
        match self.sort {
            SortMode::Updated => self.order.sort_by(|a, b| {
                updated_at(&entries[*b])
                    .cmp(&updated_at(&entries[*a]))
                    .then_with(|| name_of(&entries[*a]).cmp(&name_of(&entries[*b])))
            }),
            SortMode::Name => self.order.sort_by(|a, b| {
                name_of(&entries[*a])
                    .to_lowercase()
                    .cmp(&name_of(&entries[*b]).to_lowercase())
                    .then_with(|| name_of(&entries[*a]).cmp(&name_of(&entries[*b])))
            }),
            SortMode::Created => self.order.sort_by(|a, b| {
                created_at(&entries[*b])
                    .cmp(&created_at(&entries[*a]))
                    .then_with(|| name_of(&entries[*a]).cmp(&name_of(&entries[*b])))
            }),
        }
        if self.selected >= self.order.len() {
            self.selected = self.order.len().saturating_sub(1);
        }
    }

    pub fn visible_entries(&self) -> impl Iterator<Item = &MapEntry> {
        self.order
            .iter()
            .filter_map(|index| self.entries.get(*index))
    }

    pub fn selected_entry(&self) -> Option<&MapEntry> {
        self.order
            .get(self.selected)
            .and_then(|index| self.entries.get(*index))
    }

    pub fn selected_summary(&self) -> Option<&MapSummary> {
        match self.selected_entry() {
            Some(MapEntry::Valid(summary)) => Some(summary),
            _ => None,
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.order.is_empty() {
            self.selected = 0;
            return;
        }
        let next = self.selected as isize + delta;
        self.selected = next.clamp(0, self.order.len() as isize - 1) as usize;
    }

    pub fn select_id(&mut self, id: Uuid) -> bool {
        if let Some(position) = self.order.iter().position(|index| {
            self.entries
                .get(*index)
                .and_then(MapEntry::id)
                .map(|entry_id| entry_id == id)
                .unwrap_or(false)
        }) {
            self.selected = position;
            true
        } else {
            false
        }
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

fn name_of(entry: &MapEntry) -> String {
    entry.display_name()
}

fn updated_at(entry: &MapEntry) -> chrono::DateTime<chrono::Utc> {
    match entry {
        MapEntry::Valid(summary) => summary.updated_at,
        MapEntry::Broken(_) => chrono::DateTime::<chrono::Utc>::MIN_UTC,
    }
}

fn created_at(entry: &MapEntry) -> chrono::DateTime<chrono::Utc> {
    match entry {
        MapEntry::Valid(summary) => summary.created_at,
        MapEntry::Broken(_) => chrono::DateTime::<chrono::Utc>::MIN_UTC,
    }
}

#[derive(Debug)]
pub struct EditorState {
    pub map: MindMap,
    pub selected: Uuid,
    pub marked: BTreeSet<Uuid>,
    pub viewport: Viewport,
    pub history: history::History,
    pub layout: crate::layout::Layout,
    pub layout_dirty: bool,
    pub dirty: bool,
    pub last_change: Instant,
    pub last_save: Instant,
    pub detail: DetailLevel,
    pub description_panel: bool,
    pub description_scroll: usize,
    pub show_minimap: bool,
    pub search_query: String,
    pub search_hits: Vec<SearchHit>,
    pub search_index: usize,
    pub read_warning: Option<String>,
    pub center_pending: bool,
    pub canvas_area: Rect,
    pub description_area: Rect,
    pub minimap_area: Rect,
}

impl EditorState {
    pub fn new(map: MindMap, config: &Config, warning: Option<String>) -> Self {
        let selected = map.root_id;
        Self {
            map,
            selected,
            marked: BTreeSet::new(),
            viewport: Viewport::default(),
            history: history::History::new(config.history_limit.max(1)),
            layout: crate::layout::Layout::default(),
            layout_dirty: true,
            dirty: false,
            last_change: Instant::now(),
            last_save: Instant::now(),
            detail: DetailLevel::Normal,
            description_panel: config.description_panel,
            description_scroll: 0,
            show_minimap: config.show_minimap,
            search_query: String::new(),
            search_hits: Vec::new(),
            search_index: 0,
            read_warning: warning,
            center_pending: true,
            canvas_area: Rect::default(),
            description_area: Rect::default(),
            minimap_area: Rect::default(),
        }
    }

    fn toggle_mark(&mut self) {
        if !self.marked.remove(&self.selected) {
            self.marked.insert(self.selected);
        }
    }

    pub fn refresh_layout(&mut self, config: &Config) {
        self.marked.retain(|id| self.map.contains(*id));
        let previous = self
            .layout
            .get(self.selected)
            .zip(self.layout.get(self.map.root_id))
            .map(|(node, root)| (node.side, root.rect.center()));
        let sizer = TerminalSizer::from_config(config, self.detail);
        self.layout = crate::layout::compute_layout(&self.map, self.map.layout, &sizer);
        self.layout_dirty = false;
        if self.viewport.fitted() {
            self.viewport.fit(&self.layout.bounds);
            return;
        }
        if self.center_pending {
            if let Some(root) = self.layout.get(self.map.root_id) {
                self.viewport.center_on(&root.rect);
            }
            self.center_pending = false;
        } else if self.map.layout == LayoutKind::Balanced {
            // Moving the outermost branch changes the layout origin. Keep the
            // root under the same screen cell as the branch crosses it.
            if let Some((side, (x, y))) = previous {
                let changed = self
                    .layout
                    .get(self.selected)
                    .is_some_and(|node| node.depth > 0 && node.side != side);
                if let Some(root) = self.layout.get(self.map.root_id).filter(|_| changed) {
                    let (old_x, old_y) = self.viewport.project(x, y);
                    let (new_x, new_y) = self
                        .viewport
                        .project(root.rect.center_x(), root.rect.center_y());
                    self.viewport.pan(new_x - old_x, new_y - old_y);
                }
            }
        }
        self.reveal_selection();
    }

    fn reveal_selection(&mut self) {
        if let Some(node) = self.layout.get(self.selected) {
            self.viewport.ensure_visible(&node.rect, 2);
        }
    }

    pub fn resize_canvas(&mut self, width: u16, height: u16) {
        let view = &mut self.viewport;
        if (view.width, view.height) == (width, height) {
            return;
        }
        if view.fitted() {
            view.set_size(width, height);
            view.fit(&self.layout.bounds);
            return;
        }
        let was_visible = self
            .layout
            .get(self.selected)
            .is_some_and(|node| view.rect_to_screen(&node.rect).is_some());
        view.pan(
            (i32::from(view.width) - i32::from(width)) / 2,
            (i32::from(view.height) - i32::from(height)) / 2,
        );
        view.set_size(width, height);
        if was_visible {
            self.reveal_selection();
        }
    }

    pub fn nodes(&self) -> usize {
        self.map.nodes.len()
    }

    pub fn selected_title(&self) -> String {
        self.map
            .get(self.selected)
            .map(|node| node.title.clone())
            .unwrap_or_default()
    }

    pub fn selected_path(&self) -> String {
        self.map.path_titles(self.selected)
    }

    pub fn mark_changed(&mut self) {
        self.dirty = true;
        self.last_change = Instant::now();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    NewMap,
    RenameMap,
    MapDescription,
    NodeTitle(Uuid),
    HomeSearch,
    EditorSearch,
    ImportPath,
    ExpandDepth,
}

#[derive(Debug)]
pub struct PromptState {
    pub kind: PromptKind,
    pub input: TextArea,
    pub error: Option<String>,
    pub original_query: String,
    pub(crate) suggestions: Option<Box<Suggestions>>,
}

impl PromptState {
    pub fn single(kind: PromptKind, text: impl Into<String>, multiline: bool) -> Self {
        let mut state = Self {
            kind,
            input: TextArea::new(text, multiline),
            error: None,
            original_query: String::new(),
            suggestions: (kind == PromptKind::ImportPath).then(Box::default),
        };
        state.update_suggestions();
        state
    }

    fn update_suggestions(&mut self) {
        if let Some(files) = &mut self.suggestions {
            files.update(&self.input.text);
        }
    }

    fn complete_path(&mut self, index: usize) {
        if let Some(path) = self
            .suggestions
            .as_ref()
            .and_then(|files| files.complete(index))
        {
            self.input.set_text(path);
            self.error = None;
            self.update_suggestions();
        }
    }

    pub fn title(&self) -> &'static str {
        match self.kind {
            PromptKind::NewMap => "New mind map",
            PromptKind::RenameMap => "Rename mind map",
            PromptKind::MapDescription => "Map description",
            PromptKind::NodeTitle(_) => "Edit node title",
            PromptKind::HomeSearch => "Search mind maps",
            PromptKind::EditorSearch => "Search nodes and notes",
            PromptKind::ImportPath => "Import mind map",
            PromptKind::ExpandDepth => "Expand branches to depth",
        }
    }

    pub fn hint(&self) -> &'static str {
        match self.kind {
            PromptKind::NewMap => "A unique name for the new map. Enter creates and opens it.",
            PromptKind::RenameMap => "Enter saves, Esc cancels.",
            PromptKind::MapDescription => "Optional notes. Ctrl+S saves, Esc cancels.",
            PromptKind::NodeTitle(_) => "Enter saves, Esc cancels.",
            PromptKind::HomeSearch => "Type to filter. Enter keeps the search, Esc clears it.",
            PromptKind::EditorSearch => {
                "Searches titles and notes. Enter jumps to the first match; F3/Shift+F3 cycles."
            }
            PromptKind::ImportPath => {
                "Type a path or part of a name. ↑↓ select · Tab complete · Enter open · Esc cancel"
            }
            PromptKind::ExpandDepth => "0 folds root children, 1 exposes level 1, and so on.",
        }
    }

    pub fn multiline(&self) -> bool {
        self.input.multiline
    }
}

#[derive(Debug)]
pub struct DescriptionState {
    pub id: Uuid,
    pub title: String,
    pub input: TextArea,
    pub preview: bool,
    pub discard_armed: bool,
    pub original: String,
}

impl DescriptionState {
    pub fn changed(&self) -> bool {
        self.input.text != self.original
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorTarget {
    Node(Uuid),
    Map(Uuid),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorFocus {
    Slot,
    Palette,
    Custom,
}

#[derive(Debug)]
pub struct ColorPickerState {
    pub target: ColorTarget,
    pub slot: ColorSlot,
    pub branch: bool,
    pub focus: ColorFocus,
    pub index: usize,
    pub suggestions: Vec<(String, ColorPair)>,
    pub saved_colors: Vec<Rgb>,
    pub recent_colors: Vec<NodeStyle>,
    pub custom: TextArea,
    pub error: Option<String>,
}

impl ColorPickerState {
    pub const DEFAULT_INDEX: usize = 0;

    pub fn new(target: ColorTarget, slot: ColorSlot, branch: bool, theme: &Theme) -> Self {
        Self {
            target,
            slot,
            branch,
            focus: if matches!(target, ColorTarget::Node(_)) {
                ColorFocus::Slot
            } else {
                ColorFocus::Palette
            },
            index: usize::from(slot != ColorSlot::Recently),
            suggestions: if matches!(target, ColorTarget::Node(_)) {
                theme.suggestions()
            } else {
                Vec::new()
            },
            saved_colors: Vec::new(),
            recent_colors: Vec::new(),
            custom: TextArea::single_line(""),
            error: None,
        }
    }

    pub fn first_named(&self) -> usize {
        1 + self.suggestions.len()
    }

    pub fn first_saved(&self) -> usize {
        self.first_named() + NamedColor::ALL.len()
    }

    pub fn custom_index(&self) -> usize {
        self.first_saved() + self.saved_colors.len()
    }

    pub fn columns(width: u16) -> usize {
        usize::from((width.saturating_sub(6) / 14).clamp(1, 4))
    }

    fn row_stride(&self, width: u16) -> usize {
        if self.slot == ColorSlot::Recently {
            1
        } else {
            Self::columns(width)
        }
    }

    pub fn color(&self, index: usize) -> Option<NodeColor> {
        if index == Self::DEFAULT_INDEX {
            return None;
        }
        if let Some((_, pair)) = self.suggestions.get(index - 1) {
            return Some(NodeColor::from_rgb(if self.slot == ColorSlot::Background {
                pair.fill
            } else {
                pair.text
            }));
        }
        if index >= self.first_saved() {
            return self
                .saved_colors
                .get(index - self.first_saved())
                .copied()
                .map(NodeColor::from_rgb);
        }
        NamedColor::ALL
            .get(index - self.first_named())
            .copied()
            .map(NodeColor::Named)
    }

    fn select(&mut self, index: usize) {
        if self.slot == ColorSlot::Recently {
            self.index = index.min(self.recent_colors.len().saturating_sub(1));
            self.focus = ColorFocus::Palette;
        } else if index >= self.custom_index() {
            self.focus = ColorFocus::Custom;
        } else {
            self.index = index;
            self.focus = ColorFocus::Palette;
        }
        self.error = None;
    }

    fn select_slot(&mut self, slot: ColorSlot) {
        if self.slot != slot && (slot == ColorSlot::Recently || self.slot == ColorSlot::Recently) {
            self.index = usize::from(slot != ColorSlot::Recently);
        }
        self.slot = slot;
        self.error = None;
    }

    fn cycle_focus(&mut self, backwards: bool) {
        let has_slots = matches!(self.target, ColorTarget::Node(_));
        self.focus = match (self.focus, backwards) {
            (ColorFocus::Palette, _) if self.slot == ColorSlot::Recently => ColorFocus::Slot,
            (ColorFocus::Slot, _) if self.slot == ColorSlot::Recently => ColorFocus::Palette,
            (ColorFocus::Custom, false) | (ColorFocus::Palette, true) if has_slots => {
                ColorFocus::Slot
            }
            (ColorFocus::Palette, _) | (ColorFocus::Slot, true) => ColorFocus::Custom,
            _ => ColorFocus::Palette,
        };
        self.error = None;
    }
}

#[derive(Debug)]
pub struct ConfirmState {
    pub kind: ConfirmKind,
    pub yes: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmKind {
    DeleteMap(Uuid),
    DeleteNode(Uuid),
    OverwriteExport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportField {
    Format,
    Path,
    Scope,
    ExpandAll,
    Descriptions,
    Title,
    Dates,
    FoldIndicators,
    Background,
    Theme,
    Connections,
    Export,
    Cancel,
}

impl ExportField {
    pub const ALL: [ExportField; 13] = [
        ExportField::Format,
        ExportField::Path,
        ExportField::Scope,
        ExportField::ExpandAll,
        ExportField::Descriptions,
        ExportField::Title,
        ExportField::Dates,
        ExportField::FoldIndicators,
        ExportField::Background,
        ExportField::Theme,
        ExportField::Connections,
        ExportField::Export,
        ExportField::Cancel,
    ];

    pub fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|field| *field == self)
            .unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub fn previous(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|field| *field == self)
            .unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone)]
pub struct ExportState {
    pub format: ExportFormat,
    pub path: TextArea,
    pub settings: ExportSettings,
    pub field: ExportField,
    pub map_id: Option<Uuid>,
    pub map_name: String,
    pub from_home: bool,
    pub error: Option<String>,
}

impl ExportState {
    pub fn new(format: ExportFormat, path: PathBuf, map_name: String) -> Self {
        Self {
            format,
            path: TextArea::single_line(path.to_string_lossy().to_string()),
            settings: ExportSettings::default(),
            field: ExportField::Format,
            map_id: None,
            map_name,
            from_home: false,
            error: None,
        }
    }

    pub fn title(&self) -> &'static str {
        "Export mind map"
    }
}

#[derive(Debug)]
pub struct ThemePickerState {
    pub names: Vec<String>,
    pub index: usize,
}

impl ThemePickerState {
    pub fn current_name(&self) -> Option<&str> {
        self.names.get(self.index).map(String::as_str)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingField {
    Theme,
    Layout,
    Mouse,
    Autosave,
    AutosaveDelay,
    BackupRetention,
    HistoryLimit,
    HorizontalGap,
    VerticalGap,
    NodeWidth,
    Minimap,
    NotesPanel,
    ColorMode,
    Save,
    Cancel,
}

impl SettingField {
    pub const ALL: [SettingField; 15] = [
        SettingField::Theme,
        SettingField::Layout,
        SettingField::Mouse,
        SettingField::Autosave,
        SettingField::AutosaveDelay,
        SettingField::BackupRetention,
        SettingField::HistoryLimit,
        SettingField::HorizontalGap,
        SettingField::VerticalGap,
        SettingField::NodeWidth,
        SettingField::Minimap,
        SettingField::NotesPanel,
        SettingField::ColorMode,
        SettingField::Save,
        SettingField::Cancel,
    ];

    pub fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|field| *field == self)
            .unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub fn previous(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|field| *field == self)
            .unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn label(self) -> &'static str {
        match self {
            SettingField::Theme => "Theme",
            SettingField::Layout => "Default layout",
            SettingField::Mouse => "Mouse capture",
            SettingField::Autosave => "Autosave",
            SettingField::AutosaveDelay => "Autosave delay",
            SettingField::BackupRetention => "Backup retention",
            SettingField::HistoryLimit => "Undo history limit",
            SettingField::HorizontalGap => "Horizontal gap",
            SettingField::VerticalGap => "Vertical gap",
            SettingField::NodeWidth => "Node maximum width",
            SettingField::Minimap => "Show minimap",
            SettingField::NotesPanel => "Show notes panel",
            SettingField::ColorMode => "Color mode",
            SettingField::Save => "Save settings",
            SettingField::Cancel => "Cancel",
        }
    }
}

#[derive(Debug)]
pub struct SettingsState {
    pub config: Config,
    pub field: SettingField,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpFocus {
    Search,
    List,
}

#[derive(Debug)]
pub struct HelpState {
    pub query: TextArea,
    pub focus: HelpFocus,
    pub selected: usize,
    pub scroll: usize,
}

impl HelpState {
    pub fn new() -> Self {
        Self {
            query: TextArea::single_line(""),
            focus: HelpFocus::Search,
            selected: 0,
            scroll: 0,
        }
    }
}

impl Default for HelpState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextTarget {
    Home,
    Node(Uuid),
    Canvas,
}

#[derive(Debug, Clone)]
pub struct ContextItem {
    pub action: Action,
    pub label: String,
    pub hint: String,
    pub enabled: bool,
}

#[derive(Debug)]
pub struct ContextMenuState {
    pub target: ContextTarget,
    pub items: Vec<ContextItem>,
    pub selected: usize,
    pub position: (u16, u16),
    pub size: (u16, u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoveState {
    pub node: Uuid,
    pub destination: Uuid,
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Mode {
    Normal,
    Prompt(PromptState),
    Description(DescriptionState),
    Confirm(ConfirmState),
    ColorPicker(ColorPickerState),
    Export(ExportState),
    ThemePicker(ThemePickerState),
    Settings(SettingsState),
    Help(HelpState),
    ContextMenu(ContextMenuState),
    MoveMove(MoveState),
}

#[derive(Debug, Clone, Copy)]
pub enum NodeDropTarget {
    Parent(Uuid),
    Branch(BranchSide),
}

#[derive(Debug, Clone, Copy)]
pub struct NodeDragState {
    pub node: Uuid,
    pub active: bool,
    pub target: Option<NodeDropTarget>,
}

#[derive(Debug, Clone, Copy)]
pub struct PanDragState {
    pub start: (u16, u16),
    pub viewport: (i32, i32),
}

pub struct App {
    pub paths: Paths,
    pub config: Config,
    pub store: Store,
    pub keymaps: Keymaps,
    pub theme: Theme,
    pub ui_theme: UiTheme,
    pub config_warnings: Vec<String>,
    pub screen: Screen,
    pub mode: Mode,
    pub home: HomeState,
    pub editor: Option<EditorState>,
    pub clipboard: Option<SubtreeSnapshot>,
    pub text_clipboard: String,
    pub notice: Option<Notice>,
    pub should_quit: bool,
    pub mouse_capture: bool,
    pub click: ClickTracker,
    pub node_drag: Option<NodeDragState>,
    pub pan_drag: Option<PanDragState>,
    pub pending_sequence: Vec<KeyCombo>,
    pub ui_hits: Vec<(Rect, UiHit)>,
    pub last_area: Rect,
    pub pending_export: Option<ExportState>,
    pub warnings_shown: bool,
}

impl App {
    pub fn new(paths: Paths, config: Config, store: Store, warnings: Vec<String>) -> Result<Self> {
        let (theme, mut theme_warnings) =
            Theme::resolve(&config.theme, config.custom_theme.as_ref());
        let capability = ColorCapability::detect(config.color_mode);
        let ui_theme = UiTheme::new(theme.clone(), capability);
        let mut all_warnings = warnings;
        all_warnings.append(&mut theme_warnings);
        let keymaps = Keymaps::build(&config);
        all_warnings.extend(keymaps.warnings.clone());
        let mouse_capture = config.mouse;
        let mut app = Self {
            paths,
            config,
            store,
            keymaps,
            theme,
            ui_theme,
            config_warnings: all_warnings,
            screen: Screen::Home,
            mode: Mode::Normal,
            home: HomeState::default(),
            editor: None,
            clipboard: None,
            text_clipboard: String::new(),
            notice: None,
            should_quit: false,
            mouse_capture,
            click: ClickTracker::new(),
            node_drag: None,
            pan_drag: None,
            pending_sequence: Vec::new(),
            ui_hits: Vec::new(),
            last_area: Rect::new(0, 0, 80, 24),
            pending_export: None,
            warnings_shown: false,
        };
        app.refresh_home();
        Ok(app)
    }

    pub fn notify(&mut self, level: NoticeLevel, text: impl Into<String>) {
        self.notice = Some(Notice {
            text: text.into(),
            level,
            created: Instant::now(),
        });
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.notify(NoticeLevel::Info, text);
    }

    pub fn warn(&mut self, text: impl Into<String>) {
        self.notify(NoticeLevel::Warning, text);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.notify(NoticeLevel::Error, text);
    }

    pub fn show_startup_warnings(&mut self) {
        if self.warnings_shown || self.config_warnings.is_empty() {
            return;
        }
        self.warnings_shown = true;
        let message = self.config_warnings.join(" · ");
        self.warn(message);
    }

    pub fn refresh_home(&mut self) {
        let previous = self.home.selected_entry().and_then(MapEntry::id);
        match self.store.list_entries() {
            Ok(entries) => {
                self.home.entries = entries;
                self.home.error = None;
            }
            Err(err) => {
                self.home.error = Some(err.to_string());
                self.error(format!("Could not list mind maps: {err}"));
            }
        }
        self.home.rebuild();
        if let Some(id) = previous {
            self.home.select_id(id);
        }
    }

    pub fn open_map_id(&mut self, id: Uuid) -> bool {
        match self.store.load(id) {
            Ok(loaded) => {
                let warning = loaded.warning;
                let mut editor = EditorState::new(loaded.map, &self.config, warning);
                let map_theme = editor.map.theme.clone();
                if map_theme.is_some() {
                    self.apply_theme_name(map_theme.as_deref().unwrap_or_default());
                } else {
                    self.apply_config_theme();
                }
                let map_id = editor.map.id;
                let map_name = editor.map.name.clone();
                // Select the root and fit it into view when the map opens.
                editor.selected = editor.map.root_id;
                editor.center_pending = true;
                self.editor = Some(editor);
                self.screen = Screen::Editor;
                self.mode = Mode::Normal;
                self.pending_sequence.clear();
                self.sync_editor_layout();
                self.info(format!("Opened '{map_name}'"));
                let _ = map_id;
                true
            }
            Err(err) => {
                self.error(format!("Could not open mind map: {err}"));
                false
            }
        }
    }

    pub fn open_map_by_name(&mut self, name: &str) -> bool {
        match self.store.resolve(name) {
            Ok(summary) => self.open_map_id(summary.id),
            Err(err) => {
                self.error(err.to_string());
                false
            }
        }
    }

    pub fn apply_config_theme(&mut self) {
        let name = self.config.theme.clone();
        self.apply_theme_name(&name);
    }

    pub fn apply_theme_name(&mut self, name: &str) {
        let (theme, warnings) = Theme::resolve(name, self.config.custom_theme.as_ref());
        for warning in warnings {
            self.warn(warning);
        }
        self.theme = theme.clone();
        self.ui_theme = UiTheme::new(theme, ColorCapability::detect(self.config.color_mode));
    }

    pub fn sync_editor_layout(&mut self) {
        let config = &self.config;
        if let Some(editor) = self.editor.as_mut() {
            if editor.layout_dirty || editor.layout.order.is_empty() {
                editor.refresh_layout(config);
            }
        }
    }

    pub fn prepare_render(&mut self) {
        self.sync_editor_layout();
        if let Some(notice) = &self.notice {
            if notice.created.elapsed() > NOTICE_TTL {
                self.notice = None;
            }
        }
    }

    pub fn save_editor(&mut self, manual: bool) -> bool {
        let save_result = {
            let Some(editor) = self.editor.as_mut() else {
                return true;
            };
            if !editor.dirty {
                true
            } else {
                match self.store.save(&mut editor.map) {
                    Ok(()) => {
                        editor.dirty = false;
                        editor.last_save = Instant::now();
                        true
                    }
                    Err(err) => {
                        self.error(format!("Save failed: {err}"));
                        false
                    }
                }
            }
        };
        if save_result && manual {
            if let Some(editor) = &self.editor {
                self.info(format!("Saved '{}'", editor.map.name));
            }
        }
        save_result
    }

    pub fn tick(&mut self) {
        if let Some(notice) = &self.notice {
            if notice.created.elapsed() > NOTICE_TTL {
                self.notice = None;
            }
        }
        let should_save = self
            .editor
            .as_ref()
            .map(|editor| {
                self.config.autosave
                    && editor.dirty
                    && editor.last_change.elapsed() >= self.config.autosave_delay()
                    && editor.last_change.elapsed() >= AUTOSAVE_MIN_INTERVAL
            })
            .unwrap_or(false);
        if should_save {
            self.save_editor(false);
        }
    }

    pub fn back_to_home(&mut self) {
        if !self.save_editor(false) {
            self.warn("Fix the save error before leaving the editor.");
            return;
        }
        let map_id = self
            .editor
            .as_ref()
            .map(|editor| editor.map.id)
            .or_else(|| match self.home.selected_entry() {
                Some(MapEntry::Valid(summary)) => Some(summary.id),
                _ => None,
            });
        self.screen = Screen::Home;
        self.editor = None;
        self.mode = Mode::Normal;
        self.pending_sequence.clear();
        self.pan_drag = None;
        self.node_drag = None;
        self.apply_config_theme();
        self.refresh_home();
        if let Some(id) = map_id {
            self.home.select_id(id);
        }
    }

    pub fn request_quit(&mut self) {
        if !self.save_editor(false) {
            self.warn("Save failed; the application stays open so no data is lost.");
            return;
        }
        self.should_quit = true;
    }

    // ---------------------------------------------------------------------
    // Keyboard routing
    // ---------------------------------------------------------------------

    pub fn handle_key(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return false;
        }
        let mode = std::mem::replace(&mut self.mode, Mode::Normal);
        match mode {
            Mode::Normal => {
                self.handle_normal_key(key);
            }
            Mode::Prompt(mut state) => {
                if self.handle_prompt_key(&mut state, key) {
                    self.mode = Mode::Prompt(state);
                }
            }
            Mode::Description(mut state) => {
                if self.handle_description_key(&mut state, key) {
                    self.mode = Mode::Description(state);
                }
            }
            Mode::Confirm(mut state) => {
                let close = self.handle_confirm_key(&mut state, key);
                if !close {
                    self.mode = Mode::Confirm(state);
                }
            }
            Mode::ColorPicker(mut state) => {
                if self.handle_color_key(&mut state, key) {
                    self.mode = Mode::ColorPicker(state);
                }
            }
            Mode::Export(mut state) => {
                let keep = self.handle_export_key(&mut state, key);
                if keep && matches!(self.mode, Mode::Normal) {
                    self.mode = Mode::Export(state);
                }
            }
            Mode::ThemePicker(mut state) => {
                if self.handle_theme_key(&mut state, key) {
                    self.mode = Mode::ThemePicker(state);
                }
            }
            Mode::Settings(mut state) => {
                if self.handle_settings_key(&mut state, key) {
                    self.mode = Mode::Settings(state);
                }
            }
            Mode::Help(mut state) => {
                if self.handle_help_key(&mut state, key) {
                    self.mode = Mode::Help(state);
                }
            }
            Mode::ContextMenu(mut state) => {
                let close = self.handle_context_key(&mut state, key);
                if !close {
                    self.mode = Mode::ContextMenu(state);
                }
            }
            Mode::MoveMove(mut state) => {
                let keep = self.handle_move_key(&mut state, key);
                if keep {
                    self.mode = Mode::MoveMove(state);
                }
            }
        }
        true
    }

    pub fn handle_paste(&mut self, text: String) -> bool {
        self.text_clipboard = text.clone();
        match &mut self.mode {
            Mode::Prompt(state) => {
                state.input.insert_str(&text);
                state.error = None;
                state.update_suggestions();
                true
            }
            Mode::Description(state) if !state.preview => {
                state.input.insert_str(&text);
                state.discard_armed = false;
                true
            }
            Mode::Export(state) => {
                state.path.insert_str(&text);
                state.error = None;
                true
            }
            Mode::ColorPicker(state) if state.focus == ColorFocus::Custom => {
                state.custom.insert_str(&text);
                state.error = None;
                true
            }
            Mode::Help(state) if state.focus == HelpFocus::Search => {
                state.query.insert_str(&text);
                state.selected = 0;
                state.scroll = 0;
                true
            }
            _ => false,
        }
    }

    fn handle_normal_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.pending_sequence.clear();
        }
        if self.handle_panel_scroll(key) {
            return;
        }
        let context = match self.screen {
            Screen::Home => KeyContext::Home,
            Screen::Editor => KeyContext::Editor,
        };
        let Some(combo) = KeyCombo::from_event(key) else {
            return;
        };
        let keymap = self.keymaps.for_context(context);
        match resolve_sequence(keymap, &mut self.pending_sequence, combo) {
            SequenceResult::Action(action) => self.dispatch(action),
            SequenceResult::Pending => {}
            SequenceResult::None => {
                if self.pending_sequence.is_empty() {
                    // Plain typing in normal mode is intentionally ignored.
                }
            }
        }
    }

    fn handle_panel_scroll(&mut self, key: KeyEvent) -> bool {
        let Some(editor) = self.editor.as_mut() else {
            return false;
        };
        if !editor.description_panel {
            return false;
        }
        match key.code {
            KeyCode::PageUp => {
                editor.description_scroll = editor.description_scroll.saturating_sub(6);
                true
            }
            KeyCode::PageDown => {
                editor.description_scroll = editor.description_scroll.saturating_add(6);
                true
            }
            _ => false,
        }
    }

    pub fn dispatch(&mut self, action: Action) {
        match action {
            Action::Help => {
                self.mode = Mode::Help(HelpState::new());
                return;
            }
            Action::Save => {
                if self.screen == Screen::Editor {
                    self.save_editor(true);
                }
                return;
            }
            Action::QuitApp => {
                self.request_quit();
                return;
            }
            Action::Settings => {
                self.mode = Mode::Settings(SettingsState {
                    config: self.config.clone(),
                    field: SettingField::Theme,
                    error: None,
                });
                return;
            }
            Action::Escape => {
                self.pending_sequence.clear();
                if self.screen == Screen::Editor {
                    if let Some(editor) = self.editor.as_mut() {
                        if !editor.marked.is_empty() {
                            editor.marked.clear();
                            return;
                        }
                        if !editor.search_query.is_empty() {
                            editor.search_query.clear();
                            editor.search_hits.clear();
                            editor.search_index = 0;
                            return;
                        }
                    }
                } else if !self.home.query.is_empty() {
                    self.home.query.clear();
                    self.home.rebuild();
                    return;
                }
                return;
            }
            _ => {}
        }
        match self.screen {
            Screen::Home => self.dispatch_home(action),
            Screen::Editor => self.dispatch_editor(action),
        }
    }

    fn dispatch_home(&mut self, action: Action) {
        match action {
            Action::Up => self.home.move_selection(-1),
            Action::Down => self.home.move_selection(1),
            Action::Open => self.open_selected_home_entry(),
            Action::NewMap => {
                self.mode = Mode::Prompt(PromptState::single(PromptKind::NewMap, "", false));
            }
            Action::RenameMap => {
                if let Some(summary) = self.home.selected_summary() {
                    let name = summary.name.clone();
                    self.mode =
                        Mode::Prompt(PromptState::single(PromptKind::RenameMap, name, false));
                } else {
                    self.warn("Select a readable mind map first.");
                }
            }
            Action::EditMapDescription => {
                if let Some(summary) = self.home.selected_summary() {
                    let description = summary.description.clone().unwrap_or_default();
                    self.mode = Mode::Prompt(PromptState::single(
                        PromptKind::MapDescription,
                        description,
                        true,
                    ));
                } else {
                    self.warn("Select a readable mind map first.");
                }
            }
            Action::Delete => {
                if let Some(entry) = self.home.selected_entry().cloned() {
                    match entry {
                        MapEntry::Valid(summary) => {
                            self.mode = Mode::Confirm(ConfirmState {
                                kind: ConfirmKind::DeleteMap(summary.id),
                                yes: false,
                                message: format!(
                                    "Delete '{}' with {} nodes?\nThis removes the map file (backups are kept).",
                                    summary.name, summary.node_count
                                ),
                            });
                        }
                        MapEntry::Broken(broken) => {
                            if let Some(id) = broken.file_id {
                                self.mode = Mode::Confirm(ConfirmState {
                                    kind: ConfirmKind::DeleteMap(id),
                                    yes: false,
                                    message: format!(
                                        "Delete the unreadable map file {}?\nThis cannot be undone.",
                                        broken.path.display()
                                    ),
                                });
                            } else {
                                self.error(format!(
                                    "Unreadable map has no file id: {}",
                                    broken.path.display()
                                ));
                            }
                        }
                    }
                }
            }
            Action::Duplicate => self.duplicate_home_entry(),
            Action::Search => {
                let mut prompt =
                    PromptState::single(PromptKind::HomeSearch, self.home.query.clone(), false);
                prompt.input.select_all();
                prompt.original_query = self.home.query.clone();
                self.mode = Mode::Prompt(prompt);
            }
            Action::Sort => {
                self.home.sort = self.home.sort.next();
                self.home.rebuild();
                self.info(format!("Sorting by: {}", self.home.sort.label()));
            }
            Action::Import => {
                self.mode = Mode::Prompt(PromptState::single(PromptKind::ImportPath, "", false));
            }
            Action::Export => self.open_export_dialog_from_home(),
            Action::Color => self.open_map_color_picker(),
            Action::ContextMenu => self.open_context_menu(ContextTarget::Home, (0, 0)),
            Action::SearchNext | Action::SearchPrevious => {}
            _ => {}
        }
    }

    fn dispatch_editor(&mut self, action: Action) {
        match action {
            Action::Up => self.navigate(Direction::Up),
            Action::Down => self.navigate(Direction::Down),
            Action::Left => self.navigate(Direction::Left),
            Action::Right => self.navigate(Direction::Right),
            Action::AddChild => self.add_child(),
            Action::AddSibling => self.add_sibling(),
            Action::EditTitle => self.edit_selected_title(),
            Action::EditDescription => self.edit_selected_description(),
            Action::ToggleDescriptionPanel => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.description_panel = !editor.description_panel;
                    editor.description_scroll = 0;
                }
                self.config.description_panel = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.description_panel)
                    .unwrap_or(self.config.description_panel);
            }
            Action::Delete => self.confirm_delete_node(),
            Action::Copy => self.copy_selected(),
            Action::Cut => self.cut_selected(),
            Action::Paste => self.paste_clipboard(),
            Action::Duplicate => self.duplicate_selected(),
            Action::MoveNode => self.begin_move(),
            Action::ReorderUp => self.reorder_selected(-1),
            Action::ReorderDown => self.reorder_selected(1),
            Action::ToggleMark => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.toggle_mark();
                }
            }
            Action::Color => self.open_node_color_picker(false),
            Action::BranchColor => self.open_node_color_picker(true),
            Action::ToggleFold => self.toggle_selected_fold(),
            Action::FoldSubtree => self.fold_selected(true),
            Action::UnfoldSubtree => self.fold_selected(false),
            Action::FoldAll => self.fold_all(true),
            Action::UnfoldAll => self.fold_all(false),
            Action::ExpandDepthPrompt => {
                self.mode = Mode::Prompt(PromptState::single(PromptKind::ExpandDepth, "2", false));
            }
            Action::Pan(direction) => self.pan(direction),
            Action::DetailIn => self.zoom(true, None),
            Action::DetailOut => self.zoom(false, None),
            Action::Root => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.selected = editor.map.root_id;
                    editor.description_scroll = 0;
                }
                self.center_selected();
            }
            Action::Center => self.center_selected(),
            Action::Fit => self.fit_view(),
            Action::Search => {
                let query = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.search_query.clone())
                    .unwrap_or_default();
                let mut prompt = PromptState::single(PromptKind::EditorSearch, query, false);
                prompt.input.select_all();
                prompt.original_query = self
                    .editor
                    .as_ref()
                    .map(|editor| editor.search_query.clone())
                    .unwrap_or_default();
                self.mode = Mode::Prompt(prompt);
            }
            Action::SearchNext => self.jump_search(1),
            Action::SearchPrevious => self.jump_search(-1),
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Theme => self.open_theme_picker(),
            Action::Export => self.open_export_dialog_from_editor(),
            Action::Layout => self.cycle_layout(),
            Action::Home => self.back_to_home(),
            Action::ContextMenu => {
                let id = self.editor.as_ref().map(|editor| editor.selected);
                let target = id.map(ContextTarget::Node).unwrap_or(ContextTarget::Canvas);
                self.open_context_menu(target, (0, 0));
            }
            Action::Open
            | Action::NewMap
            | Action::RenameMap
            | Action::EditMapDescription
            | Action::Sort
            | Action::Import => {}
            Action::Help | Action::Save | Action::QuitApp | Action::Settings | Action::Escape => {}
        }
    }

    fn handle_prompt_key(&mut self, state: &mut PromptState, key: KeyEvent) -> bool {
        let multiline = state.input.multiline;
        if key.code == KeyCode::Esc {
            if matches!(state.kind, PromptKind::HomeSearch) {
                self.home.query = state.original_query.clone();
                self.home.rebuild();
            }
            self.pending_sequence.clear();
            return false;
        }
        let submit = if multiline {
            key.code == KeyCode::Char('s') && key.modifiers.contains(KeyModifiers::CONTROL)
        } else {
            key.code == KeyCode::Enter
        };
        if submit {
            return self.try_submit_prompt(state);
        }
        if let Some(files) = &mut state.suggestions {
            match key.code {
                KeyCode::Up | KeyCode::Down => {
                    files.step(key.code == KeyCode::Down);
                    state.error = None;
                    return true;
                }
                KeyCode::Tab => {
                    let index = files.selected.unwrap_or(0);
                    state.complete_path(index);
                    return true;
                }
                _ => {}
            }
        }
        let width = self.prompt_text_width();
        let height = if multiline {
            self.prompt_text_height()
        } else {
            1
        };
        let handled = edit_text_input(
            &mut state.input,
            key,
            width,
            height,
            &mut self.text_clipboard,
        );
        if handled {
            state.error = None;
            state.update_suggestions();
            if matches!(state.kind, PromptKind::HomeSearch) {
                self.home.query = state.input.text.clone();
                self.home.rebuild();
            }
        }
        true
    }

    fn prompt_text_width(&self) -> usize {
        usize::from(
            self.last_area
                .width
                .saturating_mul(8)
                .saturating_div(10)
                .max(20)
                .saturating_sub(6),
        )
    }

    fn prompt_text_height(&self) -> usize {
        usize::from(self.last_area.height.saturating_div(3).max(4))
    }

    fn cancel_prompt(&mut self, state: &PromptState) {
        if matches!(state.kind, PromptKind::HomeSearch) {
            self.home.query = state.original_query.clone();
            self.home.rebuild();
        }
        self.pending_sequence.clear();
        self.mode = Mode::Normal;
    }

    /// Return true while the prompt should remain open.
    fn try_submit_prompt(&mut self, state: &mut PromptState) -> bool {
        if let Some(files) = &state.suggestions {
            if let Some(index) = files.selected {
                state.complete_path(index);
            }
            let path = &state.input.text;
            if suggestions::resolve(path).is_dir() {
                if !path.ends_with('/') {
                    state.input.set_text(format!("{path}/"));
                }
                state.error = None;
                state.update_suggestions();
                return true;
            }
        }
        match self.submit_prompt(state) {
            Ok(close) => !close,
            Err(err) => {
                state.error = Some(err.to_string());
                true
            }
        }
    }

    fn submit_prompt(&mut self, state: &PromptState) -> Result<bool> {
        let text = state.input.text.clone();
        match state.kind {
            PromptKind::NewMap => {
                let name = crate::text::sanitize_single_line(&text);
                if name.is_empty() {
                    return Err(AppError::invalid("mind map name must not be empty"));
                }
                if self.store.name_taken(&name, None)? {
                    return Err(AppError::invalid(format!(
                        "a mind map named '{name}' already exists"
                    )));
                }
                let mut map = MindMap::new(name.clone());
                map.layout = self.config.layout;
                map.color = self
                    .store
                    .color_for_new_map(self.store.count_summaries().unwrap_or(0));
                self.store.save(&mut map)?;
                self.refresh_home();
                self.home.select_id(map.id);
                self.info(format!("Created '{name}'"));
                self.open_map_id(map.id);
                Ok(true)
            }
            PromptKind::RenameMap => {
                let Some(summary) = self.home.selected_summary().cloned() else {
                    return Err(AppError::invalid("select a readable mind map first"));
                };
                let name = crate::text::sanitize_single_line(&text);
                if name.is_empty() {
                    return Err(AppError::invalid("mind map name must not be empty"));
                }
                if self.store.name_taken(&name, Some(summary.id))? {
                    return Err(AppError::invalid(format!(
                        "a mind map named '{name}' already exists"
                    )));
                }
                self.store
                    .update_metadata(summary.id, Some(&name), None, None)?;
                self.refresh_home();
                self.home.select_id(summary.id);
                self.info(format!("Renamed to '{name}'"));
                Ok(true)
            }
            PromptKind::MapDescription => {
                let Some(summary) = self.home.selected_summary().cloned() else {
                    return Err(AppError::invalid("select a readable mind map first"));
                };
                self.store
                    .update_metadata(summary.id, None, Some(text.as_str()), None)?;
                self.refresh_home();
                self.home.select_id(summary.id);
                self.info("Map description updated");
                Ok(true)
            }
            PromptKind::NodeTitle(id) => {
                let Some(editor) = self.editor.as_ref() else {
                    return Err(AppError::invalid("no map is open"));
                };
                let command = edit_title(&editor.map, id, &text)?;
                if let Some(command) = command {
                    if !self.execute_editor("edit title", vec![command], Some(id)) {
                        return Ok(true);
                    }
                }
                self.sync_editor_layout();
                Ok(true)
            }
            PromptKind::HomeSearch => {
                self.home.query = text;
                self.home.rebuild();
                self.home.selected = 0;
                Ok(true)
            }
            PromptKind::EditorSearch => self.apply_editor_search(text),
            PromptKind::ImportPath => self.import_path(&text),
            PromptKind::ExpandDepth => {
                let depth = text
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| AppError::invalid("depth must be a non-negative number"))?;
                let Some(editor) = self.editor.as_ref() else {
                    return Err(AppError::invalid("no map is open"));
                };
                let commands = expand_to_depth(&editor.map, depth);
                if commands.is_empty() {
                    self.info("Nothing to change at that depth");
                } else {
                    self.execute_editor("expand to depth", commands, None);
                    self.sync_editor_layout();
                }
                Ok(true)
            }
        }
    }

    fn apply_editor_search(&mut self, query: String) -> Result<bool> {
        let (count, shown_query) = {
            let Some(editor) = self.editor.as_mut() else {
                return Err(AppError::invalid("no map is open"));
            };
            editor.search_query = query;
            editor.search_hits = if editor.search_query.trim().is_empty() {
                Vec::new()
            } else {
                editor.map.search(&editor.search_query)
            };
            editor.search_index = 0;
            (editor.search_hits.len(), editor.search_query.clone())
        };
        if count == 0 {
            self.info(format!("No matches for '{shown_query}'"));
        } else {
            self.jump_search(0);
        }
        Ok(true)
    }

    fn import_path(&mut self, path: &str) -> Result<bool> {
        let literal = suggestions::resolve(path);
        let path = if literal.is_file() {
            literal
        } else {
            suggestions::resolve(path.trim())
        };
        if path.as_os_str().is_empty() {
            return Err(AppError::invalid("enter a file path"));
        }
        let map = import::import_path(&path)?;
        let map = self.store.save_imported(map)?;
        let name = map.name.clone();
        let id = map.id;
        self.refresh_home();
        self.home.select_id(id);
        self.info(format!("Imported '{name}' ({} nodes)", map.nodes.len()));
        self.open_map_id(id);
        Ok(true)
    }

    fn handle_description_key(&mut self, state: &mut DescriptionState, key: KeyEvent) -> bool {
        if key.code == KeyCode::Esc {
            if state.changed() && !state.discard_armed {
                state.discard_armed = true;
                self.warn("Unsaved notes: Ctrl+S saves, Esc again discards.");
                return true;
            }
            return false;
        }
        if key.code == KeyCode::Char('s') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.save_description(state);
            return false;
        }
        if key.code == KeyCode::Tab {
            state.preview = !state.preview;
            return true;
        }
        if state.preview {
            if key.code == KeyCode::Char('p') && key.modifiers.contains(KeyModifiers::CONTROL) {
                state.preview = false;
            }
            return true;
        }
        let width = self.description_text_width();
        let height = self.description_text_height();
        if edit_text_input(
            &mut state.input,
            key,
            width,
            height,
            &mut self.text_clipboard,
        ) {
            state.discard_armed = false;
        }
        true
    }

    fn description_text_width(&self) -> usize {
        usize::from(self.last_area.width.saturating_sub(8).max(20))
    }

    fn description_text_height(&self) -> usize {
        usize::from(self.last_area.height.saturating_sub(8).max(4))
    }

    fn save_description(&mut self, state: &DescriptionState) {
        let description = if state.input.text.trim().is_empty() {
            None
        } else {
            Some(state.input.text.clone())
        };
        let result = {
            let Some(editor) = self.editor.as_ref() else {
                self.error("No map is open");
                return;
            };
            edit_description(&editor.map, state.id, description)
        };
        match result {
            Ok(Some(command)) => {
                if self.execute_editor("edit notes", vec![command], Some(state.id)) {
                    self.sync_editor_layout();
                    self.info("Notes saved");
                }
            }
            Ok(None) => {
                self.info("Notes unchanged");
            }
            Err(err) => self.error(err.to_string()),
        }
    }

    fn handle_confirm_key(&mut self, state: &mut ConfirmState, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => {
                self.cancel_confirm();
                return true;
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::BackTab => {
                state.yes = !state.yes;
            }
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                state.yes = true;
                self.confirm(state);
                return true;
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                self.cancel_confirm();
                return true;
            }
            KeyCode::Enter => {
                if state.yes {
                    self.confirm(state);
                } else {
                    self.cancel_confirm();
                }
                return true;
            }
            _ => {}
        }
        false
    }

    fn cancel_confirm(&mut self) {
        if let Some(export) = self.pending_export.take() {
            self.mode = Mode::Export(export);
        }
    }

    fn confirm(&mut self, state: &ConfirmState) {
        match state.kind {
            ConfirmKind::DeleteMap(id) => match self.store.delete(id) {
                Ok(()) => {
                    self.refresh_home();
                    let open_map_deleted = self
                        .editor
                        .as_ref()
                        .map(|editor| editor.map.id == id)
                        .unwrap_or(false);
                    if open_map_deleted {
                        self.editor = None;
                        self.screen = Screen::Home;
                    }
                    self.info("Mind map deleted");
                }
                Err(err) => self.error(format!("Delete failed: {err}")),
            },
            ConfirmKind::DeleteNode(id) => {
                let result = {
                    let Some(editor) = self.editor.as_ref() else {
                        return;
                    };
                    delete_node(&editor.map, id)
                };
                match result {
                    Ok(command) => {
                        let parent = self
                            .editor
                            .as_ref()
                            .and_then(|editor| editor.map.parent(id))
                            .unwrap_or_else(|| {
                                self.editor
                                    .as_ref()
                                    .map(|editor| editor.map.root_id)
                                    .unwrap_or_default()
                            });
                        self.execute_editor("delete node", vec![command], Some(parent));
                        self.sync_editor_layout();
                        self.info("Node deleted (undo with u)");
                    }
                    Err(err) => self.error(err.to_string()),
                }
            }
            ConfirmKind::OverwriteExport => {
                if let Some(mut export) = self.pending_export.take() {
                    match self.run_export(&mut export) {
                        Ok(()) => {
                            let format = export.format;
                            let output = export.path.text.clone();
                            self.info(format!("Exported {} to {output}", format.label()));
                            self.pending_export = None;
                            self.mode = Mode::Normal;
                        }
                        Err(err) => {
                            self.error(format!("Export failed: {err}"));
                            export.error = Some(err.to_string());
                            self.pending_export = None;
                            self.mode = Mode::Export(export);
                        }
                    }
                }
            }
        }
    }

    fn handle_color_key(&mut self, state: &mut ColorPickerState, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => return false,
            KeyCode::Tab | KeyCode::BackTab => state.cycle_focus(key.code == KeyCode::BackTab),
            KeyCode::Left => match state.focus {
                ColorFocus::Slot => state.select_slot(state.slot.previous()),
                ColorFocus::Palette => state.select(state.index.saturating_sub(1)),
                ColorFocus::Custom => state.custom.move_left(false, false),
            },
            KeyCode::Right => match state.focus {
                ColorFocus::Slot => state.select_slot(state.slot.next()),
                ColorFocus::Palette => state.select(state.index + 1),
                ColorFocus::Custom => state.custom.move_right(false, false),
            },
            KeyCode::Up
                if state.focus == ColorFocus::Palette || state.slot == ColorSlot::Recently =>
            {
                state.select(
                    state
                        .index
                        .saturating_sub(state.row_stride(self.last_area.width)),
                );
            }
            KeyCode::Down
                if state.focus == ColorFocus::Palette || state.slot == ColorSlot::Recently =>
            {
                state.select(state.index + state.row_stride(self.last_area.width));
            }
            KeyCode::Home if state.slot == ColorSlot::Recently => state.select(0),
            KeyCode::End if state.slot == ColorSlot::Recently => {
                state.select(state.recent_colors.len().saturating_sub(1))
            }
            KeyCode::Enter if state.focus == ColorFocus::Slot => state.focus = ColorFocus::Palette,
            KeyCode::Enter => {
                if self.apply_color(state) {
                    return false;
                }
                return true;
            }
            _ => {
                if state.focus == ColorFocus::Custom
                    && edit_text_input(
                        &mut state.custom,
                        key,
                        usize::from(self.last_area.width.saturating_sub(16).max(10)),
                        1,
                        &mut self.text_clipboard,
                    )
                {
                    state.error = None;
                }
            }
        }
        true
    }

    fn apply_color(&mut self, state: &ColorPickerState) -> bool {
        let recent = if state.slot == ColorSlot::Recently {
            let Some(style) = state.recent_colors.get(state.index) else {
                return false;
            };
            Some(style)
        } else {
            None
        };
        let color = if recent.is_some() {
            None
        } else if state.focus == ColorFocus::Custom {
            match NodeColor::parse(&state.custom.text) {
                Some(color) => Some(color),
                None => {
                    self.error("Invalid color. Use a name such as 'blue' or #rrggbb.");
                    return false;
                }
            }
        } else {
            state.color(state.index)
        };
        let applied = match state.target {
            ColorTarget::Node(id) => {
                let commands = {
                    let Some(editor) = self.editor.as_ref() else {
                        return false;
                    };
                    let roots = if editor.marked.is_empty() {
                        vec![id]
                    } else {
                        editor.marked.iter().copied().collect()
                    };
                    if let Some(style) = recent {
                        apply_node_style(&editor.map, roots, style, state.branch)
                    } else if state.slot == ColorSlot::Pair {
                        let fill = color
                            .map(|ink| NodeColor::from_rgb(self.theme.pair_for(ink.rgb()).fill));
                        set_colors_with_fill(
                            &editor.map,
                            roots,
                            state.slot,
                            color,
                            fill,
                            state.branch,
                        )
                    } else {
                        set_colors(&editor.map, roots, state.slot, color, state.branch)
                    }
                };
                match commands {
                    Ok(commands) => {
                        if commands.is_empty() {
                            self.info("Color unchanged");
                        } else {
                            let label = if state.branch {
                                "change branch color"
                            } else {
                                "change node color"
                            };
                            if !self.execute_editor(label, commands, Some(id)) {
                                return false;
                            }
                            self.info(if state.branch {
                                "Branch colors updated"
                            } else {
                                "Node colors updated"
                            });
                            self.remember_node_colors(false);
                        }
                        true
                    }
                    Err(err) => {
                        self.error(err.to_string());
                        false
                    }
                }
            }
            ColorTarget::Map(id) => {
                let color = color.unwrap_or(NodeColor::Named(crate::domain::NamedColor::Cyan));
                match self.store.set_color(id, color) {
                    Ok(_) => {
                        self.refresh_home();
                        self.home.select_id(id);
                        self.info(format!("Map color set to {}", color.label()));
                        true
                    }
                    Err(err) => {
                        self.error(format!("Could not change map color: {err}"));
                        false
                    }
                }
            }
        };
        if applied && state.focus == ColorFocus::Custom {
            if let Some(rgb) = Rgb::parse_hex(&state.custom.text) {
                if let Err(err) = self.store.remember_custom_color(rgb) {
                    self.warn(format!(
                        "Color applied, but could not save the swatch: {err}"
                    ));
                }
            }
        }
        applied
    }

    fn remember_node_colors(&mut self, undone: bool) {
        if let Some(editor) = &self.editor {
            let changes = editor.history.last_style_changes(undone);
            if let Err(err) = self.store.remember_node_colors(&changes) {
                self.warn(format!("Could not save recent colors: {err}"));
            }
        }
    }

    fn handle_export_key(&mut self, state: &mut ExportState, key: KeyEvent) -> bool {
        if key.code == KeyCode::Esc {
            return false;
        }
        if key.code == KeyCode::Tab {
            state.field = state.field.next();
            return true;
        }
        if key.code == KeyCode::BackTab {
            state.field = state.field.previous();
            return true;
        }
        match state.field {
            ExportField::Path => {
                if key.code == KeyCode::Enter {
                    state.field = ExportField::Export;
                } else {
                    edit_text_input(
                        &mut state.path,
                        key,
                        usize::from(self.last_area.width.saturating_sub(20).max(20)),
                        1,
                        &mut self.text_clipboard,
                    );
                }
            }
            ExportField::Export => {
                if key.code == KeyCode::Enter {
                    return self.request_export(state);
                }
            }
            ExportField::Cancel => {
                if key.code == KeyCode::Enter {
                    return false;
                }
            }
            field => {
                let delta = match key.code {
                    KeyCode::Left | KeyCode::Up | KeyCode::Char('h') => -1,
                    KeyCode::Right | KeyCode::Down | KeyCode::Char('l') => 1,
                    KeyCode::Enter | KeyCode::Char(' ') => 1,
                    _ => 0,
                };
                if delta != 0 {
                    self.cycle_export_field(state, field, delta);
                }
            }
        }
        true
    }

    fn cycle_export_field(&mut self, state: &mut ExportState, field: ExportField, delta: i32) {
        match field {
            ExportField::Format => {
                let formats = ExportFormat::ALL;
                let current = formats
                    .iter()
                    .position(|format| *format == state.format)
                    .unwrap_or(0);
                let next = ((current as i32 + delta).rem_euclid(formats.len() as i32)) as usize;
                state.format = formats[next];
                let path = PathBuf::from(state.path.text.trim());
                state.path = TextArea::single_line(
                    with_format_extension(&path, state.format)
                        .to_string_lossy()
                        .to_string(),
                );
            }
            ExportField::Scope => {
                state.settings.scope = match delta {
                    d if d < 0 => match state.settings.scope {
                        SvgScope::Entire => SvgScope::Subtree,
                        SvgScope::Visible => SvgScope::Entire,
                        SvgScope::Subtree => SvgScope::Visible,
                    },
                    _ => state.settings.scope.next(),
                };
            }
            ExportField::ExpandAll => state.settings.expand_all = !state.settings.expand_all,
            ExportField::Descriptions => {
                state.settings.include_descriptions = !state.settings.include_descriptions
            }
            ExportField::Title => state.settings.include_title = !state.settings.include_title,
            ExportField::Dates => state.settings.include_dates = !state.settings.include_dates,
            ExportField::FoldIndicators => {
                state.settings.include_fold_indicators = !state.settings.include_fold_indicators
            }
            ExportField::Background => state.settings.background = state.settings.background.next(),
            ExportField::Theme => state.settings.theme = state.settings.theme.next(),
            ExportField::Connections => {
                state.settings.connections = match state.settings.connections {
                    ConnectionStyle::Curved => {
                        if delta > 0 {
                            ConnectionStyle::Orthogonal
                        } else {
                            ConnectionStyle::Straight
                        }
                    }
                    ConnectionStyle::Straight => {
                        if delta > 0 {
                            ConnectionStyle::Curved
                        } else {
                            ConnectionStyle::Orthogonal
                        }
                    }
                    ConnectionStyle::Orthogonal => {
                        if delta > 0 {
                            ConnectionStyle::Straight
                        } else {
                            ConnectionStyle::Curved
                        }
                    }
                };
            }
            ExportField::Path | ExportField::Export | ExportField::Cancel => {}
        }
    }

    /// Validate and start an export. Returns `true` when the dialog should stay
    /// open (validation/export error), `false` when it was closed or replaced by
    /// the overwrite confirmation.
    fn request_export(&mut self, state: &mut ExportState) -> bool {
        let path = PathBuf::from(state.path.text.trim());
        if path.as_os_str().is_empty() {
            state.error = Some("Enter an output path".into());
            return true;
        }
        let format = state.format;
        let corrected = with_format_extension(&path, format);
        state.path = TextArea::single_line(corrected.to_string_lossy().to_string());
        if state.settings.scope == SvgScope::Subtree {
            state.settings.subtree_root = self.editor.as_ref().map(|editor| editor.selected);
        } else {
            state.settings.subtree_root = None;
        }
        if crate::export::would_overwrite(&corrected) {
            let message = format!("Overwrite existing file?\n{}", corrected.display());
            self.pending_export = Some(state.clone());
            self.mode = Mode::Confirm(ConfirmState {
                kind: ConfirmKind::OverwriteExport,
                yes: false,
                message,
            });
            return false;
        }
        match self.run_export(state) {
            Ok(()) => {
                self.info(format!(
                    "Exported {} to {}",
                    format.label(),
                    corrected.display()
                ));
                state.error = None;
                self.mode = Mode::Normal;
                false
            }
            Err(err) => {
                state.error = Some(err.to_string());
                self.error(format!("Export failed: {err}"));
                true
            }
        }
    }

    fn run_export(&mut self, state: &mut ExportState) -> Result<()> {
        let map = if state.from_home {
            match state.map_id {
                Some(id) => self.store.load(id)?.map,
                None => {
                    return Err(AppError::invalid("no mind map selected"));
                }
            }
        } else if let Some(editor) = &self.editor {
            editor.map.clone()
        } else {
            return Err(AppError::invalid("no mind map is open"));
        };
        let output = PathBuf::from(state.path.text.trim());
        export_to_file(&map, state.format, &state.settings, &self.theme, &output)
    }

    fn handle_theme_key(&mut self, state: &mut ThemePickerState, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => return false,
            KeyCode::Up | KeyCode::Char('k') => {
                state.index = state.index.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                state.index = (state.index + 1).min(state.names.len().saturating_sub(1));
            }
            KeyCode::Enter => {
                if let Some(name) = state.names.get(state.index).cloned() {
                    self.apply_theme_name(&name);
                    if let Some(editor) = self.editor.as_mut() {
                        editor.map.theme = Some(name.clone());
                        editor.mark_changed();
                    }
                    self.info(format!("Theme: {}", Theme::display_name(&name)));
                }
                return false;
            }
            _ => {}
        }
        true
    }

    fn handle_settings_key(&mut self, state: &mut SettingsState, key: KeyEvent) -> bool {
        if key.code == KeyCode::Esc {
            return false;
        }
        if key.code == KeyCode::Tab {
            state.field = state.field.next();
            return true;
        }
        if key.code == KeyCode::BackTab {
            state.field = state.field.previous();
            return true;
        }
        if state.field == SettingField::Save {
            if key.code == KeyCode::Enter && self.save_settings(state) {
                return false;
            }
            return true;
        }
        if state.field == SettingField::Cancel {
            if key.code == KeyCode::Enter {
                return false;
            }
            return true;
        }
        let direction = match key.code {
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('-') => -1,
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('+') | KeyCode::Char('=') => 1,
            KeyCode::Enter | KeyCode::Char(' ') => 1,
            _ => 0,
        };
        if direction != 0 {
            adjust_setting(&mut state.config, state.field, direction);
            state.error = None;
        }
        true
    }

    fn save_settings(&mut self, state: &mut SettingsState) -> bool {
        let mut config = state.config.clone();
        config.normalize();
        if let Err(err) = config.save_to(&self.paths.config_file) {
            state.error = Some(format!("Could not save configuration: {err}"));
            return false;
        }
        self.config = config.clone();
        self.store.backup_retention = config.backup_retention;
        if let Some(editor) = self.editor.as_mut() {
            editor.history.set_limit(config.history_limit.max(1));
            editor.description_panel = config.description_panel;
            editor.show_minimap = config.show_minimap;
            editor.layout_dirty = true;
        }
        self.mouse_capture = config.mouse;
        if self
            .editor
            .as_ref()
            .and_then(|editor| editor.map.theme.clone())
            .is_none()
        {
            self.apply_config_theme();
        }
        self.info("Settings saved");
        true
    }

    fn handle_help_key(&mut self, state: &mut HelpState, key: KeyEvent) -> bool {
        if key.code == KeyCode::Esc {
            return false;
        }
        if state.focus == HelpFocus::Search {
            if key.code == KeyCode::Tab {
                state.focus = HelpFocus::List;
                return true;
            }
            if key.code == KeyCode::Enter {
                state.focus = HelpFocus::List;
                return true;
            }
            let width = usize::from(self.last_area.width.saturating_sub(12).max(20));
            edit_text_input(&mut state.query, key, width, 1, &mut self.text_clipboard);
            state.selected = 0;
            state.scroll = 0;
        } else {
            if key.code == KeyCode::Char('/') {
                state.focus = HelpFocus::Search;
                return true;
            }
            match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    state.selected = state.selected.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    state.selected = state.selected.saturating_add(1);
                }
                KeyCode::PageUp => {
                    state.scroll = state.scroll.saturating_sub(8);
                }
                KeyCode::PageDown => {
                    state.scroll = state.scroll.saturating_add(8);
                }
                _ => {}
            }
        }
        true
    }

    fn handle_context_key(&mut self, state: &mut ContextMenuState, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => return true,
            KeyCode::Up | KeyCode::Char('k') => {
                self.context_move(state, -1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.context_move(state, 1);
            }
            KeyCode::Enter => {
                if let Some(item) = state.items.get(state.selected) {
                    if item.enabled {
                        let action = item.action;
                        self.mode = Mode::Normal;
                        self.dispatch(action);
                    }
                }
                return true;
            }
            KeyCode::Char('q') => return true,
            _ => {}
        }
        false
    }

    fn context_move(&self, state: &mut ContextMenuState, delta: isize) {
        if state.items.is_empty() {
            return;
        }
        let mut index = state.selected as isize;
        loop {
            index += delta;
            if index < 0 {
                index = state.items.len() as isize - 1;
            }
            if index >= state.items.len() as isize {
                index = 0;
            }
            if state.items[index as usize].enabled {
                state.selected = index as usize;
                return;
            }
            if index as usize == state.selected {
                return;
            }
        }
    }

    fn handle_move_key(&mut self, state: &mut MoveState, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => false,
            KeyCode::Enter => {
                self.finish_move(*state);
                false
            }
            KeyCode::Up => {
                self.move_destination(state, Direction::Up);
                true
            }
            KeyCode::Down => {
                self.move_destination(state, Direction::Down);
                true
            }
            KeyCode::Left => {
                self.move_destination(state, Direction::Left);
                true
            }
            KeyCode::Right => {
                self.move_destination(state, Direction::Right);
                true
            }
            _ => true,
        }
    }

    fn move_destination(&mut self, state: &mut MoveState, direction: Direction) {
        let next = self
            .editor
            .as_ref()
            .and_then(|editor| find_in_direction(&editor.layout, state.destination, direction));
        if let Some(next) = next {
            state.destination = next;
            let rect = self
                .editor
                .as_ref()
                .and_then(|editor| editor.layout.get(next))
                .map(|node| node.rect);
            if let (Some(rect), Some(editor)) = (rect, self.editor.as_mut()) {
                editor.viewport.ensure_visible(&rect, 2);
            }
        }
    }

    fn finish_move(&mut self, state: MoveState) {
        let result = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            if state.node == state.destination {
                return;
            }
            let index = editor
                .map
                .children(state.destination)
                .map(|children| children.len())
                .unwrap_or(0);
            move_node(&editor.map, state.node, state.destination, index)
        };
        match result {
            Ok(command) => {
                if self.execute_editor("move node", vec![command], Some(state.node)) {
                    self.sync_editor_layout();
                    self.info("Node moved");
                }
            }
            Err(err) => self.error(err.to_string()),
        }
    }

    fn handle_color_mouse_row(&mut self, state: &mut ColorPickerState, index: usize) -> bool {
        state.select(index);
        state.focus != ColorFocus::Custom && self.apply_color(state)
    }

    // ---------------------------------------------------------------------
    // Editor commands
    // ---------------------------------------------------------------------

    fn execute_editor(
        &mut self,
        label: &str,
        commands: Vec<EditCommand>,
        select: Option<Uuid>,
    ) -> bool {
        let outcome = {
            let Some(editor) = self.editor.as_mut() else {
                return false;
            };
            match history::execute(&mut editor.map, &mut editor.history, label, commands) {
                Ok(()) => {
                    if let Some(id) = select {
                        if editor.map.contains(id) {
                            editor.selected = id;
                        }
                    }
                    if !editor.map.contains(editor.selected) {
                        editor.selected = editor.map.root_id;
                    }
                    editor.mark_changed();
                    editor.layout_dirty = true;
                    if !editor.search_query.trim().is_empty() {
                        editor.search_hits = editor.map.search(&editor.search_query);
                        editor.search_index = 0;
                    }
                    Ok(())
                }
                Err(err) => Err(err),
            }
        };
        match outcome {
            Ok(()) => {
                let config = &self.config;
                if let Some(editor) = self.editor.as_mut() {
                    editor.refresh_layout(config);
                }
                true
            }
            Err(err) => {
                self.error(err.to_string());
                false
            }
        }
    }

    pub fn navigate(&mut self, direction: Direction) {
        self.sync_editor_layout();
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let Some(next) = find_in_direction(&editor.layout, editor.selected, direction) else {
            return;
        };
        let rect = editor.layout.get(next).map(|node| node.rect);
        if let Some(editor) = self.editor.as_mut() {
            editor.selected = next;
            editor.description_scroll = 0;
            if let Some(rect) = rect {
                editor.viewport.ensure_visible(&rect, 2);
            }
        }
    }

    fn add_child(&mut self) {
        let command = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            create_child(&editor.map, editor.selected, "New idea", None)
        };
        match command {
            Ok(command) => {
                let id = created_id(&command);
                if self.execute_editor("add child", vec![command], id) {
                    self.sync_editor_layout();
                    if let Some(id) = id {
                        self.edit_title_for(id);
                    }
                }
            }
            Err(err) => self.error(err.to_string()),
        }
    }

    fn add_sibling(&mut self) {
        let command = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            create_sibling(&editor.map, editor.selected, "New idea")
        };
        match command {
            Ok(command) => {
                let id = created_id(&command);
                if self.execute_editor("add sibling", vec![command], id) {
                    self.sync_editor_layout();
                    if let Some(id) = id {
                        self.edit_title_for(id);
                    }
                }
            }
            Err(err) => self.error(err.to_string()),
        }
    }

    fn created_id_command(command: &EditCommand) -> Option<Uuid> {
        match command {
            EditCommand::CreateNode { node, .. } => Some(node.id),
            EditCommand::InsertSubtree { root, .. } => Some(*root),
            _ => None,
        }
    }

    fn edit_title_for(&mut self, id: Uuid) {
        let title = self
            .editor
            .as_ref()
            .and_then(|editor| editor.map.get(id))
            .map(|node| node.title.clone())
            .unwrap_or_default();
        let mut prompt = PromptState::single(PromptKind::NodeTitle(id), title, false);
        // New nodes are created with a default title; selecting it means
        // typing replaces the placeholder instead of appending to it.
        prompt.input.select_all();
        self.mode = Mode::Prompt(prompt);
    }

    fn edit_selected_title(&mut self) {
        if let Some(editor) = &self.editor {
            self.edit_title_for(editor.selected);
        }
    }

    fn edit_selected_description(&mut self) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let Some(node) = editor.map.get(editor.selected) else {
            return;
        };
        let original = node.description.clone().unwrap_or_default();
        self.mode = Mode::Description(DescriptionState {
            id: node.id,
            title: node.title.clone(),
            input: TextArea::new(original.clone(), true),
            preview: false,
            discard_armed: false,
            original,
        });
    }

    fn confirm_delete_node(&mut self) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let Some(node) = editor.map.get(editor.selected) else {
            return;
        };
        if editor.selected == editor.map.root_id {
            self.warn("The primary root node cannot be deleted.");
            return;
        }
        let count = editor.map.descendant_count(editor.selected);
        self.mode = Mode::Confirm(ConfirmState {
            kind: ConfirmKind::DeleteNode(editor.selected),
            yes: false,
            message: format!(
                "Delete '{}' and {} descendant nodes?\nThe operation can be undone with u.",
                node.title, count
            ),
        });
    }

    fn duplicate_selected(&mut self) {
        let result = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            duplicate_node(&editor.map, editor.selected)
        };
        match result {
            Ok(command) => {
                let id = Self::created_id_command(&command);
                if self.execute_editor("duplicate subtree", vec![command], id) {
                    self.sync_editor_layout();
                    self.info("Subtree duplicated");
                }
            }
            Err(err) => self.error(err.to_string()),
        }
    }

    fn copy_selected(&mut self) {
        let result = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            editor.map.subtree_snapshot(editor.selected)
        };
        match result {
            Ok(snapshot) => {
                let count = snapshot.node_count();
                self.clipboard = Some(snapshot);
                self.info(format!("Copied {count} node(s)"));
            }
            Err(err) => self.error(err.to_string()),
        }
    }

    fn cut_selected(&mut self) {
        let result = (|| -> Result<(SubtreeSnapshot, EditCommand)> {
            let Some(editor) = self.editor.as_ref() else {
                return Err(AppError::invalid("no map is open"));
            };
            if editor.selected == editor.map.root_id {
                return Err(AppError::invalid(
                    "use the home page to duplicate or remove a whole map",
                ));
            }
            let snapshot = editor.map.subtree_snapshot(editor.selected)?;
            let command = delete_node(&editor.map, editor.selected)?;
            Ok((snapshot, command))
        })();
        match result {
            Ok((snapshot, command)) => {
                let count = snapshot.node_count();
                self.clipboard = Some(snapshot);
                let parent = self
                    .editor
                    .as_ref()
                    .and_then(|editor| editor.map.parent(editor.selected))
                    .unwrap_or_default();
                if self.execute_editor("cut subtree", vec![command], Some(parent)) {
                    self.sync_editor_layout();
                    self.info(format!("Cut {count} node(s)"));
                }
            }
            Err(err) => self.error(err.to_string()),
        }
    }

    fn paste_clipboard(&mut self) {
        let Some(snapshot) = self.clipboard.clone() else {
            self.warn("Clipboard is empty. Copy a subtree first with y.");
            return;
        };
        let command = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            paste_subtree(&editor.map, &snapshot, editor.selected, None)
        };
        match command {
            Ok(command) => {
                let id = Self::created_id_command(&command);
                if self.execute_editor("paste subtree", vec![command], id) {
                    self.sync_editor_layout();
                    self.info(format!("Pasted {} node(s)", snapshot.node_count()));
                }
            }
            Err(err) => self.error(err.to_string()),
        }
    }

    fn begin_move(&mut self) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        if editor.selected == editor.map.root_id {
            self.warn("The root node cannot be moved.");
            return;
        }
        self.mode = Mode::MoveMove(MoveState {
            node: editor.selected,
            destination: editor.selected,
        });
    }

    fn reorder_selected(&mut self, delta: isize) {
        let result = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            reorder_sibling(&editor.map, editor.selected, delta)
        };
        match result {
            Ok(Some(command)) => {
                if self.execute_editor("reorder node", vec![command], None) {
                    self.sync_editor_layout();
                }
            }
            Ok(None) => self.info("Node cannot move further in that direction"),
            Err(err) => self.error(err.to_string()),
        }
    }

    fn open_node_color_picker(&mut self, branch: bool) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        self.open_color_picker(ColorTarget::Node(editor.selected), ColorSlot::Pair, branch);
    }

    fn open_map_color_picker(&mut self) {
        let Some(summary) = self.home.selected_summary() else {
            self.warn("Select a readable mind map first.");
            return;
        };
        self.open_color_picker(ColorTarget::Map(summary.id), ColorSlot::Foreground, false);
    }

    fn open_color_picker(&mut self, target: ColorTarget, slot: ColorSlot, branch: bool) {
        let mut picker = ColorPickerState::new(target, slot, branch, &self.theme);
        if matches!(target, ColorTarget::Node(_)) {
            match self.store.recent_colors() {
                Ok(colors) => {
                    picker.recent_colors = colors;
                    if !picker.recent_colors.is_empty() {
                        picker.select_slot(ColorSlot::Recently);
                    }
                }
                Err(err) => picker.error = Some(format!("Could not load recent colors: {err}")),
            }
        }
        match self.store.custom_colors() {
            Ok(colors) => picker.saved_colors = colors,
            Err(err) => picker.error = Some(format!("Could not load custom colors: {err}")),
        }
        self.mode = Mode::ColorPicker(picker);
    }

    fn toggle_selected_fold(&mut self) {
        let result = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            toggle_fold(&editor.map, editor.selected)
        };
        match result {
            Ok(Some(command)) => {
                if self.execute_editor("fold", vec![command], None) {
                    self.sync_editor_layout();
                }
            }
            Ok(None) => self.info("This node has no children to fold"),
            Err(err) => self.error(err.to_string()),
        }
    }

    fn fold_selected(&mut self, collapsed: bool) {
        let commands = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            set_collapsed_branch(&editor.map, editor.selected, collapsed)
        };
        match commands {
            Ok(commands) => {
                if !commands.is_empty() {
                    self.execute_editor(
                        if collapsed {
                            "fold subtree"
                        } else {
                            "unfold subtree"
                        },
                        commands,
                        None,
                    );
                    self.sync_editor_layout();
                    self.ensure_selection_visible();
                }
            }
            Err(err) => self.error(err.to_string()),
        }
    }

    fn fold_all(&mut self, collapsed: bool) {
        let commands = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            set_all_folded(&editor.map, collapsed)
        };
        if commands.is_empty() {
            self.info("Nothing to fold");
            return;
        }
        self.execute_editor(
            if collapsed { "fold all" } else { "unfold all" },
            commands,
            None,
        );
        self.sync_editor_layout();
        if collapsed {
            if let Some(editor) = self.editor.as_mut() {
                editor.selected = editor.map.root_id;
            }
        }
        self.ensure_selection_visible();
    }

    fn ensure_selection_visible(&mut self) {
        self.sync_editor_layout();
        let replacement = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            if editor.map.is_visible(editor.selected) {
                None
            } else {
                Some(
                    editor
                        .map
                        .ancestors(editor.selected)
                        .into_iter()
                        .find(|id| editor.map.is_visible(*id))
                        .unwrap_or(editor.map.root_id),
                )
            }
        };
        if let (Some(replacement), Some(editor)) = (replacement, self.editor.as_mut()) {
            editor.selected = replacement;
        }
        if let Some(editor) = self.editor.as_mut() {
            editor.reveal_selection();
        }
    }

    fn pan(&mut self, direction: Direction) {
        let (dx, dy) = direction.delta();
        if let Some(editor) = self.editor.as_mut() {
            editor.viewport.pan(dx * PAN_STEP, dy * PAN_STEP);
        }
    }

    fn zoom(&mut self, increase: bool, pointer: Option<(u16, u16)>) {
        self.sync_editor_layout();
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let view = &mut editor.viewport;
        let anchor = pointer
            .or_else(|| {
                let node = editor.layout.get(editor.selected)?;
                let (x, y) = node.rect.center();
                view.canvas_to_screen(x, y)
            })
            .unwrap_or((view.width / 2, view.height / 2));
        view.zoom(increase, anchor);
    }

    fn center_selected(&mut self) {
        self.sync_editor_layout();
        if let Some(editor) = self.editor.as_mut() {
            if let Some(node) = editor.layout.get(editor.selected) {
                let rect = node.rect;
                editor.viewport.center_on(&rect);
            }
        }
    }

    fn fit_view(&mut self) {
        self.sync_editor_layout();
        if let Some(editor) = self.editor.as_mut() {
            editor.viewport.fit(&editor.layout.bounds);
        }
    }

    fn jump_search(&mut self, delta: isize) {
        let target = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            if editor.search_hits.is_empty() {
                if editor.search_query.is_empty() {
                    self.info("Press / to search nodes");
                } else {
                    self.info(format!("No matches for '{}'", editor.search_query));
                }
                return;
            }
            let len = editor.search_hits.len() as isize;
            let next = (editor.search_index as isize + delta).rem_euclid(len) as usize;
            (editor.search_hits[next].id, next)
        };
        let commands = {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            reveal_ancestors(&editor.map, target.0)
        };
        if !commands.is_empty()
            && !self.execute_editor("reveal search result", commands, Some(target.0))
        {
            return;
        }
        self.sync_editor_layout();
        if let Some(editor) = self.editor.as_mut() {
            editor.selected = target.0;
            editor.search_index = target.1;
            if let Some(node) = editor.layout.get(target.0) {
                let rect = node.rect;
                editor.viewport.center_on(&rect);
            }
        }
        let label = self
            .editor
            .as_ref()
            .and_then(|editor| editor.search_hits.get(target.1))
            .map(|hit| hit.title.clone())
            .unwrap_or_default();
        if !label.is_empty() {
            self.info(label);
        }
    }

    fn undo(&mut self) {
        let outcome = {
            let Some(editor) = self.editor.as_mut() else {
                return;
            };
            match editor.history.undo(&mut editor.map) {
                Ok(Some(label)) => Ok(label),
                Ok(None) => Err(String::new()),
                Err(err) => Err(err.to_string()),
            }
        };
        match outcome {
            Ok(label) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.mark_changed();
                    editor.layout_dirty = true;
                    if !editor.map.contains(editor.selected) {
                        editor.selected = editor.map.root_id;
                    }
                }
                self.sync_editor_layout();
                self.info(format!("Undid {label}"));
                self.remember_node_colors(true);
            }
            Err(message) if !message.is_empty() => self.error(message),
            Err(_) => self.info("Nothing to undo"),
        }
    }

    fn redo(&mut self) {
        let outcome = {
            let Some(editor) = self.editor.as_mut() else {
                return;
            };
            match editor.history.redo(&mut editor.map) {
                Ok(Some(label)) => Ok(label),
                Ok(None) => Err(String::new()),
                Err(err) => Err(err.to_string()),
            }
        };
        match outcome {
            Ok(label) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.mark_changed();
                    editor.layout_dirty = true;
                    if !editor.map.contains(editor.selected) {
                        editor.selected = editor.map.root_id;
                    }
                }
                self.sync_editor_layout();
                self.info(format!("Redid {label}"));
                self.remember_node_colors(false);
            }
            Err(message) if !message.is_empty() => self.error(message),
            Err(_) => self.info("Nothing to redo"),
        }
    }

    fn cycle_layout(&mut self) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let kind = editor.map.layout.next();
        editor.map.layout = kind;
        editor.map.touch();
        editor.mark_changed();
        editor.layout_dirty = true;
        let label = kind.label();
        self.sync_editor_layout();
        self.info(format!("Layout: {label}"));
    }

    fn open_theme_picker(&mut self) {
        let current = self
            .editor
            .as_ref()
            .and_then(|editor| editor.map.theme.clone())
            .unwrap_or_else(|| self.config.theme.clone());
        let mut names = Theme::all_names()
            .iter()
            .map(|name| (*name).to_string())
            .collect::<Vec<_>>();
        if self.config.custom_theme.is_some() {
            names.push("custom".into());
        }
        let index = names
            .iter()
            .position(|name| name.eq_ignore_ascii_case(&current))
            .or_else(|| {
                let resolved = self.theme.name.to_ascii_lowercase();
                names
                    .iter()
                    .position(|name| name.eq_ignore_ascii_case(&resolved))
            })
            .unwrap_or(0);
        self.mode = Mode::ThemePicker(ThemePickerState { names, index });
    }

    fn duplicate_home_entry(&mut self) {
        let Some(summary) = self.home.selected_summary().cloned() else {
            self.warn("Select a readable mind map first.");
            return;
        };
        match self.store.duplicate(summary.id) {
            Ok(map) => {
                let id = map.id;
                let name = map.name.clone();
                self.refresh_home();
                self.home.select_id(id);
                self.info(format!("Duplicated as '{name}'"));
            }
            Err(err) => self.error(format!("Duplicate failed: {err}")),
        }
    }

    fn open_selected_home_entry(&mut self) {
        match self.home.selected_entry().cloned() {
            Some(MapEntry::Valid(summary)) => {
                self.open_map_id(summary.id);
            }
            Some(MapEntry::Broken(broken)) => {
                self.error(format!(
                    "This file cannot be read: {} ({})",
                    broken.path.display(),
                    broken.error
                ));
            }
            None => self.info("No mind map selected. Press n to create one."),
        }
    }

    fn open_export_dialog_from_home(&mut self) {
        let Some(summary) = self.home.selected_summary().cloned() else {
            self.warn("Select a readable mind map first.");
            return;
        };
        let format = ExportFormat::Svg;
        let path = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(default_filename(&summary.name, format));
        let mut state = ExportState::new(format, path, summary.name.clone());
        state.map_id = Some(summary.id);
        state.from_home = true;
        state.settings.scope = SvgScope::Entire;
        self.pending_export = None;
        self.mode = Mode::Export(state);
    }

    fn open_export_dialog_from_editor(&mut self) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let format = ExportFormat::Svg;
        let path = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(default_filename(&editor.map.name, format));
        let state = ExportState::new(format, path, editor.map.name.clone());
        self.pending_export = None;
        self.mode = Mode::Export(state);
    }

    fn open_context_menu(&mut self, target: ContextTarget, position: (u16, u16)) {
        let items = self.build_context_items(target);
        if items.is_empty() {
            return;
        }
        let selected = items.iter().position(|item| item.enabled).unwrap_or(0);
        self.mode = Mode::ContextMenu(ContextMenuState {
            target,
            items,
            selected,
            position,
            size: (0, 0),
        });
    }

    fn build_context_items(&self, target: ContextTarget) -> Vec<ContextItem> {
        let mut items = Vec::new();
        let context = match target {
            ContextTarget::Home => KeyContext::Home,
            _ => KeyContext::Editor,
        };
        let mut push = |action: Action, label: &str, enabled: bool| {
            let hint = self.keymaps.for_context(context).label_for(action);
            items.push(ContextItem {
                action,
                label: label.to_string(),
                hint,
                enabled,
            });
        };
        match target {
            ContextTarget::Home => {
                let has_valid = self.home.selected_summary().is_some();
                push(Action::Open, "Open mind map", has_valid);
                push(Action::NewMap, "New mind map", true);
                push(Action::RenameMap, "Rename map", has_valid);
                push(
                    Action::EditMapDescription,
                    "Edit map description",
                    has_valid,
                );
                push(Action::Duplicate, "Duplicate map", has_valid);
                push(Action::Color, "Change map color", has_valid);
                push(Action::Export, "Export map", has_valid);
                push(
                    Action::Delete,
                    "Delete map",
                    self.home.selected_entry().is_some(),
                );
                push(Action::Import, "Import map", true);
                push(Action::Sort, "Change sorting", true);
                push(Action::Settings, "Settings", true);
                push(Action::Help, "Help", true);
            }
            ContextTarget::Node(_) | ContextTarget::Canvas => {
                let Some(editor) = self.editor.as_ref() else {
                    return items;
                };
                let id = editor.selected;
                let node = editor.map.get(id);
                let is_root = id == editor.map.root_id;
                let has_children = node.map(|n| !n.children.is_empty()).unwrap_or(false);
                push(Action::EditTitle, "Edit title", node.is_some());
                push(Action::EditDescription, "Edit notes", node.is_some());
                push(Action::AddChild, "Add child", node.is_some());
                push(
                    Action::AddSibling,
                    "Add sibling",
                    node.is_some() && !is_root,
                );
                push(
                    Action::Duplicate,
                    "Duplicate subtree",
                    node.is_some() && !is_root,
                );
                push(Action::Cut, "Cut subtree", node.is_some() && !is_root);
                push(Action::Copy, "Copy subtree", node.is_some());
                push(Action::Paste, "Paste into node", self.clipboard.is_some());
                push(Action::MoveNode, "Move node…", node.is_some() && !is_root);
                push(
                    Action::ReorderUp,
                    "Move sibling up",
                    node.is_some() && !is_root,
                );
                push(
                    Action::ReorderDown,
                    "Move sibling down",
                    node.is_some() && !is_root,
                );
                push(Action::ToggleMark, "Mark / unmark node", node.is_some());
                push(Action::Color, "Color selection…", node.is_some());
                push(Action::BranchColor, "Branch color…", node.is_some());
                push(Action::ToggleFold, "Fold / unfold", has_children);
                push(Action::Center, "Center on node", node.is_some());
                push(Action::DetailIn, "Zoom in", true);
                push(Action::DetailOut, "Zoom out", true);
                push(Action::Fit, "Fit map to view", true);
                push(Action::Delete, "Delete subtree", node.is_some() && !is_root);
            }
        }
        items
    }

    // ---------------------------------------------------------------------
    // Mouse routing
    // ---------------------------------------------------------------------

    pub fn handle_mouse(&mut self, event: MouseEvent) -> bool {
        match &self.mode {
            Mode::Normal => self.handle_normal_mouse(event),
            Mode::ContextMenu(_) => self.handle_context_mouse(event),
            Mode::MoveMove(_) => self.handle_move_mouse(event),
            _ => {
                self.handle_dialog_mouse(event);
                true
            }
        }
    }

    fn handle_dialog_mouse(&mut self, event: MouseEvent) {
        if matches!(
            event.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) {
            let scrollable = match &self.mode {
                Mode::Prompt(state) => state.suggestions.is_some(),
                Mode::ColorPicker(state) => state.slot == ColorSlot::Recently,
                _ => false,
            };
            if scrollable {
                let code = if event.kind == MouseEventKind::ScrollDown {
                    KeyCode::Down
                } else {
                    KeyCode::Up
                };
                self.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
            }
            return;
        }
        if !matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
            return;
        }
        let Some(hit) = crate::ui::widgets::hit_at(&self.ui_hits, event.column, event.row) else {
            return;
        };
        match hit {
            UiHit::Action(action) => self.dispatch_dialog_action(action),
            UiHit::Button(Button::Confirm) => self.activate_dialog_button(true),
            UiHit::Button(Button::Cancel) => self.activate_dialog_button(false),
            UiHit::Button(Button::Browse)
            | UiHit::Button(Button::Next)
            | UiHit::Button(Button::Previous) => {}
            UiHit::Row(index) => self.activate_dialog_row(index),
            UiHit::ColorSlot(slot) => {
                if let Mode::ColorPicker(state) = &mut self.mode {
                    state.select_slot(slot);
                    state.focus = ColorFocus::Palette;
                }
            }
            _ => {}
        }
    }

    fn dispatch_dialog_action(&mut self, action: Action) {
        match (&self.mode, action) {
            (Mode::Prompt(_), Action::Save | Action::Open) => {
                self.activate_dialog_button(true);
            }
            (Mode::Description(_), Action::Save) => {
                if let Mode::Description(state) = std::mem::replace(&mut self.mode, Mode::Normal) {
                    self.save_description(&state);
                }
            }
            (Mode::Export(_), Action::Export) => {
                if let Mode::Export(mut state) = std::mem::replace(&mut self.mode, Mode::Normal) {
                    if self.request_export(&mut state) {
                        self.mode = Mode::Export(state);
                    }
                }
            }
            (Mode::Settings(_), Action::Save) => {
                if let Mode::Settings(mut state) = std::mem::replace(&mut self.mode, Mode::Normal) {
                    if !self.save_settings(&mut state) {
                        self.mode = Mode::Settings(state);
                    }
                }
            }
            (Mode::Help(_), Action::Escape) => self.mode = Mode::Normal,
            (_, Action::Escape) => {
                let current = std::mem::replace(&mut self.mode, Mode::Normal);
                drop(current);
            }
            _ => {}
        }
    }

    fn activate_dialog_button(&mut self, confirm: bool) {
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Confirm(mut state) => {
                if confirm {
                    state.yes = true;
                    self.confirm(&state);
                } else {
                    self.cancel_confirm();
                }
            }
            Mode::Prompt(mut state) => {
                if confirm {
                    if self.try_submit_prompt(&mut state) {
                        self.mode = Mode::Prompt(state);
                    }
                } else {
                    self.cancel_prompt(&state);
                }
            }
            Mode::Description(state) => {
                if confirm {
                    self.save_description(&state);
                } else if state.changed() && !state.discard_armed {
                    let mut state = state;
                    state.discard_armed = true;
                    self.warn("Unsaved notes: Ctrl+S saves, Cancel again discards.");
                    self.mode = Mode::Description(state);
                }
            }
            Mode::Export(mut state) => {
                if confirm {
                    if self.request_export(&mut state) {
                        self.mode = Mode::Export(state);
                    }
                } else {
                    self.mode = Mode::Normal;
                }
            }
            Mode::ColorPicker(state) => {
                if confirm {
                    if !self.apply_color(&state) {
                        self.mode = Mode::ColorPicker(state);
                    }
                } else {
                    self.mode = Mode::Normal;
                }
            }
            Mode::Settings(mut state) => {
                if confirm {
                    if !self.save_settings(&mut state) {
                        self.mode = Mode::Settings(state);
                    }
                } else {
                    self.mode = Mode::Normal;
                }
            }
            Mode::ThemePicker(state) => {
                if confirm {
                    if let Some(name) = state.current_name().map(str::to_string) {
                        self.apply_theme_name(&name);
                        if let Some(editor) = self.editor.as_mut() {
                            editor.map.theme = Some(name.clone());
                            editor.mark_changed();
                        }
                        self.info(format!("Theme: {}", Theme::display_name(&name)));
                    }
                } else {
                    self.mode = Mode::Normal;
                }
            }
            other => self.mode = other,
        }
    }

    fn activate_dialog_row(&mut self, index: usize) {
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::ThemePicker(mut state) => {
                if let Some(name) = state.names.get(index).cloned() {
                    state.index = index;
                    self.apply_theme_name(&name);
                    if let Some(editor) = self.editor.as_mut() {
                        editor.map.theme = Some(name.clone());
                        editor.mark_changed();
                    }
                    self.info(format!("Theme: {}", Theme::display_name(&name)));
                } else {
                    self.mode = Mode::ThemePicker(state);
                }
            }
            Mode::ColorPicker(mut state) => {
                if !self.handle_color_mouse_row(&mut state, index) {
                    self.mode = Mode::ColorPicker(state);
                }
            }
            Mode::Settings(mut state) => {
                let field = SettingField::ALL.get(index).copied();
                match field {
                    Some(SettingField::Save) => {
                        if !self.save_settings(&mut state) {
                            self.mode = Mode::Settings(state);
                        }
                    }
                    Some(SettingField::Cancel) => {}
                    Some(field) => {
                        state.field = field;
                        adjust_setting(&mut state.config, field, 1);
                        self.mode = Mode::Settings(state);
                    }
                    None => self.mode = Mode::Settings(state),
                }
            }
            Mode::Help(mut state) => {
                state.selected = index;
                state.focus = HelpFocus::List;
                self.mode = Mode::Help(state);
            }
            Mode::Export(mut state) => {
                let fields = [
                    ExportField::Format,
                    ExportField::Path,
                    ExportField::Scope,
                    ExportField::ExpandAll,
                    ExportField::Descriptions,
                    ExportField::Title,
                    ExportField::Dates,
                    ExportField::FoldIndicators,
                    ExportField::Background,
                    ExportField::Theme,
                    ExportField::Connections,
                ];
                if let Some(field) = fields.get(index).copied() {
                    state.field = field;
                    if field != ExportField::Path {
                        self.cycle_export_field(&mut state, field, 1);
                    }
                }
                self.mode = Mode::Export(state);
            }
            Mode::Prompt(mut state) => {
                state.complete_path(index);
                self.mode = Mode::Prompt(state);
            }
            Mode::Description(state) => self.mode = Mode::Description(state),
            Mode::Confirm(state) => self.mode = Mode::Confirm(state),
            Mode::ContextMenu(state) => self.mode = Mode::ContextMenu(state),
            Mode::MoveMove(state) => self.mode = Mode::MoveMove(state),
            Mode::Normal => {}
        }
    }

    fn handle_context_mouse(&mut self, event: MouseEvent) -> bool {
        match event.kind {
            MouseEventKind::ScrollUp => {
                if let Mode::ContextMenu(mut state) =
                    std::mem::replace(&mut self.mode, Mode::Normal)
                {
                    self.context_move(&mut state, -1);
                    self.mode = Mode::ContextMenu(state);
                }
            }
            MouseEventKind::ScrollDown => {
                if let Mode::ContextMenu(mut state) =
                    std::mem::replace(&mut self.mode, Mode::Normal)
                {
                    self.context_move(&mut state, 1);
                    self.mode = Mode::ContextMenu(state);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let hit = crate::ui::widgets::hit_at(&self.ui_hits, event.column, event.row);
                if let Some(UiHit::Row(index)) = hit {
                    if let Mode::ContextMenu(mut state) =
                        std::mem::replace(&mut self.mode, Mode::Normal)
                    {
                        state.selected = index;
                        if let Some(item) = state.items.get(index) {
                            if item.enabled {
                                let action = item.action;
                                self.dispatch(action);
                            }
                        }
                    }
                } else if hit.is_none() {
                    self.mode = Mode::Normal;
                }
            }
            MouseEventKind::Down(MouseButton::Right)
            | MouseEventKind::Down(MouseButton::Middle) => {
                self.mode = Mode::Normal;
            }
            _ => {}
        }
        true
    }

    fn handle_move_mouse(&mut self, event: MouseEvent) -> bool {
        if let MouseEventKind::Down(MouseButton::Left) = event.kind {
            if let Some(hit) = crate::ui::widgets::hit_at(&self.ui_hits, event.column, event.row) {
                match hit {
                    UiHit::Node(id, _) => {
                        if let Mode::MoveMove(state) = &mut self.mode {
                            state.destination = id;
                        }
                    }
                    UiHit::Button(Button::Confirm) => {
                        if let Mode::MoveMove(state) = self.mode {
                            self.finish_move(state);
                            self.mode = Mode::Normal;
                        }
                    }
                    UiHit::Button(Button::Cancel) => self.mode = Mode::Normal,
                    _ => {}
                }
            }
        }
        true
    }

    fn handle_normal_mouse(&mut self, event: MouseEvent) -> bool {
        match self.screen {
            Screen::Home => self.handle_home_mouse(event),
            Screen::Editor => self.handle_editor_mouse(event),
        }
    }

    fn handle_home_mouse(&mut self, event: MouseEvent) -> bool {
        match event.kind {
            MouseEventKind::ScrollUp => self.home.move_selection(-1),
            MouseEventKind::ScrollDown => self.home.move_selection(1),
            MouseEventKind::Down(MouseButton::Left) => {
                let hit = crate::ui::widgets::hit_at(&self.ui_hits, event.column, event.row);
                let double = self.click.register(&event);
                if let Some(hit) = hit {
                    match hit {
                        UiHit::HomeRow(index) => {
                            self.home.selected = index;
                            if double {
                                self.open_selected_home_entry();
                            }
                        }
                        UiHit::Action(action) => self.dispatch(action),
                        _ => {}
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                if let Some(UiHit::HomeRow(index)) =
                    crate::ui::widgets::hit_at(&self.ui_hits, event.column, event.row)
                {
                    self.home.selected = index;
                    self.open_context_menu(ContextTarget::Home, (event.column, event.row));
                }
            }
            _ => {}
        }
        true
    }

    fn handle_editor_mouse(&mut self, event: MouseEvent) -> bool {
        match event.kind {
            MouseEventKind::ScrollUp
            | MouseEventKind::ScrollDown
            | MouseEventKind::ScrollLeft
            | MouseEventKind::ScrollRight => {
                self.handle_canvas_scroll(event);
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let hit = crate::ui::widgets::hit_at(&self.ui_hits, event.column, event.row);
                if let Some(UiHit::Action(action)) = hit {
                    self.dispatch(action);
                    return true;
                }
                if let Some(UiHit::Button(Button::Confirm)) = hit {
                    return true;
                }
                if hit == Some(UiHit::Minimap) {
                    self.center_from_minimap(event.column, event.row);
                    return true;
                }
                if hit == Some(UiHit::DescriptionPanel) {
                    return true;
                }
                let double = self.click.register(&event);
                match hit {
                    Some(UiHit::Node(id, indicator)) => {
                        let additive = event.modifiers.contains(KeyModifiers::CONTROL);
                        if let Some(editor) = self.editor.as_mut() {
                            if additive && editor.marked.is_empty() && id != editor.selected {
                                editor.marked.insert(editor.selected);
                            } else if !additive && !editor.marked.contains(&id) {
                                editor.marked.clear();
                            }
                            editor.selected = id;
                            editor.description_scroll = 0;
                        }
                        if additive {
                            self.click.reset();
                            self.node_drag = None;
                            self.dispatch(Action::ToggleMark);
                            self.sync_editor_layout();
                            return true;
                        }
                        match indicator {
                            Some(NodeIndicator::Fold) => {
                                self.click.reset();
                                self.toggle_selected_fold();
                            }
                            Some(NodeIndicator::Description) => {
                                self.click.reset();
                                self.edit_selected_description();
                            }
                            Some(NodeIndicator::Color) => {
                                self.click.reset();
                                self.open_node_color_picker(false);
                            }
                            None => {
                                if double {
                                    self.edit_selected_title();
                                } else {
                                    self.node_drag = Some(NodeDragState {
                                        node: id,
                                        active: false,
                                        target: None,
                                    });
                                }
                            }
                        }
                        self.sync_editor_layout();
                    }
                    Some(UiHit::Canvas) | None => {
                        if let Some(editor) = self.editor.as_ref() {
                            self.pan_drag = Some(PanDragState {
                                start: (event.column, event.row),
                                viewport: (editor.viewport.x, editor.viewport.y),
                            });
                        }
                    }
                    _ => {}
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(mut drag) = self.node_drag {
                    self.click.reset();
                    drag.active = true;
                    drag.target = self.node_drop_target(drag.node, event);
                    self.node_drag = Some(drag);
                } else if let Some(pan) = self.pan_drag {
                    if let Some(editor) = self.editor.as_mut() {
                        let dx = i32::from(event.column) - i32::from(pan.start.0);
                        let dy = i32::from(event.row) - i32::from(pan.start.1);
                        (editor.viewport.x, editor.viewport.y) = pan.viewport;
                        editor.viewport.pan(-dx, -dy);
                    }
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some(drag) = self.node_drag.take() {
                    if drag.active {
                        if let Some(target) = self.node_drop_target(drag.node, event) {
                            self.drop_node(drag.node, target);
                        }
                    }
                }
                self.pan_drag = None;
            }
            MouseEventKind::Down(MouseButton::Right) => {
                if let Some(hit) =
                    crate::ui::widgets::hit_at(&self.ui_hits, event.column, event.row)
                {
                    if let UiHit::Node(id, _) = hit {
                        if let Some(editor) = self.editor.as_mut() {
                            editor.selected = id;
                        }
                        self.sync_editor_layout();
                        self.open_context_menu(ContextTarget::Node(id), (event.column, event.row));
                    } else if hit == UiHit::Canvas {
                        self.open_context_menu(ContextTarget::Canvas, (event.column, event.row));
                    }
                }
            }
            _ => {}
        }
        true
    }

    fn handle_canvas_scroll(&mut self, event: MouseEvent) {
        if event.modifiers.contains(KeyModifiers::CONTROL) {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            let area = editor.canvas_area;
            if !crate::ui::widgets::inside(area, event.column, event.row) {
                return;
            }
            let increase = match event.kind {
                MouseEventKind::ScrollUp => true,
                MouseEventKind::ScrollDown => false,
                _ => return,
            };
            self.zoom(increase, Some((event.column - area.x, event.row - area.y)));
            return;
        }
        let horizontal = event.modifiers.contains(KeyModifiers::SHIFT)
            || matches!(
                event.kind,
                MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight
            );
        let (dx, dy) = crate::input::mouse::scroll_delta(&event, horizontal, 3);
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        editor.viewport.pan(dx, dy);
    }

    fn center_from_minimap(&mut self, x: u16, y: u16) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let area = editor.minimap_area;
        if area.width == 0 || area.height == 0 {
            return;
        }
        let bounds = editor.layout.bounds;
        let fx = f32::from(x.saturating_sub(area.x)) / f32::from(area.width.max(1));
        let fy = f32::from(y.saturating_sub(area.y)) / f32::from(area.height.max(1));
        let cx = bounds.x as f32 + fx * bounds.w as f32;
        let cy = bounds.y as f32 + fy * bounds.h as f32;
        editor
            .viewport
            .center_on(&crate::layout::CellRect::new(cx as i32, cy as i32, 1, 1));
    }

    fn node_drop_target(&self, node: Uuid, event: MouseEvent) -> Option<NodeDropTarget> {
        let editor = self.editor.as_ref()?;
        let root = editor.map.root_id;
        if node == root {
            return None;
        }
        let hit = crate::ui::widgets::hit_at(&self.ui_hits, event.column, event.row)?;
        let on_root = match hit {
            UiHit::Node(id, _) if id != root => return Some(NodeDropTarget::Parent(id)),
            UiHit::Node(_, _) => true,
            UiHit::Canvas => false,
            _ => return None,
        };
        if editor.map.layout != LayoutKind::Balanced {
            return on_root.then_some(NodeDropTarget::Parent(root));
        }

        // Compare in projected coordinates so panning, zoom and clipping all
        // use the same root position as the canvas renderer.
        let root_rect = editor.viewport.project_rect(&editor.layout.get(root)?.rect);
        let x = editor.viewport.x + i32::from(event.column) - i32::from(editor.canvas_area.x);
        let side = match x.cmp(&root_rect.center_x()) {
            std::cmp::Ordering::Less => BranchSide::Left,
            std::cmp::Ordering::Greater => BranchSide::Right,
            std::cmp::Ordering::Equal => return on_root.then_some(NodeDropTarget::Parent(root)),
        };
        let current = editor.layout.get(node)?.side.branch_side()?;
        if side == current && (!on_root || editor.map.parent(node) == Some(root)) {
            return None;
        }
        Some(NodeDropTarget::Branch(side))
    }

    fn drop_node(&mut self, node: Uuid, target: NodeDropTarget) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let result =
            match target {
                NodeDropTarget::Parent(parent) => {
                    if node == parent {
                        return;
                    }
                    let index = editor
                        .map
                        .children(parent)
                        .map_or(0, |children| children.len());
                    move_node(&editor.map, node, parent, index).map(|command| vec![command])
                }
                NodeDropTarget::Branch(side) => {
                    let displayed =
                        editor.map.root().children.iter().filter_map(|&id| {
                            Some((id, editor.layout.get(id)?.side.branch_side()?))
                        });
                    place_branch(&editor.map, node, side, displayed)
                }
            };
        match result {
            Ok(commands) if !commands.is_empty() => {
                if self.execute_editor("drag and drop move", commands, Some(node)) {
                    self.info("Subtree moved");
                }
            }
            Ok(_) => {}
            Err(err) => self.error(err.to_string()),
        }
    }
}

fn created_id(command: &EditCommand) -> Option<Uuid> {
    App::created_id_command(command)
}

/// Shared text input handling used by prompts, notes and the help search.
fn edit_text_input(
    input: &mut TextArea,
    key: KeyEvent,
    width: usize,
    height: usize,
    clipboard: &mut String,
) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    match key.code {
        KeyCode::Char('a') | KeyCode::Char('A') if ctrl => input.select_all(),
        KeyCode::Char('c') | KeyCode::Char('C') if ctrl => {
            if let Some(selected) = input.copy() {
                *clipboard = selected;
            }
        }
        KeyCode::Char('x') | KeyCode::Char('X') if ctrl => {
            if let Some(cut) = input.cut() {
                *clipboard = cut;
            }
        }
        KeyCode::Char('v') | KeyCode::Char('V') if ctrl => {
            if !clipboard.is_empty() {
                let text = clipboard.clone();
                input.insert_str(&text);
            }
        }
        KeyCode::Char('u') | KeyCode::Char('U') if ctrl => input.set_text(""),
        KeyCode::Backspace if ctrl || alt => input.delete_word_left(),
        KeyCode::Delete if ctrl || alt => input.delete_word_right(),
        KeyCode::Backspace => input.backspace(),
        KeyCode::Delete => input.delete(),
        KeyCode::Left => input.move_left(shift, ctrl || alt),
        KeyCode::Right => input.move_right(shift, ctrl || alt),
        KeyCode::Up => {
            if input.multiline {
                input.move_vertical(-1, shift, width);
            }
        }
        KeyCode::Down => {
            if input.multiline {
                input.move_vertical(1, shift, width);
            }
        }
        KeyCode::Home => input.move_home(shift, ctrl),
        KeyCode::End => input.move_end(shift, ctrl),
        KeyCode::PageUp => {
            if input.multiline {
                input.page_vertical(-1, shift, width, height.max(1));
            }
        }
        KeyCode::PageDown => {
            if input.multiline {
                input.page_vertical(1, shift, width, height.max(1));
            }
        }
        KeyCode::Enter => {
            if input.multiline {
                input.newline();
            } else {
                return false;
            }
        }
        KeyCode::Char(ch) if !ctrl && !alt => input.insert_char(ch),
        KeyCode::Tab if input.multiline => input.insert_char('\t'),
        _ => return false,
    }
    input.ensure_cursor_visible(width, height);
    true
}

fn adjust_setting(config: &mut Config, field: SettingField, direction: i32) {
    let increase = direction > 0;
    match field {
        SettingField::Theme => {
            let names = Theme::all_names();
            let index = names
                .iter()
                .position(|name| name.eq_ignore_ascii_case(&config.theme))
                .unwrap_or(0);
            let next = if increase {
                (index + 1) % names.len()
            } else {
                (index + names.len() - 1) % names.len()
            };
            config.theme = names[next].to_string();
        }
        SettingField::Layout => {
            config.layout = if increase {
                config.layout.next()
            } else {
                config.layout.next().next().next()
            };
        }
        SettingField::Mouse => config.mouse = !config.mouse,
        SettingField::Autosave => config.autosave = !config.autosave,
        SettingField::AutosaveDelay => {
            let step = if increase { 200 } else { -200 };
            config.autosave_delay_ms =
                (config.autosave_delay_ms as i64 + step).clamp(200, 60_000) as u64;
        }
        SettingField::BackupRetention => {
            let step = if increase { 1 } else { -1 };
            config.backup_retention =
                (config.backup_retention as i64 + step).clamp(0, 500) as usize;
        }
        SettingField::HistoryLimit => {
            let step = if increase { 10 } else { -10 };
            config.history_limit = (config.history_limit as i64 + step).clamp(10, 10_000) as usize;
        }
        SettingField::HorizontalGap => {
            let step = if increase { 1 } else { -1 };
            config.horizontal_gap = (config.horizontal_gap as i64 + step).clamp(2, 24) as u32;
        }
        SettingField::VerticalGap => {
            let step = if increase { 1 } else { -1 };
            config.vertical_gap = (config.vertical_gap as i64 + step).clamp(0, 8) as u32;
        }
        SettingField::NodeWidth => {
            let step = if increase { 2 } else { -2 };
            config.node_max_width = (config.node_max_width as i64 + step).clamp(16, 80) as u32;
        }
        SettingField::Minimap => config.show_minimap = !config.show_minimap,
        SettingField::NotesPanel => config.description_panel = !config.description_panel,
        SettingField::ColorMode => {
            config.color_mode = if increase {
                config.color_mode.next()
            } else {
                config.color_mode.next().next().next()
            };
        }
        SettingField::Save | SettingField::Cancel => {}
    }
}

/// Resolve the configured theme for the CLI export path.
pub fn configured_theme(config: &Config) -> Theme {
    Theme::resolve(&config.theme, config.custom_theme.as_ref()).0
}

/// Human-readable export settings used by the help screen.
pub fn export_option_summary(settings: &ExportSettings) -> String {
    format!(
        "{} · {} · {} · {}",
        settings.scope.label(),
        if settings.expand_all {
            "expanded"
        } else {
            "current folding"
        },
        settings.background.label(),
        settings.connections.label()
    )
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("screen", &self.screen)
            .field("mode", &self.mode)
            .field("maps", &self.home.entries.len())
            .field("has_editor", &self.editor.is_some())
            .finish()
    }
}

// Keep all exported option names in one place for the UI.
pub const EXPORT_OPTION_LABELS: &[(&str, &str)] = &[
    ("scope", "Entire / visible / subtree"),
    ("expand_all", "Expand folded branches"),
    ("descriptions", "Include node notes"),
    ("title", "Include map title"),
    ("dates", "Include created/modified dates"),
    ("fold", "Include fold indicators"),
    ("background", "Solid or transparent"),
    ("theme", "Current / light / dark"),
    ("connections", "Curved / orthogonal / straight"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Paths;
    use crate::domain::{NamedColor, NodeColor};
    use crate::export::{ConnectionStyle, ExportFormat, SvgBackground, SvgScope, SvgThemeChoice};
    use crate::input::Action;
    use crate::layout::Side;
    use crate::storage::BrokenMap;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use tempfile::TempDir;

    fn test_app() -> (App, TempDir) {
        let dir = TempDir::new().unwrap();
        let paths = Paths::for_data_dir(dir.path().to_path_buf());
        paths.ensure_dirs().unwrap();
        let store = Store::new(paths.clone(), 3);
        let app = App::new(paths, Config::default(), store, Vec::new()).unwrap();
        (app, dir)
    }

    /// A map with enough structure to exercise every renderer branch.
    fn rich_app() -> (App, TempDir, Uuid, Uuid, Uuid) {
        let (mut app, dir) = test_app();
        let mut map = MindMap::new("Rich <Map> & Notes");
        map.description =
            Some("A map used to exercise the terminal renderer and every dialog.".into());
        map.layout = LayoutKind::Balanced;
        let root = map.root_id;
        let alpha = map.add_child_direct(root, "Alpha").unwrap();
        let beta = map.add_child_direct(root, "Beta").unwrap();
        let auth = map.add_child_direct(alpha, "Auth & Session").unwrap();
        map.add_child_direct(alpha, "A very long node title that must wrap neatly")
            .unwrap();
        map.add_child_direct(beta, "日本語のノード").unwrap();
        let deep = map.add_child_direct(beta, "Deep").unwrap();
        map.add_child_direct(deep, "Deeper").unwrap();
        map.set_description(
            auth,
            Some(
                "# Authentication\n\n- tokens\n- sessions\n\n```rust\nlet x = 1;\n```\n\nA long note used to test scrolling in the side panel and Markdown preview. It keeps going so the panel has to wrap several lines and display a scroll hint.".into(),
            ),
        );
        map.set_description(root, Some("Root notes".into()));
        map.nodes.get_mut(&alpha).unwrap().style.foreground =
            Some(NodeColor::Named(NamedColor::Blue));
        map.nodes.get_mut(&beta).unwrap().style.background = Some(NodeColor::Rgb {
            r: 12,
            g: 34,
            b: 56,
        });
        map.layout = LayoutKind::Balanced;
        app.store.save(&mut map).unwrap();
        app.refresh_home();
        let id = map.id;
        assert!(app.open_map_id(id));
        let editor = app.editor.as_mut().unwrap();
        editor.description_panel = true;
        editor.show_minimap = true;
        editor.selected = auth;
        editor.search_query = "deep".into();
        editor.search_hits = editor.map.search("deep");
        app.mode = Mode::Normal;
        (app, dir, root, alpha, auth)
    }

    fn render(app: &mut App, width: u16, height: u16) {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                crate::ui::render(app, frame);
            })
            .unwrap();
    }

    fn click(app: &mut App, x: u16, y: u16) {
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        });
    }

    fn hit_point(app: &App, wanted: UiHit) -> Option<(u16, u16)> {
        app.ui_hits
            .iter()
            .rev()
            .find(|(_, hit)| *hit == wanted)
            .map(|(rect, _)| (rect.x + rect.width / 2, rect.y))
    }

    #[test]
    fn slash_search_keeps_the_first_letter_and_opens_the_first_match() {
        let (mut app, _dir, root, _, _) = rich_app();
        let editor = app.editor.as_mut().unwrap();
        editor.search_query.clear();
        editor.search_hits.clear();
        editor.map.add_child_direct(root, "Pool").unwrap();
        let first = editor.map.add_child_direct(root, "Toolbox").unwrap();
        let second = editor.map.add_child_direct(root, "Tools").unwrap();
        editor.layout_dirty = true;
        for ch in "/tool".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        let Mode::Prompt(prompt) = &app.mode else {
            panic!("search prompt")
        };
        assert_eq!(prompt.input.text, "tool");
        app.handle_key(key(KeyCode::Enter));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.search_query, "tool");
        assert_eq!(editor.search_hits.len(), 2);
        assert_eq!(editor.selected, first);
        app.handle_key(key(KeyCode::F(3)));
        assert_eq!(app.editor.as_ref().unwrap().selected, second);
        for ch in "/pool".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.editor.as_ref().unwrap().search_query, "pool");
    }

    #[test]
    fn import_prompt_completes_fuzzy_paths_and_opens_files() {
        let (mut app, dir) = test_app();
        let folder = dir.path().join("Project Notes");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("Roadmap 2026.MD");
        std::fs::write(&file, "# Roadmap\n\n- Review").unwrap();
        std::fs::write(folder.join("ignore.png"), "").unwrap();
        app.handle_key(key(KeyCode::Char('i')));
        app.handle_paste(format!("{}/pnt", dir.path().display()));
        app.handle_key(key(KeyCode::Tab));
        let Mode::Prompt(prompt) = &app.mode else {
            panic!("import prompt")
        };
        assert_eq!(prompt.input.text, format!("{}/", folder.display()));
        assert_eq!(prompt.suggestions.as_ref().unwrap().len(), 1);
        for ch in "rd26".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        app.handle_key(key(KeyCode::Down));
        render(&mut app, 80, 24);
        assert!(hit_point(&app, UiHit::Row(0)).is_some());
        app.handle_key(key(KeyCode::Enter));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.map.name, "Roadmap");
        assert_eq!(editor.map.node_count(), 2);
    }

    #[test]
    fn import_prompt_handles_mouse_selection_and_missing_files() {
        let (mut app, dir) = test_app();
        let file = dir.path().join("こんにちは.md");
        std::fs::write(&file, "# Welcome").unwrap();
        app.dispatch(Action::Import);
        app.handle_paste(format!("{}/missing.md", dir.path().display()));
        app.handle_key(key(KeyCode::Enter));
        let Mode::Prompt(prompt) = &app.mode else {
            panic!("import prompt")
        };
        assert!(prompt.error.is_some());
        app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        app.handle_paste(format!("{}/こち", dir.path().display()));
        render(&mut app, 80, 24);
        let row = hit_point(&app, UiHit::Row(0)).unwrap();
        click(&mut app, row.0, row.1);
        let Mode::Prompt(prompt) = &app.mode else {
            panic!("import prompt")
        };
        assert_eq!(prompt.input.text, file.to_str().unwrap());
        render(&mut app, 80, 24);
        let open = hit_point(&app, UiHit::Button(Button::Confirm)).unwrap();
        click(&mut app, open.0, open.1);
        assert_eq!(app.editor.as_ref().unwrap().map.name, "Welcome");
    }

    #[test]
    fn home_state_filters_and_sorts() {
        let mut home = HomeState::default();
        let mut map = MindMap::new("Zebra");
        let first = MapSummary::from_map(&map, PathBuf::new());
        map.name = "Alpha".into();
        let second = MapSummary::from_map(&map, PathBuf::new());
        home.entries = vec![MapEntry::Valid(first), MapEntry::Valid(second)];
        home.query = "alp".into();
        home.rebuild();
        assert_eq!(home.visible_entries().count(), 1);
        assert_eq!(home.selected_entry().unwrap().display_name(), "Alpha");
    }

    #[test]
    fn actions_route_from_key_sequences() {
        let (mut app, _dir) = test_app();
        app.dispatch(Action::NewMap);
        assert!(matches!(app.mode, Mode::Prompt(_)));
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(matches!(app.mode, Mode::Normal));
    }

    #[test]
    fn creates_map_and_opens_editor() {
        let (mut app, _dir) = test_app();
        app.dispatch(Action::NewMap);
        for ch in "Test map".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.screen, Screen::Editor);
        assert!(app.editor.is_some());
        assert_eq!(app.editor.as_ref().unwrap().map.name, "Test map");
    }

    #[test]
    fn detail_levels_cycle() {
        assert_eq!(DetailLevel::Normal.increase(), DetailLevel::Detailed);
        assert_eq!(DetailLevel::Normal.decrease(), DetailLevel::Compact);
        assert_eq!(DetailLevel::Compact.decrease(), DetailLevel::Compact);
    }

    #[test]
    fn export_field_cycles() {
        let mut field = ExportField::Format;
        for _ in 0..ExportField::ALL.len() {
            field = field.next();
        }
        assert_eq!(field, ExportField::Format);
        assert_eq!(ExportField::Format.previous(), ExportField::Cancel);
    }

    #[test]
    fn home_renders_empty_filtered_broken_and_scrolled_lists() {
        let (mut app, dir) = test_app();
        render(&mut app, 120, 36);
        render(&mut app, 20, 6);
        app.home.query = "nothing".into();
        app.home.rebuild();
        render(&mut app, 80, 24);
        app.home.query.clear();
        app.home.rebuild();
        for index in 0..24 {
            let mut map = MindMap::new(format!("Map {index}"));
            map.description = if index % 3 == 0 {
                Some(format!("Description for map {index} with a long tail"))
            } else {
                None
            };
            app.store.save(&mut map).unwrap();
        }
        app.home.entries.push(MapEntry::Broken(BrokenMap {
            path: dir.path().join("broken.json"),
            file_id: None,
            error: "invalid JSON".into(),
        }));
        app.home.entries.push(MapEntry::Broken(BrokenMap {
            path: dir.path().join("broken-with-id.json"),
            file_id: Some(Uuid::new_v4()),
            error: "future schema".into(),
        }));
        app.home.selected = 20;
        app.home.rebuild();
        for (width, height) in [(140, 40), (100, 24), (70, 18), (50, 12), (30, 8)] {
            render(&mut app, width, height);
        }
        app.home.error = Some("a home page error".into());
        app.info("a notification");
        render(&mut app, 100, 24);
    }

    #[test]
    fn editor_renders_sizes_layouts_and_visual_modes() {
        let (mut app, _dir, _root, alpha, _auth) = rich_app();
        for size in [
            (150, 45),
            (120, 36),
            (90, 30),
            (60, 20),
            (30, 10),
            (10, 4),
            (0, 0),
        ] {
            render(&mut app, size.0, size.1);
        }
        for layout in [
            LayoutKind::Balanced,
            LayoutKind::LeftToRight,
            LayoutKind::RightToLeft,
            LayoutKind::TopToBottom,
        ] {
            if let Some(editor) = app.editor.as_mut() {
                editor.map.layout = layout;
                editor.layout_dirty = true;
                editor.detail = DetailLevel::Detailed;
            }
            render(&mut app, 120, 36);
            if let Some(editor) = app.editor.as_mut() {
                editor.detail = DetailLevel::Compact;
            }
            render(&mut app, 120, 36);
        }
        if let Some(editor) = app.editor.as_mut() {
            editor.selected = alpha;
            editor.map.nodes.get_mut(&alpha).unwrap().collapsed = true;
            editor.description_panel = false;
            editor.show_minimap = true;
            editor.dirty = true;
            editor.read_warning = Some("recovered from backup".into());
        }
        render(&mut app, 110, 30);
        app.mode = Mode::MoveMove(MoveState {
            node: alpha,
            destination: app.editor.as_ref().unwrap().map.root_id,
        });
        render(&mut app, 110, 30);
        app.mode = Mode::Normal;
        app.notice = Some(Notice {
            text: "saved".into(),
            level: NoticeLevel::Warning,
            created: Instant::now(),
        });
        render(&mut app, 110, 30);
        app.notice = Some(Notice {
            text: "boom".into(),
            level: NoticeLevel::Error,
            created: Instant::now(),
        });
        render(&mut app, 110, 30);
        app.notice = None;
    }

    #[test]
    fn every_dialog_renders_in_normal_and_tiny_terminals() {
        let (mut app, _dir, root, alpha, auth) = rich_app();
        let mut modes = Vec::new();
        for kind in [
            PromptKind::NewMap,
            PromptKind::RenameMap,
            PromptKind::NodeTitle(alpha),
            PromptKind::HomeSearch,
            PromptKind::EditorSearch,
            PromptKind::ImportPath,
            PromptKind::ExpandDepth,
        ] {
            let mut prompt = PromptState::single(kind, "sample text", false);
            prompt.error = Some("sample prompt error".into());
            modes.push(Mode::Prompt(prompt));
        }
        modes.push(Mode::Prompt(PromptState::single(
            PromptKind::MapDescription,
            "# Markdown\\n\\n- one\\n- two\\n\\nSome notes",
            true,
        )));
        modes.push(Mode::Description(DescriptionState {
            id: auth,
            title: "Auth & Session".into(),
            input: TextArea::new("# Heading\\n\\n- item\\n\\n```\\ncode\\n```", true),
            preview: true,
            discard_armed: true,
            original: "old".into(),
        }));
        modes.push(Mode::Description(DescriptionState {
            id: root,
            title: "Root".into(),
            input: TextArea::new("", true),
            preview: false,
            discard_armed: false,
            original: String::new(),
        }));
        modes.push(Mode::Confirm(ConfirmState {
            kind: ConfirmKind::DeleteMap(Uuid::new_v4()),
            yes: true,
            message: "Delete this map?".into(),
        }));
        modes.push(Mode::Confirm(ConfirmState {
            kind: ConfirmKind::OverwriteExport,
            yes: false,
            message: "Overwrite?".into(),
        }));
        for target in [ColorTarget::Node(auth), ColorTarget::Map(Uuid::new_v4())] {
            for focus in [ColorFocus::Slot, ColorFocus::Palette, ColorFocus::Custom] {
                let mut picker =
                    ColorPickerState::new(target, ColorSlot::Foreground, false, &app.theme);
                picker.focus = focus;
                picker.custom = TextArea::single_line("#abcdef");
                picker.error = Some("bad color".into());
                modes.push(Mode::ColorPicker(picker));
            }
        }
        modes.push(Mode::ColorPicker(ColorPickerState::new(
            ColorTarget::Node(auth),
            ColorSlot::Background,
            true,
            &app.theme,
        )));
        for format in ExportFormat::ALL {
            let mut state = ExportState::new(
                format,
                PathBuf::from("/tmp/export-output"),
                "Rich map".into(),
            );
            state.settings.scope = SvgScope::Visible;
            state.settings.subtree_root = Some(alpha);
            state.settings.expand_all = false;
            state.settings.include_descriptions = true;
            state.settings.background = SvgBackground::Transparent;
            state.settings.theme = SvgThemeChoice::Dark;
            state.settings.connections = ConnectionStyle::Orthogonal;
            state.error = Some("export error".into());
            state.field = ExportField::Path;
            modes.push(Mode::Export(state));
        }
        modes.push(Mode::ThemePicker(ThemePickerState {
            names: Theme::all_names()
                .iter()
                .map(|name| name.to_string())
                .collect(),
            index: 2,
        }));
        let mut settings = SettingsState {
            config: Config::default(),
            field: SettingField::Theme,
            error: Some("settings error".into()),
        };
        settings.config.backup_retention = 1;
        settings.config.history_limit = 1;
        settings.config.vertical_gap = 1;
        modes.push(Mode::Settings(settings));
        let mut help = HelpState::new();
        help.focus = HelpFocus::List;
        help.selected = 99;
        help.scroll = 99;
        help.query = TextArea::single_line("mouse");
        modes.push(Mode::Help(help));
        let mut help = HelpState::new();
        help.query = TextArea::single_line("no-such-entry");
        modes.push(Mode::Help(help));
        app.mode = Mode::Help(HelpState::new());
        render(&mut app, 130, 40);
        for position in [(0, 0), (100, 30)] {
            for target in [
                ContextTarget::Home,
                ContextTarget::Node(auth),
                ContextTarget::Canvas,
            ] {
                modes.push(Mode::ContextMenu(ContextMenuState {
                    target,
                    items: app.build_context_items(target),
                    selected: 0,
                    position,
                    size: (0, 0),
                }));
            }
        }
        modes.push(Mode::MoveMove(MoveState {
            node: alpha,
            destination: root,
        }));
        for mode in modes {
            app.mode = mode;
            render(&mut app, 130, 40);
            render(&mut app, 42, 14);
        }
    }

    #[test]
    fn prompt_mouse_buttons_submit_and_cancel() {
        let (mut app, _dir) = test_app();
        app.dispatch(Action::NewMap);
        for ch in "Mouse map".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        render(&mut app, 120, 36);
        let (x, y) = hit_point(&app, UiHit::Button(Button::Confirm)).unwrap();
        click(&mut app, x, y);
        assert_eq!(app.screen, Screen::Editor);

        app.dispatch(Action::EditTitle);
        for ch in "renamed".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        render(&mut app, 120, 36);
        let (x, y) = hit_point(&app, UiHit::Button(Button::Confirm)).unwrap();
        click(&mut app, x, y);
        assert_eq!(
            app.editor
                .as_ref()
                .unwrap()
                .map
                .get(app.editor.as_ref().unwrap().selected)
                .unwrap()
                .title,
            "renamed"
        );

        app.dispatch(Action::EditTitle);
        render(&mut app, 120, 36);
        let (x, y) = hit_point(&app, UiHit::Button(Button::Cancel)).unwrap();
        click(&mut app, x, y);
        assert!(matches!(app.mode, Mode::Normal));

        app.dispatch(Action::Search);
        app.handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
        render(&mut app, 120, 36);
        let (x, y) = hit_point(&app, UiHit::Button(Button::Cancel)).unwrap();
        click(&mut app, x, y);
        assert!(matches!(app.mode, Mode::Normal));
    }

    #[test]
    fn description_mouse_save_and_discard_confirmation() {
        let (mut app, _dir, _root, _alpha, auth) = rich_app();
        app.dispatch(Action::EditDescription);
        assert!(matches!(app.mode, Mode::Description(_)));
        app.handle_paste("more notes".into());
        render(&mut app, 120, 36);
        let (x, y) = hit_point(&app, UiHit::Button(Button::Confirm)).unwrap();
        click(&mut app, x, y);
        assert!(matches!(app.mode, Mode::Normal));
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .map
            .get(auth)
            .unwrap()
            .description
            .as_deref()
            .unwrap()
            .contains("more notes"));

        app.dispatch(Action::EditDescription);
        app.handle_paste("discard me".into());
        render(&mut app, 120, 36);
        let (x, y) = hit_point(&app, UiHit::Button(Button::Cancel)).unwrap();
        click(&mut app, x, y);
        assert!(matches!(app.mode, Mode::Description(_)));
        render(&mut app, 120, 36);
        let (x, y) = hit_point(&app, UiHit::Button(Button::Cancel)).unwrap();
        click(&mut app, x, y);
        assert!(matches!(app.mode, Mode::Normal));
        assert!(!app
            .editor
            .as_ref()
            .unwrap()
            .map
            .get(auth)
            .unwrap()
            .description
            .as_deref()
            .unwrap()
            .contains("discard me"));
    }

    #[test]
    fn export_and_settings_mouse_buttons_follow_keyboard_behavior() {
        let (mut app, _dir, _root, _alpha, _auth) = rich_app();
        app.dispatch(Action::Export);
        render(&mut app, 120, 40);
        let cancel = hit_point(&app, UiHit::Button(Button::Cancel)).unwrap();
        click(&mut app, cancel.0, cancel.1);
        assert!(matches!(app.mode, Mode::Normal));

        app.dispatch(Action::Export);
        if let Mode::Export(state) = &mut app.mode {
            state.path = TextArea::single_line(
                _dir.path()
                    .join("mouse-export.svg")
                    .to_string_lossy()
                    .to_string(),
            );
        }
        render(&mut app, 120, 40);
        let export = hit_point(&app, UiHit::Button(Button::Confirm)).unwrap();
        click(&mut app, export.0, export.1);
        assert!(matches!(app.mode, Mode::Normal));
        assert!(_dir.path().join("mouse-export.svg").exists());

        app.dispatch(Action::Settings);
        render(&mut app, 120, 40);
        let cancel = hit_point(&app, UiHit::Button(Button::Cancel)).unwrap();
        click(&mut app, cancel.0, cancel.1);
        assert!(matches!(app.mode, Mode::Normal));

        app.dispatch(Action::Settings);
        if let Mode::Settings(state) = &mut app.mode {
            state.config.theme = "nord".into();
        }
        render(&mut app, 120, 40);
        let save = hit_point(&app, UiHit::Button(Button::Confirm)).unwrap();
        click(&mut app, save.0, save.1);
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(app.config.theme, "nord");
    }

    #[test]
    fn picker_cycles_slots_swatches_and_custom_input_in_both_directions() {
        let (mut app, _dir, _, _, _) = rich_app();
        app.dispatch(Action::Color);
        for (code, expected) in [
            (KeyCode::Tab, ColorFocus::Palette),
            (KeyCode::Right, ColorFocus::Palette),
            (KeyCode::Tab, ColorFocus::Custom),
            (KeyCode::Tab, ColorFocus::Slot),
            (KeyCode::BackTab, ColorFocus::Custom),
            (KeyCode::BackTab, ColorFocus::Palette),
            (KeyCode::BackTab, ColorFocus::Slot),
        ] {
            app.handle_key(key(code));
            let Mode::ColorPicker(picker) = &app.mode else {
                panic!("color picker")
            };
            assert_eq!(picker.focus, expected);
        }
        let Mode::ColorPicker(picker) = &app.mode else {
            panic!("color picker")
        };
        assert_eq!(picker.index, 2);
        assert_eq!(picker.slot, ColorSlot::Pair);
        app.handle_key(key(KeyCode::Esc));
        app.dispatch(Action::Home);
        app.dispatch(Action::Color);
        for (code, expected) in [
            (KeyCode::Tab, ColorFocus::Custom),
            (KeyCode::Tab, ColorFocus::Palette),
        ] {
            app.handle_key(key(code));
            let Mode::ColorPicker(picker) = &app.mode else {
                panic!("color picker")
            };
            assert_eq!(picker.focus, expected);
        }
    }

    #[test]
    fn recent_colors_keep_one_complete_style_per_node_across_picker_sessions() {
        let (mut app, dir, root, _, auth) = rich_app();
        let map_id = app.editor.as_ref().unwrap().map.id;
        app.handle_key(key(KeyCode::Char('c')));
        app.handle_key(key(KeyCode::Left));
        render(&mut app, 80, 24);
        assert!(hit_point(&app, UiHit::ColorSlot(ColorSlot::Recently)).is_some());
        assert!(hit_point(&app, UiHit::Row(0)).is_none());
        app.handle_key(key(KeyCode::Esc));

        for (slot, value) in [
            (ColorSlot::Foreground, "#123abc"),
            (ColorSlot::Background, "#214365"),
            (ColorSlot::Border, "#fedcba"),
            (ColorSlot::Connection, "#eeee11"),
        ] {
            app.handle_key(key(KeyCode::Char('c')));
            let Mode::ColorPicker(picker) = &app.mode else {
                panic!("color picker")
            };
            let mut current = picker.slot;
            while current != slot {
                app.handle_key(key(KeyCode::Right));
                current = current.next();
            }
            app.handle_key(key(KeyCode::Tab));
            app.handle_key(key(KeyCode::Tab));
            assert!(app.handle_paste(value.to_owned()));
            app.handle_key(key(KeyCode::Enter));
            let style = &app.editor.as_ref().unwrap().map.node(auth).unwrap().style;
            assert_eq!(
                app.store.recent_colors().unwrap(),
                std::slice::from_ref(style)
            );
        }
        let expected = NodeStyle {
            foreground: NodeColor::parse("#123abc"),
            background: NodeColor::parse("#214365"),
            border: NodeColor::parse("#fedcba"),
            connection: NodeColor::parse("#eeee11"),
            ..NodeStyle::default()
        };
        assert_eq!(
            app.store.recent_colors().unwrap(),
            std::slice::from_ref(&expected)
        );
        app.dispatch(Action::Undo);
        assert_eq!(app.store.recent_colors().unwrap()[0].connection, None);
        app.dispatch(Action::Redo);
        assert_eq!(
            app.store.recent_colors().unwrap(),
            std::slice::from_ref(&expected)
        );

        let paths = Paths::for_data_dir(dir.path().to_path_buf());
        let store = Store::new(paths.clone(), 3);
        let mut reopened = App::new(paths, Config::default(), store, Vec::new()).unwrap();
        assert!(reopened.open_map_id(map_id));
        reopened.dispatch(Action::Root);
        reopened.handle_key(key(KeyCode::Char('c')));
        let Mode::ColorPicker(picker) = &reopened.mode else {
            panic!("color picker")
        };
        assert_eq!(picker.slot, ColorSlot::Recently);
        assert_eq!(picker.recent_colors, std::slice::from_ref(&expected));
        reopened.handle_key(key(KeyCode::Tab));
        reopened.handle_key(key(KeyCode::Enter));
        let editor = reopened.editor.as_ref().unwrap();
        assert_eq!(editor.map.node(root).unwrap().style, expected);
        assert_eq!(editor.history.undo_len(), 1);
        assert_eq!(
            reopened.store.recent_colors().unwrap(),
            std::slice::from_ref(&expected)
        );
        reopened.dispatch(Action::Undo);
        assert!(reopened
            .editor
            .as_ref()
            .unwrap()
            .map
            .root()
            .style
            .is_default());
        assert_eq!(reopened.store.recent_colors().unwrap(), [expected]);
    }

    #[test]
    fn recent_colors_reuse_shared_styles_and_select_older_combinations() {
        let (mut app, _dir, root, alpha, auth) = rich_app();
        app.editor.as_mut().unwrap().marked.extend([root, auth]);
        app.dispatch(Action::Color);
        app.handle_key(key(KeyCode::Tab));
        app.handle_key(key(KeyCode::Enter));
        let shared = app.editor.as_ref().unwrap().map.root().style.clone();
        assert_eq!(
            app.store.recent_colors().unwrap(),
            std::slice::from_ref(&shared)
        );
        app.dispatch(Action::Escape);
        app.dispatch(Action::Color);
        for code in [KeyCode::Right, KeyCode::Tab, KeyCode::Right, KeyCode::Enter] {
            app.handle_key(key(code));
        }
        let newer = app
            .editor
            .as_ref()
            .unwrap()
            .map
            .node(auth)
            .unwrap()
            .style
            .clone();
        assert_eq!(
            app.store.recent_colors().unwrap(),
            [newer.clone(), shared.clone()]
        );
        app.editor.as_mut().unwrap().selected = alpha;
        app.dispatch(Action::Color);
        app.handle_key(key(KeyCode::Down));
        let Mode::ColorPicker(picker) = &app.mode else {
            panic!("color picker")
        };
        assert_eq!(picker.index, 1);
        render(&mut app, 80, 24);
        let row = hit_point(&app, UiHit::Row(1)).unwrap();
        click(&mut app, row.0, row.1);
        assert_eq!(
            app.editor.as_ref().unwrap().map.node(alpha).unwrap().style,
            shared
        );
        assert_eq!(app.store.recent_colors().unwrap(), [shared, newer]);
    }

    #[test]
    fn custom_swatches_survive_restart_and_only_successful_edits_are_saved() {
        let (mut app, dir, _, _, _) = rich_app();
        let map_id = app.editor.as_ref().unwrap().map.id;
        for (value, key_code) in [
            ("#123456", KeyCode::Esc),
            ("invalid", KeyCode::Enter),
            ("#AbCdEf", KeyCode::Enter),
            ("#abcdef", KeyCode::Enter),
        ] {
            app.dispatch(Action::Color);
            if matches!(&app.mode, Mode::ColorPicker(picker) if picker.slot == ColorSlot::Recently)
            {
                app.handle_key(key(KeyCode::Right));
            }
            app.handle_key(key(KeyCode::Tab));
            app.handle_key(key(KeyCode::Tab));
            assert!(app.handle_paste(value.to_owned()));
            app.handle_key(key(key_code));
            if value == "invalid" {
                assert!(matches!(app.mode, Mode::ColorPicker(_)));
                app.handle_key(key(KeyCode::Esc));
            }
        }
        let paths = Paths::for_data_dir(dir.path().to_path_buf());
        let store = Store::new(paths.clone(), 3);
        let mut reopened = App::new(paths, Config::default(), store, Vec::new()).unwrap();
        assert!(reopened.open_map_id(map_id));
        reopened.dispatch(Action::Color);
        reopened.handle_key(key(KeyCode::Right));
        let Mode::ColorPicker(picker) = &reopened.mode else {
            panic!("color picker")
        };
        assert_eq!(picker.saved_colors, [Rgb::new(0xab, 0xcd, 0xef)]);
        let index = picker.first_saved();
        render(&mut reopened, 80, 24);
        let row = hit_point(&reopened, UiHit::Row(index)).unwrap();
        click(&mut reopened, row.0, row.1);
        assert_eq!(
            reopened
                .editor
                .as_ref()
                .unwrap()
                .map
                .root()
                .style
                .foreground,
            NodeColor::parse("#abcdef")
        );
    }

    #[test]
    fn picker_uses_the_active_theme_and_applies_both_colors_in_one_edit() {
        let (mut app, _dir, _root, alpha, auth) = rich_app();
        app.apply_theme_name("light");
        let editor = app.editor.as_mut().unwrap();
        editor.marked.extend([alpha, auth]);
        let before = editor.map.nodes.clone();
        let undo = editor.history.undo_len();
        app.handle_key(key(KeyCode::Char('c')));
        let Mode::ColorPicker(picker) = &app.mode else {
            panic!("color picker")
        };
        assert_eq!(picker.slot, ColorSlot::Pair);
        assert_eq!(picker.suggestions.len(), 7);
        assert_eq!(picker.suggestions[0].0, "Lavender");
        app.handle_key(key(KeyCode::Tab));
        app.handle_key(key(KeyCode::Enter));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.history.undo_len(), undo + 1);
        for id in [alpha, auth] {
            let style = &editor.map.get(id).unwrap().style;
            assert_eq!(style.foreground, NodeColor::parse("#d6c6ff"));
            assert_eq!(style.background, NodeColor::parse("#30254d"));
        }
        app.dispatch(Action::Undo);
        assert_eq!(app.editor.as_ref().unwrap().map.nodes, before);
        app.dispatch(Action::Redo);
        app.dispatch(Action::Color);
        render(&mut app, 80, 24);
        let fill = hit_point(&app, UiHit::ColorSlot(ColorSlot::Background)).unwrap();
        click(&mut app, fill.0, fill.1);
        assert!(matches!(app.mode, Mode::ColorPicker(_)));
        render(&mut app, 80, 24);
        let mint = hit_point(&app, UiHit::Row(2)).unwrap();
        click(&mut app, mint.0, mint.1);
        let style = &app.editor.as_ref().unwrap().map.get(auth).unwrap().style;
        assert_eq!(style.foreground, NodeColor::parse("#d6c6ff"));
        assert_eq!(style.background, NodeColor::parse("#103632"));
    }

    #[test]
    fn custom_background_can_be_pasted_and_reset_without_changing_text() {
        let (mut app, _dir, _root, _alpha, auth) = rich_app();
        let original = app
            .editor
            .as_ref()
            .unwrap()
            .map
            .get(auth)
            .unwrap()
            .style
            .clone();
        app.dispatch(Action::Color);
        for code in [KeyCode::Right, KeyCode::Right, KeyCode::Tab, KeyCode::Tab] {
            app.handle_key(key(code));
        }
        assert!(app.handle_paste("#41291e".into()));
        app.handle_key(key(KeyCode::Enter));
        let style = &app.editor.as_ref().unwrap().map.get(auth).unwrap().style;
        assert_eq!(style.background, NodeColor::parse("#41291e"));
        assert_eq!(style.foreground, original.foreground);
        app.dispatch(Action::Color);
        for code in [
            KeyCode::Right,
            KeyCode::Right,
            KeyCode::Right,
            KeyCode::Tab,
            KeyCode::Left,
            KeyCode::Enter,
        ] {
            app.handle_key(key(code));
        }
        assert_eq!(
            app.editor.as_ref().unwrap().map.get(auth).unwrap().style,
            original
        );
    }

    #[test]
    fn color_and_theme_picker_mouse_rows_apply_immediately() {
        let (mut app, _dir, _root, alpha, _auth) = rich_app();
        app.dispatch(Action::Color);
        render(&mut app, 130, 40);
        let row = hit_point(&app, UiHit::Row(3)).unwrap();
        click(&mut app, row.0, row.1);
        // Picking a swatch applies it immediately and closes the picker.
        assert!(matches!(app.mode, Mode::Normal));
        let color = app
            .editor
            .as_ref()
            .unwrap()
            .map
            .get(alpha)
            .unwrap()
            .style
            .foreground;
        assert!(color.is_some());

        app.dispatch(Action::Theme);
        render(&mut app, 130, 40);
        let row = hit_point(&app, UiHit::Row(3)).unwrap();
        click(&mut app, row.0, row.1);
        // Selecting a theme preview row applies and closes the picker.
        assert!(matches!(app.mode, Mode::Normal));
    }

    #[test]
    fn home_mouse_selects_opens_toolbar_and_context_menu() {
        let (mut app, _dir) = test_app();
        for name in ["First", "Second"] {
            let mut map = MindMap::new(name);
            app.store.save(&mut map).unwrap();
        }
        app.refresh_home();
        render(&mut app, 120, 36);
        let row = hit_point(&app, UiHit::HomeRow(1)).unwrap();
        click(&mut app, row.0, row.1);
        assert_eq!(app.home.selected, 1);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: row.0,
            row: row.1,
            modifiers: KeyModifiers::NONE,
        });
        assert!(matches!(app.mode, Mode::ContextMenu(_)));
        app.mode = Mode::Normal;
        let action = hit_point(&app, UiHit::Action(Action::NewMap)).unwrap();
        click(&mut app, action.0, action.1);
        assert!(matches!(app.mode, Mode::Prompt(_)));
        app.mode = Mode::Normal;
        render(&mut app, 120, 36);
        let row = hit_point(&app, UiHit::HomeRow(0)).unwrap();
        click(&mut app, row.0, row.1);
        click(&mut app, row.0, row.1);
        assert_eq!(app.screen, Screen::Editor);
    }

    #[test]
    fn marked_nodes_receive_one_undoable_color_edit_with_keyboard_or_mouse() {
        let (mut app, _dir, root, alpha, auth) = rich_app();
        app.editor.as_mut().unwrap().selected = root;
        render(&mut app, 120, 36);
        let (column, row) = hit_point(&app, UiHit::Node(alpha, None)).unwrap();
        let event = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::CONTROL,
        };
        app.handle_mouse(event);
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.marked, BTreeSet::from([root, alpha]));
        assert_eq!(editor.selected, alpha);
        assert!(app.node_drag.is_none());
        app.handle_mouse(event);
        assert_eq!(app.editor.as_ref().unwrap().marked, BTreeSet::from([root]));
        app.handle_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE));
        assert_eq!(
            app.editor.as_ref().unwrap().marked,
            BTreeSet::from([root, alpha])
        );
        app.editor.as_mut().unwrap().selected = auth;
        app.dispatch(Action::Color);
        render(&mut app, 100, 30);
        let Mode::ColorPicker(mut picker) = std::mem::replace(&mut app.mode, Mode::Normal) else {
            panic!("color picker")
        };
        picker.slot = ColorSlot::Border;
        picker.focus = ColorFocus::Custom;
        picker.custom = TextArea::single_line("#123abc");
        let before = app.editor.as_ref().unwrap().map.nodes.clone();
        let count = app.editor.as_ref().unwrap().history.undo_len();
        assert!(app.apply_color(&picker));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.history.undo_len(), count + 1);
        for id in [root, alpha] {
            assert_eq!(
                editor.map.node(id).unwrap().style.border,
                NodeColor::parse("#123abc")
            );
        }
        assert_eq!(editor.map.node(auth).unwrap().style, before[&auth].style);
        assert_eq!(editor.selected, auth);
        app.dispatch(Action::Undo);
        assert_eq!(app.editor.as_ref().unwrap().map.nodes, before);
        app.dispatch(Action::Redo);
        assert_eq!(
            app.editor
                .as_ref()
                .unwrap()
                .map
                .node(root)
                .unwrap()
                .style
                .border,
            NodeColor::parse("#123abc")
        );
        app.dispatch(Action::Escape);
        assert!(app.editor.as_ref().unwrap().marked.is_empty());
    }

    #[test]
    fn overlapping_marked_branches_are_colored_once_and_deleted_marks_are_pruned() {
        let (mut app, _dir, root, alpha, auth) = rich_app();
        let editor = app.editor.as_mut().unwrap();
        let before = editor.map.nodes.clone();
        editor.marked.extend([root, alpha, auth]);
        let edits = set_colors(
            &editor.map,
            editor.marked.iter().copied(),
            ColorSlot::Background,
            NodeColor::parse("#902233"),
            true,
        )
        .unwrap();
        assert_eq!(edits.len(), before.len());
        let mut picker = ColorPickerState::new(
            ColorTarget::Node(alpha),
            ColorSlot::Background,
            true,
            &app.theme,
        );
        picker.focus = ColorFocus::Custom;
        picker.custom = TextArea::single_line("#902233");
        assert!(app.apply_color(&picker));
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .map
            .nodes
            .values()
            .all(|n| n.style.background == NodeColor::parse("#902233")));
        app.dispatch(Action::Undo);
        assert_eq!(app.editor.as_ref().unwrap().map.nodes, before);
        app.editor.as_mut().unwrap().selected = alpha;
        app.dispatch(Action::Cut);
        assert_eq!(app.editor.as_ref().unwrap().marked, BTreeSet::from([root]));
    }

    #[test]
    fn zoom_keys_and_wheel_anchor_the_view_and_preserve_node_hits() {
        let (mut app, _dir, root, _, _) = rich_app();
        render(&mut app, 120, 36);
        app.dispatch(Action::Root);
        let editor = app.editor.as_ref().unwrap();
        let root_rect = editor.layout.get(root).unwrap().rect;
        let center = root_rect.center();
        let original = editor.viewport;
        let anchor = original.canvas_to_screen(center.0, center.1).unwrap();
        app.handle_key(KeyEvent::new(KeyCode::Char('+'), KeyModifiers::SHIFT));
        render(&mut app, 120, 36);
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.viewport.zoom_label(), "125%");
        assert_eq!(
            editor.viewport.canvas_to_screen(center.0, center.1),
            Some(anchor)
        );
        assert!(editor.viewport.project_rect(&root_rect).w > root_rect.w);
        let notes = hit_point(&app, UiHit::Node(root, Some(NodeIndicator::Description))).unwrap();
        click(&mut app, notes.0, notes.1);
        assert!(matches!(app.mode, Mode::Description(_)));
        app.handle_key(key(KeyCode::Esc));
        app.handle_key(key(KeyCode::Char('-')));
        assert_eq!(app.editor.as_ref().unwrap().viewport, original);

        let area = app.editor.as_ref().unwrap().canvas_area;
        let pointer = (10, 8);
        let point = original.screen_to_canvas(pointer.0, pointer.1);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: area.x + pointer.0,
            row: area.y + pointer.1,
            modifiers: KeyModifiers::CONTROL,
        });
        render(&mut app, 120, 36);
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(
            editor.viewport.canvas_to_screen(point.0, point.1),
            Some(pointer)
        );
        assert_eq!(editor.selected, root);
        assert!(!editor.dirty);
    }

    #[test]
    fn fit_shows_the_whole_map_and_tracks_resize_and_folding() {
        let (mut app, _dir, root, _, _) = rich_app();
        let editor = app.editor.as_mut().unwrap();
        for i in 0..35 {
            editor
                .map
                .add_child_direct(root, format!("Branch {i}"))
                .unwrap();
        }
        editor.layout_dirty = true;
        render(&mut app, 90, 24);
        app.handle_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL));
        for (width, height) in [(90, 24), (60, 16), (120, 40)] {
            render(&mut app, width, height);
            let editor = app.editor.as_ref().unwrap();
            assert!(editor.viewport.fitted());
            assert!(editor.viewport.scale() < 1.0);
            let bounds = editor.viewport.project_rect(&editor.layout.bounds);
            assert_eq!(
                editor.viewport.content_rect().intersection(&bounds),
                Some(bounds)
            );
            for id in &editor.layout.order {
                assert!(hit_point(&app, UiHit::Node(*id, None)).is_some());
            }
            assert!(hit_point(&app, UiHit::Minimap).is_none());
        }
        app.dispatch(Action::Root);
        app.dispatch(Action::Fit);
        app.dispatch(Action::ToggleFold);
        assert_eq!(app.editor.as_ref().unwrap().viewport.scale(), 1.0);
        app.dispatch(Action::ToggleFold);
        assert!(app.editor.as_ref().unwrap().viewport.scale() < 1.0);
        app.dispatch(Action::Pan(Direction::Down));
        assert!(!app.editor.as_ref().unwrap().viewport.fitted());
    }

    #[test]
    fn manual_panning_survives_redraws_and_focus_can_be_recovered() {
        let (mut app, _dir, root, _, _) = rich_app();
        render(&mut app, 120, 36);
        app.dispatch(Action::Root);
        let initial = app.editor.as_ref().unwrap().viewport;
        let wheel = |kind, modifiers| MouseEvent {
            kind,
            column: 1,
            row: 4,
            modifiers,
        };
        for _ in 0..50 {
            app.handle_mouse(wheel(MouseEventKind::ScrollDown, KeyModifiers::NONE));
            app.handle_mouse(wheel(MouseEventKind::ScrollUp, KeyModifiers::SHIFT));
            render(&mut app, 120, 36);
        }
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.viewport.x, initial.x - 150);
        assert_eq!(editor.viewport.y, initial.y + 150);
        assert!(!editor
            .viewport
            .content_rect()
            .intersects(&editor.layout.bounds));
        assert_eq!(editor.selected, root);

        click(&mut app, 1, 4);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: 11,
            row: 9,
            modifiers: KeyModifiers::NONE,
        });
        render(&mut app, 120, 36);
        let dragged = app.editor.as_ref().unwrap().viewport;
        assert_eq!((dragged.x, dragged.y), (initial.x - 160, initial.y + 145));
        app.dispatch(Action::Pan(Direction::Right));
        render(&mut app, 120, 36);
        assert_eq!(
            app.editor.as_ref().unwrap().viewport.x,
            dragged.x + PAN_STEP
        );

        app.dispatch(Action::Left);
        render(&mut app, 120, 36);
        let editor = app.editor.as_ref().unwrap();
        assert_ne!(editor.selected, root);
        assert!(editor
            .viewport
            .rect_to_screen(&editor.layout.get(editor.selected).unwrap().rect)
            .is_some());
        app.dispatch(Action::Root);
        assert_eq!(app.editor.as_ref().unwrap().viewport, initial);
    }

    #[test]
    fn drag_across_root_moves_the_whole_branch_and_preserves_other_sides() {
        let (mut app, _dir, root, alpha, auth) = rich_app();
        render(&mut app, 80, 24);
        app.dispatch(Action::Fit);
        render(&mut app, 80, 24);
        let editor = app.editor.as_ref().unwrap();
        let original = editor.map.nodes.clone();
        let map_id = editor.map.id;
        let beta = editor.map.root().children[1];
        assert_eq!(editor.layout.get(alpha).unwrap().side, Side::Left);
        assert_eq!(editor.layout.get(beta).unwrap().side, Side::Right);
        let center = hit_point(&app, UiHit::Node(root, None)).unwrap();
        let empty = (center.0 + 10, editor.canvas_area.y);
        assert_eq!(
            crate::ui::widgets::hit_at(&app.ui_hits, empty.0, empty.1),
            Some(UiHit::Canvas)
        );
        drag_node(&mut app, alpha, empty);
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.history.undo_len(), 1);
        assert_eq!(editor.selected, alpha);
        assert_eq!(editor.map.root().children, original[&root].children);
        assert_eq!(editor.map.parent(auth), Some(alpha));
        for id in [alpha, auth, beta] {
            assert_eq!(editor.layout.get(id).unwrap().side, Side::Right);
        }
        app.dispatch(Action::Undo);
        assert_eq!(app.editor.as_ref().unwrap().map.nodes, original);
        app.dispatch(Action::Redo);
        assert!(app.save_editor(false));
        assert!(app.open_map_id(map_id));
        render(&mut app, 120, 36);
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.layout.get(auth).unwrap().side, Side::Right);
        assert_eq!(
            editor.map.node(alpha).unwrap().branch_side,
            Some(BranchSide::Right)
        );

        app.editor.as_mut().unwrap().viewport.pan(3, -2);
        render(&mut app, 120, 36);
        let center = hit_point(&app, UiHit::Node(root, None)).unwrap();
        drag_node(&mut app, alpha, (center.0 - 2, center.1));
        render(&mut app, 120, 36);
        assert_eq!(hit_point(&app, UiHit::Node(root, None)), Some(center));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.layout.get(alpha).unwrap().side, Side::Left);
        assert_eq!(editor.layout.get(auth).unwrap().side, Side::Left);
        assert_eq!(editor.layout.get(beta).unwrap().side, Side::Right);
    }

    fn drag_node(app: &mut App, node: Uuid, destination: (u16, u16)) {
        let source = hit_point(app, UiHit::Node(node, None)).unwrap();
        click(app, source.0, source.1);
        for kind in [
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            app.handle_mouse(MouseEvent {
                kind,
                column: destination.0,
                row: destination.1,
                modifiers: KeyModifiers::NONE,
            });
        }
    }

    #[test]
    fn nested_drag_to_opposite_side_reparents_once_and_respects_layout_and_node_targets() {
        let (mut app, _dir, root, alpha, auth) = rich_app();
        let editor = app.editor.as_mut().unwrap();
        let child = editor.map.add_child_direct(auth, "Token").unwrap();
        editor.layout_dirty = true;
        render(&mut app, 160, 40);
        app.dispatch(Action::Fit);
        render(&mut app, 160, 40);
        let original = app.editor.as_ref().unwrap().map.nodes.clone();
        let center = hit_point(&app, UiHit::Node(root, None)).unwrap();
        drag_node(&mut app, auth, (center.0 + 2, center.1));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.map.parent(auth), Some(root));
        assert_eq!(editor.map.parent(child), Some(auth));
        assert_eq!(editor.layout.get(child).unwrap().side, Side::Right);
        assert_eq!(editor.history.undo_len(), 1);
        app.dispatch(Action::Undo);
        assert_eq!(app.editor.as_ref().unwrap().map.nodes, original);

        render(&mut app, 160, 40);
        let beta = original[&root].children[1];
        let target = hit_point(&app, UiHit::Node(beta, None)).unwrap();
        drag_node(&mut app, auth, target);
        assert_eq!(app.editor.as_ref().unwrap().map.parent(auth), Some(beta));
        app.dispatch(Action::Undo);
        let editor = app.editor.as_mut().unwrap();
        editor.map.layout = LayoutKind::LeftToRight;
        editor.layout_dirty = true;
        render(&mut app, 160, 40);
        let center = hit_point(&app, UiHit::Node(root, None)).unwrap();
        drag_node(&mut app, alpha, (center.0 - 8, 3));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.history.undo_len(), 0);
        assert_eq!(editor.map.nodes, original);
    }

    #[test]
    fn editor_mouse_indicators_scroll_drag_and_minimap_work() {
        let (mut app, _dir, root, alpha, auth) = rich_app();
        if let Some(editor) = app.editor.as_mut() {
            editor.selected = root;
        }
        render(&mut app, 120, 36);
        let fold = app
            .ui_hits
            .iter()
            .rev()
            .find(
                |(_, hit)| matches!(hit, UiHit::Node(id, Some(NodeIndicator::Fold)) if *id == root),
            )
            .map(|(rect, _)| (rect.x, rect.y))
            .unwrap();
        click(&mut app, fold.0, fold.1);
        assert!(app.editor.as_ref().unwrap().map.collapsed(root));

        if let Some(editor) = app.editor.as_mut() {
            editor.map.nodes.get_mut(&root).unwrap().collapsed = false;
            editor.layout_dirty = true;
        }
        render(&mut app, 120, 36);
        let desc = app
            .ui_hits
            .iter()
            .rev()
            .find(|(_, hit)| {
                matches!(hit, UiHit::Node(id, Some(NodeIndicator::Description)) if *id == auth)
            })
            .map(|(rect, _)| (rect.x, rect.y))
            .unwrap();
        click(&mut app, desc.0, desc.1);
        assert!(matches!(app.mode, Mode::Description(_)));
        app.mode = Mode::Normal;

        render(&mut app, 120, 36);
        let color = hit_point(&app, UiHit::Node(alpha, Some(NodeIndicator::Color))).unwrap();
        click(&mut app, color.0, color.1);
        assert!(matches!(app.mode, Mode::ColorPicker(_)));
        app.mode = Mode::Normal;

        render(&mut app, 120, 36);
        let node = hit_point(&app, UiHit::Node(alpha, None)).unwrap();
        click(&mut app, node.0, node.1);
        assert_eq!(app.editor.as_ref().unwrap().selected, alpha);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: node.0 + 2,
            row: node.1 + 1,
            modifiers: KeyModifiers::NONE,
        });
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: node.0 + 2,
            row: node.1 + 1,
            modifiers: KeyModifiers::NONE,
        });

        render(&mut app, 120, 36);
        let canvas = hit_point(&app, UiHit::Canvas).unwrap();
        click(&mut app, canvas.0, canvas.1);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: canvas.0 + 4,
            row: canvas.1 + 2,
            modifiers: KeyModifiers::NONE,
        });
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: canvas.0 + 4,
            row: canvas.1 + 2,
            modifiers: KeyModifiers::NONE,
        });

        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: canvas.0,
            row: canvas.1,
            modifiers: KeyModifiers::NONE,
        });
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollRight,
            column: canvas.0,
            row: canvas.1,
            modifiers: KeyModifiers::SHIFT,
        });
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: canvas.0,
            row: canvas.1,
            modifiers: KeyModifiers::CONTROL,
        });

        render(&mut app, 120, 36);
        let minimap = hit_point(&app, UiHit::Minimap).unwrap();
        click(&mut app, minimap.0, minimap.1);

        render(&mut app, 120, 36);
        let node = hit_point(&app, UiHit::Node(auth, None)).unwrap();
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: node.0,
            row: node.1,
            modifiers: KeyModifiers::NONE,
        });
        assert!(matches!(app.mode, Mode::ContextMenu(_)));
    }

    #[test]
    fn context_menu_mouse_and_keyboard_choose_items() {
        let (mut app, _dir, _root, alpha, _auth) = rich_app();
        app.dispatch(Action::ContextMenu);
        assert!(matches!(app.mode, Mode::ContextMenu(_)));
        render(&mut app, 120, 36);
        let row = hit_point(&app, UiHit::Row(0)).unwrap();
        click(&mut app, row.0, row.1);
        assert!(matches!(app.mode, Mode::Prompt(_)));
        app.mode = Mode::Normal;

        app.dispatch(Action::ContextMenu);
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(matches!(app.mode, Mode::Normal));

        app.dispatch(Action::ContextMenu);
        app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(matches!(app.mode, Mode::Normal));

        if let Some(editor) = app.editor.as_mut() {
            editor.selected = alpha;
        }
        app.dispatch(Action::ContextMenu);
        render(&mut app, 120, 36);
        let row = hit_point(&app, UiHit::Row(4)).unwrap();
        click(&mut app, row.0, row.1);
        assert!(app.editor.as_ref().unwrap().map.node_count() >= 8);
    }

    #[test]
    fn move_overlay_keyboard_and_mouse_move_nodes() {
        let (mut app, _dir, root, alpha, _auth) = rich_app();
        if let Some(editor) = app.editor.as_mut() {
            editor.selected = alpha;
        }
        app.dispatch(Action::MoveNode);
        assert!(matches!(app.mode, Mode::MoveMove(_)));
        app.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        render(&mut app, 120, 36);
        let cancel = hit_point(&app, UiHit::Button(Button::Cancel)).unwrap();
        click(&mut app, cancel.0, cancel.1);
        assert!(matches!(app.mode, Mode::Normal));

        app.dispatch(Action::MoveNode);
        render(&mut app, 120, 36);
        let destination = hit_point(&app, UiHit::Node(root, None)).unwrap();
        click(&mut app, destination.0, destination.1);
        let confirm = hit_point(&app, UiHit::Button(Button::Confirm)).unwrap();
        click(&mut app, confirm.0, confirm.1);
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(app.editor.as_ref().unwrap().map.parent(alpha), Some(root));
    }

    #[test]
    fn settings_keys_adjust_every_field_and_save() {
        let (mut app, _dir) = test_app();
        app.dispatch(Action::Settings);
        let mode = std::mem::replace(&mut app.mode, Mode::Normal);
        let Mode::Settings(mut state) = mode else {
            panic!("settings expected");
        };
        for field in SettingField::ALL {
            state.field = field;
            app.handle_settings_key(
                &mut state,
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            );
            app.handle_settings_key(&mut state, KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
            app.handle_settings_key(
                &mut state,
                KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
            );
            app.handle_settings_key(&mut state, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
            app.handle_settings_key(
                &mut state,
                KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE),
            );
        }
        state.field = SettingField::Save;
        assert!(!app.handle_settings_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
        ));
        app.mode = Mode::Settings(SettingsState {
            config: Config::default(),
            field: SettingField::Cancel,
            error: None,
        });
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(app.mode, Mode::Normal));
    }

    #[test]
    fn prompt_submissions_handle_success_and_failure_for_every_kind() {
        let (mut app, _dir, _root, _alpha, _auth) = rich_app();
        let cases = [
            (PromptKind::NewMap, "Another map"),
            (PromptKind::RenameMap, "Renamed map"),
            (PromptKind::MapDescription, "Map notes"),
        ];
        for (kind, text) in cases {
            let state = PromptState::single(kind, text, false);
            app.submit_prompt(&state).unwrap();
        }
        let selected = app.editor.as_ref().unwrap().selected;
        let node_title =
            PromptState::single(PromptKind::NodeTitle(selected), "Renamed node", false);
        app.submit_prompt(&node_title).unwrap();
        let depth = PromptState::single(PromptKind::ExpandDepth, "1", false);
        app.submit_prompt(&depth).unwrap();
        let mut failing = PromptState::single(PromptKind::NewMap, "", false);
        assert!(app.submit_prompt(&failing).is_err());
        failing = PromptState::single(PromptKind::NewMap, "Renamed map", false);
        assert!(app.submit_prompt(&failing).is_err());
        let invalid_depth = PromptState::single(PromptKind::ExpandDepth, "oops", false);
        assert!(app.submit_prompt(&invalid_depth).is_err());
        let bad_import = PromptState::single(PromptKind::ImportPath, "/missing/file.mm", false);
        assert!(app.submit_prompt(&bad_import).is_err());
    }

    #[test]
    fn keyboard_actions_cover_editor_and_home_commands() {
        let (mut app, _dir, _root, alpha, _auth) = rich_app();
        if let Some(editor) = app.editor.as_mut() {
            editor.selected = alpha;
        }
        let actions = [
            Action::Help,
            Action::Escape,
            Action::Up,
            Action::Down,
            Action::Left,
            Action::Right,
            Action::AddChild,
            Action::AddSibling,
            Action::EditTitle,
            Action::EditDescription,
            Action::ToggleDescriptionPanel,
            Action::Delete,
            Action::Copy,
            Action::Cut,
            Action::Paste,
            Action::MoveNode,
            Action::ReorderUp,
            Action::ReorderDown,
            Action::Color,
            Action::BranchColor,
            Action::ToggleFold,
            Action::FoldSubtree,
            Action::UnfoldSubtree,
            Action::FoldAll,
            Action::UnfoldAll,
            Action::ExpandDepthPrompt,
            Action::Pan(Direction::Left),
            Action::Pan(Direction::Right),
            Action::Pan(Direction::Up),
            Action::Pan(Direction::Down),
            Action::DetailIn,
            Action::DetailOut,
            Action::Root,
            Action::Center,
            Action::Fit,
            Action::Search,
            Action::SearchNext,
            Action::SearchPrevious,
            Action::Undo,
            Action::Redo,
            Action::Theme,
            Action::Settings,
            Action::Export,
            Action::Layout,
            Action::Home,
            Action::Save,
            Action::ContextMenu,
        ];
        for action in actions {
            app.mode = Mode::Normal;
            app.dispatch(action);
            render(&mut app, 120, 36);
            app.mode = Mode::Normal;
            if app.screen == Screen::Home {
                app.open_map_id(
                    app.home
                        .selected_summary()
                        .map(|summary| summary.id)
                        .unwrap_or_default(),
                );
            }
            if app.editor.is_none() {
                let mut map = MindMap::new("Fallback");
                app.store.save(&mut map).unwrap();
                let id = map.id;
                app.open_map_id(id);
            }
        }
    }

    #[test]
    fn keyboard_dialogs_cover_navigation_and_editing_paths() {
        let (mut app, _dir, _root, alpha, _auth) = rich_app();
        let mut prompt = PromptState::single(PromptKind::NodeTitle(alpha), "abc def", false);
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL)
        ));
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)
        ));
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL)
        ));
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL)
        ));
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)
        ));
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE)
        ));
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)
        ));
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE)
        ));
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT)
        ));
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)
        ));
        assert!(app.handle_prompt_key(
            &mut prompt,
            KeyEvent::new(KeyCode::Home, KeyModifiers::NONE)
        ));
        assert!(app.handle_prompt_key(&mut prompt, KeyEvent::new(KeyCode::End, KeyModifiers::NONE)));
        let mut multiline = PromptState::single(PromptKind::MapDescription, "one", true);
        app.handle_prompt_key(
            &mut multiline,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        app.handle_prompt_key(
            &mut multiline,
            KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
        );
        app.handle_prompt_key(
            &mut multiline,
            KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE),
        );
        app.handle_prompt_key(
            &mut multiline,
            KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
        );
        app.handle_prompt_key(
            &mut multiline,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );

        let mut description = DescriptionState {
            id: alpha,
            title: "Alpha".into(),
            input: TextArea::new("hello", true),
            preview: false,
            discard_armed: false,
            original: "old".into(),
        };
        assert!(app.handle_description_key(
            &mut description,
            KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)
        ));
        assert!(app.handle_description_key(
            &mut description,
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL)
        ));
        assert!(app.handle_description_key(
            &mut description,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
        ));
        assert!(!app.handle_description_key(
            &mut description,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
        ));
        assert!(!app.handle_description_key(
            &mut description,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)
        ));

        let mut color = ColorPickerState::new(
            ColorTarget::Node(alpha),
            ColorSlot::Foreground,
            false,
            &app.theme,
        );
        for key in [
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Enter,
            KeyCode::Esc,
        ] {
            app.handle_color_key(&mut color, KeyEvent::new(key, KeyModifiers::NONE));
        }
        color.focus = ColorFocus::Custom;
        color.custom = TextArea::single_line("blue");
        assert!(app.apply_color(&color));
        color.custom = TextArea::single_line("not-a-color");
        assert!(!app.apply_color(&color));

        let mut export = ExportState::new(
            ExportFormat::Svg,
            _dir.path().join("keys.svg"),
            "Rich".into(),
        );
        for key in [
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Enter,
        ] {
            app.handle_export_key(&mut export, KeyEvent::new(key, KeyModifiers::NONE));
        }
        export.field = ExportField::Path;
        app.handle_export_key(
            &mut export,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
        );
        export.field = ExportField::Export;
        assert!(!app.handle_export_key(
            &mut export,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
        ));
        export.field = ExportField::Cancel;
        assert!(!app.handle_export_key(
            &mut export,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
        ));
        export.path = TextArea::single_line("");
        export.field = ExportField::Export;
        assert!(app.handle_export_key(
            &mut export,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
        ));

        let mut theme = ThemePickerState {
            names: Theme::all_names()
                .iter()
                .map(|name| name.to_string())
                .collect(),
            index: 0,
        };
        app.handle_theme_key(
            &mut theme,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
        );
        app.handle_theme_key(
            &mut theme,
            KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE),
        );
        app.handle_theme_key(
            &mut theme,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        app.handle_theme_key(&mut theme, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));

        let mut help = HelpState::new();
        for key in [
            KeyCode::Char('m'),
            KeyCode::Tab,
            KeyCode::Down,
            KeyCode::Up,
            KeyCode::PageDown,
            KeyCode::PageUp,
            KeyCode::Char('/'),
            KeyCode::Esc,
        ] {
            app.handle_help_key(&mut help, KeyEvent::new(key, KeyModifiers::NONE));
        }

        let mut confirm = ConfirmState {
            kind: ConfirmKind::DeleteNode(alpha),
            yes: true,
            message: "Delete?".into(),
        };
        for key in [
            KeyCode::Left,
            KeyCode::Tab,
            KeyCode::Char('y'),
            KeyCode::Char('n'),
        ] {
            app.handle_confirm_key(&mut confirm, KeyEvent::new(key, KeyModifiers::NONE));
            confirm.kind = ConfirmKind::DeleteNode(alpha);
        }
        app.handle_confirm_key(
            &mut confirm,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
    }

    fn notice_contains(app: &App, needle: &str) -> bool {
        app.notice
            .as_ref()
            .map(|notice| notice.text.to_lowercase().contains(&needle.to_lowercase()))
            .unwrap_or(false)
    }

    fn submit_prompt_text(app: &mut App, text: &str) {
        let Mode::Prompt(mut prompt) = std::mem::replace(&mut app.mode, Mode::Normal) else {
            panic!("expected an open prompt");
        };
        prompt.input.set_text(text);
        let result = app.submit_prompt(&prompt);
        assert!(result.is_ok(), "prompt failed: {:?}", result.err());
        app.mode = Mode::Normal;
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn home_sorting_filtering_and_selection_edges() {
        let mut home = HomeState::default();
        assert!(home.is_empty());
        assert!(home.selected_entry().is_none());
        assert!(home.selected_summary().is_none());
        home.move_selection(1);
        assert_eq!(home.selected, 0);
        assert!(!home.select_id(Uuid::new_v4()));

        assert_eq!(SortMode::Updated.label(), "Recently modified");
        assert_eq!(SortMode::Name.label(), "Name");
        assert_eq!(SortMode::Created.label(), "Date created");
        assert_eq!(SortMode::Updated.next(), SortMode::Name);
        assert_eq!(SortMode::Name.next(), SortMode::Created);
        assert_eq!(SortMode::Created.next(), SortMode::Updated);

        let mut older = MindMap::new("zulu older");
        older.description = Some("contains Needle in the notes".into());
        older.created_at = chrono::Utc::now() - chrono::Duration::days(3);
        older.updated_at = chrono::Utc::now() - chrono::Duration::days(2);
        let mut newer = MindMap::new("Alpha newer");
        newer.created_at = chrono::Utc::now() - chrono::Duration::days(1);
        newer.updated_at = chrono::Utc::now();
        let older_id = older.id;
        let newer_id = newer.id;
        home.entries = vec![
            MapEntry::Valid(MapSummary::from_map(&older, PathBuf::new())),
            MapEntry::Valid(MapSummary::from_map(&newer, PathBuf::new())),
            MapEntry::Broken(BrokenMap {
                path: PathBuf::from("/tmp/Corrupt-Entry.json"),
                file_id: Some(Uuid::new_v4()),
                error: "invalid".into(),
            }),
        ];
        home.rebuild();
        assert_eq!(home.order.len(), 3);
        assert_eq!(home.visible_entries().count(), 3);
        assert_eq!(home.selected_entry().unwrap().display_name(), "Alpha newer");

        home.sort = SortMode::Name;
        home.rebuild();
        assert_eq!(
            home.visible_entries().next().unwrap().display_name(),
            "Alpha newer"
        );
        assert!(home.select_id(older_id));
        assert_eq!(home.selected, 2);
        assert!(!home.select_id(newer_id) || home.selected == 0);

        home.sort = SortMode::Created;
        home.rebuild();
        assert_eq!(
            home.visible_entries().next().unwrap().display_name(),
            "Alpha newer"
        );

        home.query = "needle".into();
        home.rebuild();
        assert_eq!(home.visible_entries().count(), 1);
        assert_eq!(
            home.visible_entries().next().unwrap().display_name(),
            "zulu older"
        );
        home.query = "corrupt-entry".into();
        home.rebuild();
        assert_eq!(home.visible_entries().count(), 1);
        assert!(matches!(home.selected_entry(), Some(MapEntry::Broken(_))));

        home.move_selection(10);
        assert_eq!(home.selected, 0);
        home.move_selection(-10);
        assert_eq!(home.selected, 0);
    }

    #[test]
    fn startup_warnings_themes_and_save_lifecycle() {
        let (mut app, _dir) = test_app();
        app.config_warnings = vec!["first warning".into(), "second warning".into()];
        app.show_startup_warnings();
        assert!(notice_contains(&app, "first warning"));
        assert!(notice_contains(&app, "second warning"));
        assert!(app.warnings_shown);
        app.warn("replacement");
        app.show_startup_warnings();
        assert!(notice_contains(&app, "replacement"));

        app.apply_theme_name("nord");
        assert!(app.theme.name.eq_ignore_ascii_case("nord"));
        app.apply_theme_name("not-a-real-theme");
        assert!(notice_contains(&app, "not-a-real-theme") || notice_contains(&app, "unknown"));

        assert!(!app.open_map_by_name("missing map"));
        assert!(app.editor.is_none());
        assert!(notice_contains(&app, "missing map") || notice_contains(&app, "No mind map"));

        let mut themed = MindMap::new("Themed map");
        themed.theme = Some("gruvbox".into());
        let themed_id = themed.id;
        app.store.save(&mut themed).unwrap();
        app.refresh_home();
        assert!(app.open_map_by_name("Themed map"));
        assert!(app.theme.name.eq_ignore_ascii_case("gruvbox"));
        assert_eq!(app.screen, Screen::Editor);
        assert_eq!(app.editor.as_ref().unwrap().map.id, themed_id);

        assert!(app.save_editor(true));
        assert!(app.save_editor(false));
        app.editor.as_mut().unwrap().dirty = true;
        assert!(app.save_editor(true));
        assert!(notice_contains(&app, "Saved"));

        // The open editor exposes display helpers used by the header.
        let editor = app.editor.as_mut().unwrap();
        assert_eq!(editor.nodes(), 1);
        assert_eq!(editor.selected_title(), "Central idea");
        assert!(editor.selected_path().contains("Central idea"));
        assert_eq!(editor.map.root_id, editor.selected);

        // Autosave after the debounce window.
        app.notice = None;
        app.config.autosave = true;
        app.config.autosave_delay_ms = 200;
        {
            let editor = app.editor.as_mut().unwrap();
            editor.dirty = true;
            editor.last_change = Instant::now() - Duration::from_secs(2);
        }
        app.tick();
        assert!(!app.editor.as_ref().unwrap().dirty);

        // Expired notices disappear on tick even when nothing else happens.
        app.notice = Some(Notice {
            text: "stale".into(),
            level: NoticeLevel::Info,
            created: Instant::now() - Duration::from_secs(30),
        });
        app.tick();
        assert!(app.notice.is_none());

        // Saving into a blocked maps path reports an error and prevents leaving.
        let maps_dir = app.paths.maps_dir.clone();
        std::fs::remove_dir_all(&maps_dir).unwrap();
        std::fs::write(&maps_dir, b"not a directory").unwrap();
        {
            let editor = app.editor.as_mut().unwrap();
            editor.dirty = true;
        }
        assert!(!app.save_editor(true));
        assert!(notice_contains(&app, "Save failed") || notice_contains(&app, "failed"));
        app.back_to_home();
        assert_eq!(app.screen, Screen::Editor);
        assert!(notice_contains(&app, "Fix the save error"));
        app.request_quit();
        assert!(!app.should_quit);

        app.refresh_home();
        assert!(app.home.error.is_some());
        std::fs::remove_file(&maps_dir).unwrap();
        std::fs::create_dir_all(&maps_dir).unwrap();
        app.refresh_home();
        assert!(app.home.error.is_none());
        app.editor.as_mut().unwrap().dirty = true;
        assert!(app.save_editor(false));
        app.back_to_home();
        assert_eq!(app.screen, Screen::Home);
        assert!(app.editor.is_none());

        // The custom Debug implementation is used by diagnostics.
        assert!(format!("{app:?}").contains("maps"));
    }

    #[test]
    fn editor_actions_cover_tree_editing_and_guards() {
        let (mut app, dir, root, alpha, auth) = rich_app();

        // Add a child and a sibling, including their title prompts.
        app.editor.as_mut().unwrap().selected = alpha;
        app.dispatch(Action::AddChild);
        let Mode::Prompt(prompt) = &app.mode else {
            panic!("child title prompt expected");
        };
        assert!(matches!(prompt.kind, PromptKind::NodeTitle(_)));
        let added = match prompt.kind {
            PromptKind::NodeTitle(id) => id,
            _ => unreachable!(),
        };
        submit_prompt_text(&mut app, "New child");
        assert_eq!(app.editor.as_ref().unwrap().selected, added);
        assert_eq!(
            app.editor.as_ref().unwrap().map.get(added).unwrap().title,
            "New child"
        );

        app.dispatch(Action::AddSibling);
        submit_prompt_text(&mut app, "New sibling");
        assert_eq!(
            app.editor.as_ref().unwrap().map.get(added).unwrap().title,
            "New child"
        );

        // Guards for operations the tree cannot support.
        app.editor.as_mut().unwrap().selected = root;
        app.dispatch(Action::AddSibling);
        assert!(notice_contains(&app, "root"));
        app.dispatch(Action::Delete);
        assert!(notice_contains(&app, "root"));
        app.dispatch(Action::MoveNode);
        assert!(notice_contains(&app, "root"));
        app.editor.as_mut().unwrap().selected = added;
        app.dispatch(Action::ToggleFold);
        assert!(notice_contains(&app, "no children"));

        // Copy, paste, cut, duplicate and paste again.
        app.editor.as_mut().unwrap().selected = auth;
        app.dispatch(Action::Copy);
        assert!(app.clipboard.is_some());
        app.editor.as_mut().unwrap().selected = alpha;
        app.dispatch(Action::Paste);
        assert!(notice_contains(&app, "Pasted"));
        app.editor.as_mut().unwrap().selected = auth;
        app.dispatch(Action::Cut);
        assert!(notice_contains(&app, "Cut"));
        app.editor.as_mut().unwrap().selected = alpha;
        app.dispatch(Action::Paste);
        assert!(notice_contains(&app, "Pasted"));
        app.dispatch(Action::Duplicate);
        assert!(notice_contains(&app, "duplicated") || notice_contains(&app, "Subtree"));
        app.clipboard = None;
        app.dispatch(Action::Paste);
        assert!(notice_contains(&app, "Clipboard is empty"));

        // Reordering at the boundaries and across siblings.
        app.editor.as_mut().unwrap().selected = root;
        let children = app
            .editor
            .as_ref()
            .unwrap()
            .map
            .children(root)
            .unwrap()
            .to_vec();
        app.editor.as_mut().unwrap().selected = children[0];
        app.dispatch(Action::ReorderUp);
        assert!(notice_contains(&app, "cannot move further"));
        app.editor.as_mut().unwrap().selected = children[1];
        app.dispatch(Action::ReorderUp);
        app.dispatch(Action::ReorderDown);

        // Root cut is refused, but cutting a non-root works.
        app.editor.as_mut().unwrap().selected = root;
        app.dispatch(Action::Cut);
        assert!(notice_contains(&app, "home page"));
        app.editor.as_mut().unwrap().selected = added;
        app.dispatch(Action::Cut);
        assert!(notice_contains(&app, "Cut"));

        // Folding all, folding a subtree, unfolding again and empty changes.
        app.dispatch(Action::FoldAll);
        assert!(app.editor.as_ref().unwrap().map.collapsed(root));
        app.dispatch(Action::FoldAll);
        assert!(notice_contains(&app, "Nothing to fold"));
        app.dispatch(Action::UnfoldAll);
        assert!(!app.editor.as_ref().unwrap().map.collapsed(root));
        app.editor.as_mut().unwrap().selected = alpha;
        app.dispatch(Action::FoldSubtree);
        app.dispatch(Action::UnfoldSubtree);
        app.editor.as_mut().unwrap().selected = app.editor.as_ref().unwrap().map.root_id;
        app.dispatch(Action::ToggleFold);
        app.dispatch(Action::ToggleFold);

        // Hiding the selection and revealing it again.
        {
            let editor = app.editor.as_mut().unwrap();
            editor.map.nodes.get_mut(&alpha).unwrap().collapsed = true;
            editor.selected = auth;
            editor.layout_dirty = true;
        }
        app.ensure_selection_visible();
        assert_ne!(app.editor.as_ref().unwrap().selected, auth);
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .map
            .is_visible(app.editor.as_ref().unwrap().selected));
        {
            let editor = app.editor.as_mut().unwrap();
            editor.map.nodes.get_mut(&alpha).unwrap().collapsed = false;
            editor.selected = auth;
        }

        // Search prompts, search cycling and the empty/failed search notes.
        app.dispatch(Action::Search);
        submit_prompt_text(&mut app, "Auth");
        assert!(!app.editor.as_ref().unwrap().search_hits.is_empty());
        app.dispatch(Action::SearchNext);
        app.dispatch(Action::SearchPrevious);
        app.dispatch(Action::Search);
        submit_prompt_text(&mut app, "nothing-matches");
        assert!(notice_contains(&app, "No matches"));
        app.editor.as_mut().unwrap().search_hits.clear();
        app.editor.as_mut().unwrap().search_query.clear();
        app.dispatch(Action::SearchNext);
        assert!(notice_contains(&app, "Press /"));

        // Undo and redo, plus the empty-stack messages.
        app.dispatch(Action::Undo);
        app.dispatch(Action::Redo);
        app.dispatch(Action::Undo);
        assert!(notice_contains(&app, "Undid") || notice_contains(&app, "Nothing"));

        // Navigation, viewport and layout commands.
        for action in [
            Action::Pan(Direction::Left),
            Action::Pan(Direction::Right),
            Action::Pan(Direction::Up),
            Action::Pan(Direction::Down),
            Action::DetailIn,
            Action::DetailOut,
            Action::Center,
            Action::Fit,
            Action::Layout,
            Action::ToggleDescriptionPanel,
        ] {
            app.dispatch(action);
            render(&mut app, 120, 36);
        }
        app.handle_panel_scroll(key(KeyCode::PageDown));
        app.handle_panel_scroll(key(KeyCode::PageUp));
        app.handle_panel_scroll(key(KeyCode::Tab));

        // Theme dialog opens and records the selected theme when confirmed.
        app.dispatch(Action::Theme);
        assert!(matches!(app.mode, Mode::ThemePicker(_)));
        app.mode = Mode::Normal;

        // Move overlay: key navigation and a successful drop.
        app.editor.as_mut().unwrap().selected = alpha;
        app.dispatch(Action::MoveNode);
        let Mode::MoveMove(mut moving) = app.mode else {
            panic!("move mode expected");
        };
        for code in [KeyCode::Left, KeyCode::Up, KeyCode::Down, KeyCode::Right] {
            app.handle_move_key(&mut moving, key(code));
        }
        moving.destination = root;
        app.finish_move(moving);
        assert!(notice_contains(&app, "moved"));
        // Moving a node into its own descendant is rejected.
        app.editor.as_mut().unwrap().selected = alpha;
        app.dispatch(Action::MoveNode);
        let child = app.editor.as_ref().unwrap().map.children(alpha).unwrap()[0];
        app.finish_move(MoveState {
            node: alpha,
            destination: child,
        });
        assert!(app.notice.is_some());
        app.finish_move(MoveState {
            node: alpha,
            destination: alpha,
        });
        app.mode = Mode::Normal;

        // Home-only actions while no map is selected.
        app.editor = None;
        app.screen = Screen::Home;
        let mut broken_map = BrokenMap {
            path: dir.path().join("broken.json"),
            file_id: Some(Uuid::new_v4()),
            error: "bad".into(),
        };
        app.home.entries = vec![MapEntry::Broken(broken_map.clone())];
        app.home.rebuild();
        app.dispatch(Action::Color);
        assert!(notice_contains(&app, "readable"));
        app.dispatch(Action::Duplicate);
        assert!(notice_contains(&app, "readable"));
        app.dispatch(Action::Export);
        assert!(notice_contains(&app, "readable"));
        app.dispatch(Action::RenameMap);
        assert!(notice_contains(&app, "readable"));
        app.dispatch(Action::EditMapDescription);
        assert!(notice_contains(&app, "readable"));
        app.dispatch(Action::Delete);
        app.handle_key(key(KeyCode::Esc));
        app.dispatch(Action::Open);
        assert!(notice_contains(&app, "cannot be read"));
        broken_map.file_id = None;
        app.home.entries = vec![MapEntry::Broken(broken_map)];
        app.home.rebuild();
        app.dispatch(Action::Delete);
        assert!(notice_contains(&app, "no file id") || notice_contains(&app, "Unreadable"));
        app.home.entries.clear();
        app.home.rebuild();
        app.dispatch(Action::Open);
        assert!(notice_contains(&app, "No mind map selected"));

        // Restore a valid map and duplicate it from the home page.
        let mut valid = MindMap::new("Duplicate me");
        app.store.save(&mut valid).unwrap();
        app.refresh_home();
        app.home.select_id(valid.id);
        app.dispatch(Action::Duplicate);
        assert!(notice_contains(&app, "Duplicated"));
        assert!(app.store.count_summaries().unwrap() >= 2);

        // Export dialog from the home page and direct export errors.
        app.dispatch(Action::Export);
        let Mode::Export(mut export) = std::mem::replace(&mut app.mode, Mode::Normal) else {
            panic!("export dialog expected");
        };
        assert!(export.from_home);
        assert!(export.map_id.is_some());
        export.from_home = true;
        export.map_id = None;
        assert!(app.run_export(&mut export).is_err());
        export.map_id = Some(valid.id);
        export.path = TextArea::single_line(
            dir.path()
                .join("home-export.json")
                .to_string_lossy()
                .to_string(),
        );
        export.format = ExportFormat::Json;
        assert!(app.run_export(&mut export).is_ok());
        assert!(dir.path().join("home-export.json").exists());
        app.mode = Mode::Normal;
        app.editor = None;
        export.from_home = false;
        assert!(app.run_export(&mut export).is_err());
        app.editor = Some(EditorState::new(
            MindMap::new("Standalone"),
            &app.config,
            None,
        ));
        app.dispatch(Action::ContextMenu);
        assert!(matches!(app.mode, Mode::ContextMenu(_)));
        app.mode = Mode::Normal;
        app.sync_editor_layout();
    }

    #[test]
    fn prompt_dialog_key_paths_and_text_editing() {
        let (mut app, dir, _root, alpha, _auth) = rich_app();
        // Titles and hints exist for every prompt kind.
        for kind in [
            PromptKind::NewMap,
            PromptKind::RenameMap,
            PromptKind::MapDescription,
            PromptKind::NodeTitle(alpha),
            PromptKind::HomeSearch,
            PromptKind::EditorSearch,
            PromptKind::ImportPath,
            PromptKind::ExpandDepth,
        ] {
            let prompt = PromptState::single(kind, "text", kind == PromptKind::MapDescription);
            assert!(!prompt.title().is_empty());
            assert!(!prompt.hint().is_empty());
            assert_eq!(prompt.multiline(), kind == PromptKind::MapDescription);
        }

        // Home search edits the live filter and cancel restores it.
        app.screen = Screen::Home;
        app.home.query = "old".into();
        app.dispatch(Action::Search);
        let Mode::Prompt(mut prompt) = std::mem::replace(&mut app.mode, Mode::Normal) else {
            panic!("search prompt");
        };
        assert!(prompt.input.has_selection());
        prompt.input.set_text("Themed");
        app.home.query = "Themed".into();
        app.home.rebuild();
        assert!(!app.handle_prompt_key(&mut prompt, key(KeyCode::Esc)));
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(app.home.query, "old");
        app.home.query.clear();
        app.home.rebuild();

        // Typing filters the home list as the user types, Enter keeps it.
        app.dispatch(Action::Search);
        let Mode::Prompt(mut prompt) = std::mem::replace(&mut app.mode, Mode::Normal) else {
            panic!("search prompt");
        };
        prompt.input.set_text("Rich");
        prompt.original_query = "old".into();
        assert!(!app.handle_prompt_key(&mut prompt, key(KeyCode::Enter)));
        assert_eq!(app.home.query, "Rich");
        app.mode = Mode::Normal;

        // Rename and describe errors when nothing is selected.
        app.home.entries.clear();
        app.home.rebuild();
        let rename = PromptState::single(PromptKind::RenameMap, "New", false);
        assert!(app.submit_prompt(&rename).is_err());
        let describe = PromptState::single(PromptKind::MapDescription, "Notes", true);
        assert!(app.submit_prompt(&describe).is_err());
        assert!(app.import_path("").is_err());

        // Import a real file through the prompt path.
        let document = dir.path().join("import.md");
        std::fs::write(&document, "# Imported title\n\n- Child\n").unwrap();
        let import = PromptState::single(
            PromptKind::ImportPath,
            document.to_string_lossy().to_string(),
            false,
        );
        assert!(app.submit_prompt(&import).unwrap());
        assert!(app.screen == Screen::Editor);
        assert!(notice_contains(&app, "Imported"));
        let imported_id = app.editor.as_ref().unwrap().map.id;

        // Node-title errors: missing node and no editor.
        let missing = PromptState::single(PromptKind::NodeTitle(Uuid::new_v4()), "x", false);
        assert!(app.submit_prompt(&missing).is_err());
        let selected = app.editor.as_ref().unwrap().selected;
        let unchanged = PromptState::single(
            PromptKind::NodeTitle(selected),
            app.editor
                .as_ref()
                .unwrap()
                .map
                .get(selected)
                .unwrap()
                .title
                .clone(),
            false,
        );
        assert!(app.submit_prompt(&unchanged).unwrap());
        app.editor = None;
        let no_editor = PromptState::single(PromptKind::NodeTitle(Uuid::new_v4()), "x", false);
        assert!(app.submit_prompt(&no_editor).is_err());
        assert!(app.open_map_id(imported_id));

        // Expand-depth handles valid, zero, invalid and no-editor cases.
        for depth in ["0", "999"] {
            let prompt = PromptState::single(PromptKind::ExpandDepth, depth, false);
            assert!(app.submit_prompt(&prompt).unwrap());
        }
        let invalid = PromptState::single(PromptKind::ExpandDepth, "x", false);
        assert!(app.submit_prompt(&invalid).is_err());
        app.editor = None;
        let no_editor = PromptState::single(PromptKind::ExpandDepth, "1", false);
        assert!(app.submit_prompt(&no_editor).is_err());
        let search = PromptState::single(PromptKind::EditorSearch, "query", false);
        assert!(app.submit_prompt(&search).is_err());
        app.open_map_id(imported_id);

        // Text editing keys are routed through the prompt editor.
        let mut prompt = PromptState::single(PromptKind::NodeTitle(selected), "hello world", false);
        let keys = [
            (KeyCode::Char('a'), KeyModifiers::CONTROL),
            (KeyCode::Char('c'), KeyModifiers::CONTROL),
            (KeyCode::Char('x'), KeyModifiers::CONTROL),
            (KeyCode::Char('v'), KeyModifiers::CONTROL),
            (KeyCode::Char('u'), KeyModifiers::CONTROL),
            (KeyCode::Char('z'), KeyModifiers::NONE),
            (KeyCode::Backspace, KeyModifiers::NONE),
            (KeyCode::Backspace, KeyModifiers::CONTROL),
            (KeyCode::Delete, KeyModifiers::NONE),
            (KeyCode::Delete, KeyModifiers::ALT),
            (KeyCode::Left, KeyModifiers::SHIFT),
            (KeyCode::Right, KeyModifiers::SHIFT),
            (KeyCode::Home, KeyModifiers::NONE),
            (KeyCode::End, KeyModifiers::CONTROL),
        ];
        for (code, modifiers) in keys {
            assert!(app.handle_prompt_key(&mut prompt, KeyEvent::new(code, modifiers)));
        }
        let mut multiline = PromptState::single(PromptKind::MapDescription, "one two", true);
        for code in [
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::PageDown,
            KeyCode::PageUp,
            KeyCode::Up,
            KeyCode::Down,
        ] {
            app.handle_prompt_key(&mut multiline, key(code));
        }
        app.handle_prompt_key(
            &mut multiline,
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        );
        assert!(multiline.input.text.contains('\n') || multiline.input.text.contains('\t'));

        // New map errors (empty, duplicate).
        let empty = PromptState::single(PromptKind::NewMap, " ", false);
        assert!(app.submit_prompt(&empty).is_err());
        app.screen = Screen::Home;
        app.refresh_home();
        let existing = app
            .home
            .selected_summary()
            .map(|summary| summary.name.clone())
            .unwrap_or_default();
        if !existing.is_empty() {
            let duplicate = PromptState::single(PromptKind::NewMap, existing, false);
            assert!(app.submit_prompt(&duplicate).is_err());
        }

        // Description save with empty text removes notes, then no-op saves.
        app.screen = Screen::Editor;
        let id = app.editor.as_ref().unwrap().selected;
        let mut description = DescriptionState {
            id,
            title: "Node".into(),
            input: TextArea::new("", true),
            preview: false,
            discard_armed: false,
            original: String::new(),
        };
        app.save_description(&description);
        assert!(notice_contains(&app, "unchanged") || notice_contains(&app, "Notes"));
        description.input.set_text("some notes");
        description.original = "some notes".into();
        app.save_description(&description);
        assert!(notice_contains(&app, "saved") || notice_contains(&app, "updated"));
        app.save_description(&description);
        assert!(notice_contains(&app, "unchanged"));
        description.input.set_text("new notes");
        app.save_description(&description);
        assert!(notice_contains(&app, "Notes saved"));
        description.input.set_text("changed");
        description.original = "new notes".into();
        assert!(app.handle_description_key(&mut description, key(KeyCode::Tab)));
        assert!(description.preview);
        assert!(app.handle_description_key(
            &mut description,
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL)
        ));
        assert!(!description.preview);
        assert!(app.handle_description_key(&mut description, key(KeyCode::Esc)));
        assert!(description.discard_armed);
        assert!(!app.handle_description_key(&mut description, key(KeyCode::Esc)));
        app.mode = Mode::Normal;
    }

    #[test]
    fn confirm_color_export_settings_and_help_dialogs_cover_all_branches() {
        let (mut app, dir, root, alpha, _auth) = rich_app();

        // Delete a node after confirming.
        app.editor.as_mut().unwrap().selected = alpha;
        app.dispatch(Action::Delete);
        assert!(matches!(app.mode, Mode::Confirm(_)));
        app.handle_key(key(KeyCode::Char('y')));
        assert!(!app.editor.as_ref().unwrap().map.contains(alpha));
        app.dispatch(Action::Undo);

        // Delete an entire map from the home page.
        app.dispatch(Action::Home);
        app.refresh_home();
        let map_id = app.home.selected_summary().unwrap().id;
        app.dispatch(Action::Delete);
        app.handle_key(key(KeyCode::Char('n')));
        assert!(matches!(app.mode, Mode::Normal));
        app.dispatch(Action::Delete);
        app.handle_key(key(KeyCode::Char('y')));
        assert!(!app
            .store
            .valid_summaries()
            .unwrap()
            .iter()
            .any(|s| s.id == map_id));

        // Recreate a map with a node for the colour-picker coverage below.
        let mut color_map = MindMap::new("Colour map");
        let color_target = color_map
            .add_child_direct(color_map.root_id, "Colourized")
            .unwrap();
        let color_map_id = color_map.id;
        app.store.save(&mut color_map).unwrap();
        app.refresh_home();
        assert!(app.open_map_id(color_map_id));

        // Colour picker keyboard navigation in every focus mode.
        let mut color = ColorPickerState::new(
            ColorTarget::Node(color_target),
            ColorSlot::Foreground,
            false,
            &app.theme,
        );
        for code in [
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Enter,
        ] {
            app.handle_color_key(&mut color, key(code));
        }
        color.focus = ColorFocus::Custom;
        color.custom = TextArea::single_line("#112233");
        assert!(app.apply_color(&color));
        color.custom = TextArea::single_line("nope");
        assert!(!app.apply_color(&color));
        color.branch = true;
        color.custom = TextArea::single_line("blue");
        assert!(app.apply_color(&color));
        // Map colour picker accepts and persists a value.
        let summary_id = Some(color_map_id);
        app.mode = Mode::Normal;
        if let Some(map_id) = summary_id {
            let mut map_color = ColorPickerState::new(
                ColorTarget::Map(map_id),
                ColorSlot::Foreground,
                false,
                &app.theme,
            );
            map_color.index = ColorPickerState::DEFAULT_INDEX;
            assert!(app.apply_color(&map_color));
            map_color.index = map_color.first_named();
            assert!(app.apply_color(&map_color));
            map_color.focus = ColorFocus::Custom;
            map_color.custom = TextArea::single_line("red");
            assert!(app.apply_color(&map_color));
        }
        let custom_index = color.custom_index();
        app.handle_color_mouse_row(&mut color, custom_index);
        app.handle_color_mouse_row(&mut color, 0);

        // Export dialog: cycle every field, edit path, then overwrite flow.
        let output = dir.path().join("overwrite.svg");
        std::fs::write(&output, "existing").unwrap();
        app.dispatch(Action::Export);
        let Mode::Export(mut export) = std::mem::replace(&mut app.mode, Mode::Normal) else {
            panic!("export dialog");
        };
        export.path =
            TextArea::single_line(dir.path().join("test.svg").to_string_lossy().to_string());
        for field in ExportField::ALL {
            export.field = field;
            for code in [
                KeyCode::Left,
                KeyCode::Right,
                KeyCode::Enter,
                KeyCode::Char(' '),
            ] {
                app.handle_export_key(&mut export, key(code));
            }
        }
        export.field = ExportField::Path;
        app.handle_export_key(&mut export, key(KeyCode::Char('x')));
        export.path = TextArea::single_line(output.to_string_lossy().to_string());
        export.format = ExportFormat::Svg;
        export.field = ExportField::Export;
        assert!(!app.handle_export_key(&mut export, key(KeyCode::Enter)));
        assert!(matches!(app.mode, Mode::Confirm(_)));
        app.handle_key(key(KeyCode::Char('n')));
        assert!(matches!(app.mode, Mode::Export(_)));
        // Retry and confirm the overwrite.
        let Mode::Export(export) = std::mem::replace(&mut app.mode, Mode::Normal) else {
            panic!("export dialog restored");
        };
        app.pending_export = Some(export);
        app.mode = Mode::Confirm(ConfirmState {
            kind: ConfirmKind::OverwriteExport,
            yes: true,
            message: "Overwrite?".into(),
        });
        app.handle_key(key(KeyCode::Enter));
        assert!(notice_contains(&app, "Exported") || notice_contains(&app, "failed"));
        assert!(std::fs::read_to_string(&output).unwrap().contains("<svg"));
        app.mode = Mode::Normal;

        // Invalid export destination keeps the dialog open with an error.
        app.dispatch(Action::Export);
        let Mode::Export(mut export) = std::mem::replace(&mut app.mode, Mode::Normal) else {
            panic!("export dialog");
        };
        export.path = TextArea::single_line("/proc/definitely/not/writable.svg");
        export.field = ExportField::Export;
        app.mode = Mode::Export(export);
        app.handle_key(key(KeyCode::Enter));
        assert!(matches!(app.mode, Mode::Export(_)));
        if let Mode::Export(state) = &app.mode {
            assert!(state.error.is_some());
        }
        app.mode = Mode::Normal;

        // Settings: every field, invalid save path, then a valid save.
        let mut settings = SettingsState {
            config: Config::default(),
            field: SettingField::Theme,
            error: None,
        };
        for field in SettingField::ALL {
            settings.field = field;
            app.handle_settings_key(&mut settings, key(KeyCode::Right));
            app.handle_settings_key(&mut settings, key(KeyCode::Left));
            app.handle_settings_key(&mut settings, key(KeyCode::Enter));
            app.handle_settings_key(&mut settings, key(KeyCode::Tab));
            app.handle_settings_key(&mut settings, key(KeyCode::BackTab));
        }
        let original_config = app.paths.config_file.clone();
        app.paths.config_file = dir.path().join("blocked/config.toml");
        std::fs::create_dir_all(dir.path().join("blocked/config.toml")).unwrap();
        settings.field = SettingField::Save;
        assert!(app.handle_settings_key(&mut settings, key(KeyCode::Enter)));
        assert!(settings.error.is_some());
        app.paths.config_file = original_config;
        settings.field = SettingField::Save;
        assert!(!app.handle_settings_key(&mut settings, key(KeyCode::Enter)));
        assert!(app.paths.config_file.exists());
        settings.field = SettingField::Cancel;
        assert!(!app.handle_settings_key(&mut settings, key(KeyCode::Enter)));

        // Theme picker with out-of-range and custom entries.
        let mut picker = ThemePickerState {
            names: Vec::new(),
            index: 3,
        };
        assert!(picker.current_name().is_none());
        app.handle_theme_key(&mut picker, key(KeyCode::Down));
        app.handle_theme_key(&mut picker, key(KeyCode::Up));
        picker.names = Theme::all_names()
            .iter()
            .map(|name| name.to_string())
            .collect();
        assert_eq!(picker.current_name(), Some("catppuccin"));
        app.handle_theme_key(&mut picker, key(KeyCode::Enter));
        assert!(notice_contains(&app, "Theme"));

        // Help search, focus switch, scrolling and closing.
        let mut help = HelpState::new();
        assert!(matches!(HelpState::default(), HelpState { .. }));
        app.handle_help_key(&mut help, key(KeyCode::Char('/')));
        help.focus = HelpFocus::Search;
        app.handle_help_key(&mut help, key(KeyCode::Char('m')));
        app.handle_help_key(&mut help, key(KeyCode::Enter));
        assert_eq!(help.focus, HelpFocus::List);
        for code in [
            KeyCode::Down,
            KeyCode::Up,
            KeyCode::PageDown,
            KeyCode::PageUp,
            KeyCode::Char('/'),
            KeyCode::Esc,
        ] {
            app.handle_help_key(&mut help, key(code));
        }
        assert!(help.query.text.contains('m'));

        // Context menu navigation skips disabled items and executes enabled ones.
        app.screen = Screen::Editor;
        let mut menu = ContextMenuState {
            target: ContextTarget::Node(root),
            items: vec![
                ContextItem {
                    action: Action::Help,
                    label: "Disabled".into(),
                    hint: String::new(),
                    enabled: false,
                },
                ContextItem {
                    action: Action::Help,
                    label: "Enabled".into(),
                    hint: String::new(),
                    enabled: true,
                },
            ],
            selected: 0,
            position: (2, 2),
            size: (10, 3),
        };
        app.context_move(&mut menu, 1);
        assert_eq!(menu.selected, 1);
        app.context_move(&mut menu, 1);
        assert_eq!(menu.selected, 1);
        app.handle_context_key(&mut menu, key(KeyCode::Enter));
        assert!(matches!(app.mode, Mode::Help(_)));
        app.mode = Mode::ContextMenu(menu);
        app.handle_key(key(KeyCode::Char('q')));
        assert!(matches!(app.mode, Mode::Normal));
    }
}
