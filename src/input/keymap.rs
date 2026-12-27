//! Keyboard actions, shortcut parsing and context-aware keymaps.

use crate::config::{Config, KeyBindingSpec};
use crate::layout::Direction;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::collections::HashMap;
use std::fmt;

/// High-level commands shared by keyboard, mouse and the context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    // Global
    Help,
    Save,
    QuitApp,
    ContextMenu,
    Escape,
    // Navigation / home
    Up,
    Down,
    Left,
    Right,
    Open,
    NewMap,
    RenameMap,
    EditMapDescription,
    Delete,
    Duplicate,
    Search,
    SearchNext,
    SearchPrevious,
    Sort,
    Import,
    Export,
    // Editor
    AddChild,
    AddSibling,
    EditTitle,
    EditDescription,
    ToggleDescriptionPanel,
    Copy,
    Cut,
    Paste,
    MoveNode,
    ReorderUp,
    ReorderDown,
    Color,
    ToggleMark,
    BranchColor,
    ToggleFold,
    FoldSubtree,
    UnfoldSubtree,
    FoldAll,
    UnfoldAll,
    ExpandDepthPrompt,
    Pan(Direction),
    DetailIn,
    DetailOut,
    Root,
    Center,
    Undo,
    Redo,
    Theme,
    Settings,
    Layout,
    Fit,
    Home,
}

impl Action {
    /// Stable action identifier used in the configuration file.
    pub fn name(self) -> &'static str {
        match self {
            Action::Help => "help",
            Action::Save => "save",
            Action::QuitApp => "quit",
            Action::ContextMenu => "context_menu",
            Action::Escape => "escape",
            Action::Up => "up",
            Action::Down => "down",
            Action::Left => "left",
            Action::Right => "right",
            Action::Open => "open",
            Action::NewMap => "new_map",
            Action::RenameMap => "rename_map",
            Action::EditMapDescription => "edit_map_description",
            Action::Delete => "delete",
            Action::Duplicate => "duplicate",
            Action::Search => "search",
            Action::SearchNext => "search_next",
            Action::SearchPrevious => "search_previous",
            Action::Sort => "sort",
            Action::Import => "import",
            Action::Export => "export",
            Action::AddChild => "add_child",
            Action::AddSibling => "add_sibling",
            Action::EditTitle => "edit_title",
            Action::EditDescription => "edit_description",
            Action::ToggleDescriptionPanel => "toggle_description_panel",
            Action::Copy => "copy",
            Action::Cut => "cut",
            Action::Paste => "paste",
            Action::MoveNode => "move",
            Action::ReorderUp => "reorder_up",
            Action::ReorderDown => "reorder_down",
            Action::Color => "color",
            Action::ToggleMark => "toggle_mark",
            Action::BranchColor => "branch_color",
            Action::ToggleFold => "toggle_fold",
            Action::FoldSubtree => "fold_subtree",
            Action::UnfoldSubtree => "unfold_subtree",
            Action::FoldAll => "fold_all",
            Action::UnfoldAll => "unfold_all",
            Action::ExpandDepthPrompt => "expand_depth",
            Action::Pan(Direction::Up) => "pan_up",
            Action::Pan(Direction::Down) => "pan_down",
            Action::Pan(Direction::Left) => "pan_left",
            Action::Pan(Direction::Right) => "pan_right",
            Action::DetailIn => "detail_in",
            Action::DetailOut => "detail_out",
            Action::Root => "root",
            Action::Center => "center",
            Action::Undo => "undo",
            Action::Redo => "redo",
            Action::Theme => "theme",
            Action::Settings => "settings",
            Action::Layout => "layout",
            Action::Fit => "fit",
            Action::Home => "home",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Action::Help => "Open searchable help",
            Action::Save => "Save the current mind map",
            Action::QuitApp => "Quit tmind",
            Action::ContextMenu => "Open the context menu",
            Action::Escape => "Cancel the current operation",
            Action::Up => "Select previous / move up",
            Action::Down => "Select next / move down",
            Action::Left => "Move left",
            Action::Right => "Move right",
            Action::Open => "Open the selected mind map",
            Action::NewMap => "Create a new mind map",
            Action::RenameMap => "Rename the selected map",
            Action::EditMapDescription => "Edit the map description",
            Action::Delete => "Delete the selected node or map",
            Action::Duplicate => "Duplicate the selected map or node",
            Action::Search => "Search maps or nodes",
            Action::SearchNext => "Jump to the next search match",
            Action::SearchPrevious => "Jump to the previous search match",
            Action::Sort => "Cycle map sorting",
            Action::Import => "Import a mind map",
            Action::Export => "Open the export dialog",
            Action::AddChild => "Add a child node",
            Action::AddSibling => "Add a sibling node",
            Action::EditTitle => "Edit the node title",
            Action::EditDescription => "Edit the node notes",
            Action::ToggleDescriptionPanel => "Show or hide the notes panel",
            Action::Copy => "Copy the selected subtree",
            Action::Cut => "Cut the selected subtree",
            Action::Paste => "Paste a subtree",
            Action::MoveNode => "Move the selected node",
            Action::ReorderUp => "Reorder node upward",
            Action::ReorderDown => "Reorder node downward",
            Action::ToggleMark => "Mark or unmark the focused node",
            Action::Color => "Color marked nodes or the focused node",
            Action::BranchColor => "Recolor the whole branch",
            Action::ToggleFold => "Fold or unfold the branch",
            Action::FoldSubtree => "Fold this branch recursively",
            Action::UnfoldSubtree => "Unfold this branch recursively",
            Action::FoldAll => "Fold every branch",
            Action::UnfoldAll => "Unfold every branch",
            Action::ExpandDepthPrompt => "Expand branches to a depth",
            Action::Pan(_) => "Pan the canvas",
            Action::DetailIn => "Zoom in on the focused node",
            Action::DetailOut => "Zoom out from the focused node",
            Action::Root => "Select and center the root",
            Action::Center => "Center on the selected node",
            Action::Undo => "Undo",
            Action::Redo => "Redo",
            Action::Theme => "Choose a color theme",
            Action::Settings => "Open settings",
            Action::Layout => "Cycle the spatial layout",
            Action::Fit => "Fit the map to the canvas",
            Action::Home => "Return to the home page",
        }
    }
}

/// Which screen a shortcut belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyContext {
    Home,
    Editor,
}

/// One parsed key combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}

impl KeyCombo {
    pub fn from_event(event: KeyEvent) -> Option<Self> {
        if event.kind == KeyEventKind::Release {
            return None;
        }
        if matches!(
            event.code,
            KeyCode::Modifier(_)
                | KeyCode::Null
                | KeyCode::CapsLock
                | KeyCode::ScrollLock
                | KeyCode::NumLock
        ) {
            return None;
        }
        let mut modifiers = event.modifiers;
        infer_letter_shift(event.code, &mut modifiers);
        Some(Self::canonical(event.code, modifiers))
    }

    fn canonical(mut code: KeyCode, mut modifiers: KeyModifiers) -> Self {
        let allowed = KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT;
        modifiers &= allowed;
        if let KeyCode::Char(ch) = &mut code {
            if ch.is_ascii_alphabetic() {
                *ch = ch.to_ascii_lowercase();
            } else {
                // Symbols such as '?' already encode Shift.
                modifiers.remove(KeyModifiers::SHIFT);
            }
        }
        Self { code, modifiers }
    }

    /// Parse a key spec such as `Ctrl+S`, `Shift+Up`, `F2` or `Space`.
    pub fn parse(spec: &str) -> Result<Self, String> {
        let token = spec.trim();
        if token.is_empty() {
            return Err("empty key name".into());
        }
        let mut modifiers = KeyModifiers::NONE;
        let mut rest = token;
        loop {
            if let Some(next) = strip_modifier(rest, "Ctrl", &mut modifiers)? {
                rest = next;
            } else if let Some(next) = strip_modifier(rest, "Alt", &mut modifiers)? {
                rest = next;
            } else if let Some(next) = strip_modifier(rest, "Shift", &mut modifiers)? {
                rest = next;
            } else if let Some(next) = strip_modifier(rest, "Meta", &mut modifiers)? {
                rest = next;
            } else {
                break;
            }
        }
        let code = parse_code(rest)?;
        infer_letter_shift(code, &mut modifiers);
        Ok(Self::canonical(code, modifiers))
    }

    pub fn label(self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.contains(KeyModifiers::CONTROL) {
            parts.push("Ctrl".to_string());
        }
        if self.modifiers.contains(KeyModifiers::ALT) {
            parts.push("Alt".to_string());
        }
        if self.modifiers.contains(KeyModifiers::SHIFT) {
            parts.push("Shift".to_string());
        }
        let key = match self.code {
            KeyCode::Enter => "Enter".to_string(),
            KeyCode::Tab => "Tab".to_string(),
            KeyCode::BackTab => "Shift+Tab".to_string(),
            KeyCode::Backspace => "Backspace".to_string(),
            KeyCode::Delete => "Delete".to_string(),
            KeyCode::Insert => "Insert".to_string(),
            KeyCode::Esc => "Esc".to_string(),
            KeyCode::Up => "↑".to_string(),
            KeyCode::Down => "↓".to_string(),
            KeyCode::Left => "←".to_string(),
            KeyCode::Right => "→".to_string(),
            KeyCode::Home => "Home".to_string(),
            KeyCode::End => "End".to_string(),
            KeyCode::PageUp => "PgUp".to_string(),
            KeyCode::PageDown => "PgDn".to_string(),
            KeyCode::Char(' ') => "Space".to_string(),
            KeyCode::Char(ch) => {
                if self.modifiers.contains(KeyModifiers::SHIFT) && ch.is_ascii_alphabetic() {
                    ch.to_ascii_uppercase().to_string()
                } else {
                    ch.to_string()
                }
            }
            KeyCode::F(n) => format!("F{n}"),
            other => format!("{other:?}"),
        };
        if key == "Shift+Tab" {
            return key;
        }
        parts.push(key);
        parts.join("+")
    }
}

fn infer_letter_shift(code: KeyCode, modifiers: &mut KeyModifiers) {
    if let KeyCode::Char(ch) = code {
        if ch.is_ascii_uppercase()
            && !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            *modifiers |= KeyModifiers::SHIFT;
        }
    }
}

fn strip_modifier<'a>(
    text: &'a str,
    name: &str,
    modifiers: &mut KeyModifiers,
) -> Result<Option<&'a str>, String> {
    let Some(rest) = text.strip_prefix(name) else {
        return Ok(None);
    };
    let Some(rest) = rest.strip_prefix('+') else {
        return Ok(None);
    };
    let flag = match name {
        "Ctrl" => KeyModifiers::CONTROL,
        "Alt" => KeyModifiers::ALT,
        "Shift" => KeyModifiers::SHIFT,
        "Meta" => KeyModifiers::META,
        _ => return Ok(None),
    };
    *modifiers |= flag;
    Ok(Some(rest))
}

fn parse_code(token: &str) -> Result<KeyCode, String> {
    let lower = token.to_ascii_lowercase();
    let code = match lower.as_str() {
        "esc" | "escape" => KeyCode::Esc,
        "enter" | "return" | "⏎" => KeyCode::Enter,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "backspace" | "bs" => KeyCode::Backspace,
        "delete" | "del" => KeyCode::Delete,
        "insert" | "ins" => KeyCode::Insert,
        "space" => KeyCode::Char(' '),
        "up" | "↑" => KeyCode::Up,
        "down" | "↓" => KeyCode::Down,
        "left" | "←" => KeyCode::Left,
        "right" | "→" => KeyCode::Right,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" | "pgup" => KeyCode::PageUp,
        "pagedown" | "pgdn" => KeyCode::PageDown,
        "plus" => KeyCode::Char('+'),
        "minus" => KeyCode::Char('-'),
        "slash" => KeyCode::Char('/'),
        "question" => KeyCode::Char('?'),
        "comma" => KeyCode::Char(','),
        _ => {
            if let Some(number) = lower.strip_prefix('f') {
                if let Ok(n) = number.parse::<u8>() {
                    if (1..=24).contains(&n) {
                        return Ok(KeyCode::F(n));
                    }
                }
            }
            let mut chars = token.chars();
            if let (Some(ch), None) = (chars.next(), chars.next()) {
                KeyCode::Char(ch)
            } else {
                return Err(format!("unknown key '{token}'"));
            }
        }
    };
    Ok(code)
}

impl fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label())
    }
}

/// One action with one or more key sequences.
#[derive(Debug, Clone)]
pub struct Binding {
    pub action: Action,
    pub sequence: Vec<KeyCombo>,
    pub label: String,
}

impl Binding {
    pub fn display(&self) -> String {
        self.sequence
            .iter()
            .map(|combo| combo.label())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Result of looking up a potentially incomplete key sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    Complete(Action),
    Prefix,
    None,
}

/// An immutable shortcut table for one screen.
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    pub bindings: Vec<Binding>,
}

impl Keymap {
    pub fn lookup(&self, sequence: &[KeyCombo]) -> Lookup {
        if sequence.is_empty() {
            return Lookup::None;
        }
        let mut prefix = false;
        for binding in &self.bindings {
            if binding.sequence.as_slice() == sequence {
                return Lookup::Complete(binding.action);
            }
            if binding.sequence.len() > sequence.len() && binding.sequence.starts_with(sequence) {
                prefix = true;
            }
        }
        if prefix {
            Lookup::Prefix
        } else {
            Lookup::None
        }
    }

    pub fn binding_for(&self, action: Action) -> Option<&Binding> {
        self.bindings
            .iter()
            .find(|binding| binding.action == action)
    }

    pub fn label_for(&self, action: Action) -> String {
        self.binding_for(action)
            .map(Binding::display)
            .unwrap_or_default()
    }

    fn add(&mut self, action: Action, specs: &[&str], errors: &mut Vec<String>) {
        for spec in specs {
            let sequence = match parse_sequence(spec) {
                Ok(sequence) => sequence,
                Err(err) => {
                    errors.push(format!(
                        "invalid shortcut '{spec}' for {}: {err}",
                        action.name()
                    ));
                    continue;
                }
            };
            let label = format!("{action:?}");
            self.bindings.push(Binding {
                action,
                sequence,
                label,
            });
        }
    }
}

pub fn parse_sequence(spec: &str) -> Result<Vec<KeyCombo>, String> {
    let parts: Vec<&str> = spec.split_whitespace().collect();
    if parts.is_empty() {
        return Err("empty shortcut".into());
    }
    parts.iter().map(|part| KeyCombo::parse(part)).collect()
}

/// Shortcut tables for both screens.
#[derive(Debug, Clone, Default)]
pub struct Keymaps {
    pub home: Keymap,
    pub editor: Keymap,
    pub warnings: Vec<String>,
}

struct DefaultBinding {
    action: Action,
    scope: Scope,
    specs: &'static [&'static str],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Global,
    Home,
    Editor,
}

const DEFAULT_BINDINGS: &[DefaultBinding] = &[
    DefaultBinding {
        action: Action::Help,
        scope: Scope::Global,
        specs: &["?", "F1"],
    },
    DefaultBinding {
        action: Action::Save,
        scope: Scope::Global,
        specs: &["Ctrl+S"],
    },
    DefaultBinding {
        action: Action::QuitApp,
        scope: Scope::Global,
        specs: &["Ctrl+Q"],
    },
    DefaultBinding {
        action: Action::ContextMenu,
        scope: Scope::Global,
        specs: &["Shift+F10"],
    },
    // Home
    DefaultBinding {
        action: Action::Up,
        scope: Scope::Home,
        specs: &["Up", "k"],
    },
    DefaultBinding {
        action: Action::Down,
        scope: Scope::Home,
        specs: &["Down", "j"],
    },
    DefaultBinding {
        action: Action::Open,
        scope: Scope::Home,
        specs: &["Enter"],
    },
    DefaultBinding {
        action: Action::NewMap,
        scope: Scope::Home,
        specs: &["n"],
    },
    DefaultBinding {
        action: Action::RenameMap,
        scope: Scope::Home,
        specs: &["r"],
    },
    DefaultBinding {
        action: Action::EditMapDescription,
        scope: Scope::Home,
        specs: &["e"],
    },
    DefaultBinding {
        action: Action::Delete,
        scope: Scope::Home,
        specs: &["d"],
    },
    DefaultBinding {
        action: Action::Duplicate,
        scope: Scope::Home,
        specs: &["y"],
    },
    DefaultBinding {
        action: Action::Search,
        scope: Scope::Home,
        specs: &["/"],
    },
    DefaultBinding {
        action: Action::Sort,
        scope: Scope::Home,
        specs: &["s"],
    },
    DefaultBinding {
        action: Action::Import,
        scope: Scope::Home,
        specs: &["i"],
    },
    DefaultBinding {
        action: Action::Export,
        scope: Scope::Home,
        specs: &["x"],
    },
    DefaultBinding {
        action: Action::QuitApp,
        scope: Scope::Home,
        specs: &["q"],
    },
    // Editor
    DefaultBinding {
        action: Action::Up,
        scope: Scope::Editor,
        specs: &["Up", "k"],
    },
    DefaultBinding {
        action: Action::Down,
        scope: Scope::Editor,
        specs: &["Down", "j"],
    },
    DefaultBinding {
        action: Action::Left,
        scope: Scope::Editor,
        specs: &["Left", "h"],
    },
    DefaultBinding {
        action: Action::Right,
        scope: Scope::Editor,
        specs: &["Right", "l"],
    },
    DefaultBinding {
        action: Action::AddChild,
        scope: Scope::Editor,
        specs: &["Tab"],
    },
    DefaultBinding {
        action: Action::AddSibling,
        scope: Scope::Editor,
        specs: &["Enter"],
    },
    DefaultBinding {
        action: Action::EditTitle,
        scope: Scope::Editor,
        specs: &["e", "F2"],
    },
    DefaultBinding {
        action: Action::EditDescription,
        scope: Scope::Editor,
        specs: &["n"],
    },
    DefaultBinding {
        action: Action::ToggleDescriptionPanel,
        scope: Scope::Editor,
        specs: &["Shift+N"],
    },
    DefaultBinding {
        action: Action::Delete,
        scope: Scope::Editor,
        specs: &["d"],
    },
    DefaultBinding {
        action: Action::Copy,
        scope: Scope::Editor,
        specs: &["y"],
    },
    DefaultBinding {
        action: Action::Cut,
        scope: Scope::Editor,
        specs: &["x"],
    },
    DefaultBinding {
        action: Action::Paste,
        scope: Scope::Editor,
        specs: &["p"],
    },
    DefaultBinding {
        action: Action::MoveNode,
        scope: Scope::Editor,
        specs: &["m"],
    },
    DefaultBinding {
        action: Action::ReorderUp,
        scope: Scope::Editor,
        specs: &["Shift+Up"],
    },
    DefaultBinding {
        action: Action::ReorderDown,
        scope: Scope::Editor,
        specs: &["Shift+Down"],
    },
    DefaultBinding {
        action: Action::Color,
        scope: Scope::Editor,
        specs: &["c"],
    },
    DefaultBinding {
        action: Action::ToggleMark,
        scope: Scope::Editor,
        specs: &["v"],
    },
    DefaultBinding {
        action: Action::BranchColor,
        scope: Scope::Editor,
        specs: &["Shift+C"],
    },
    DefaultBinding {
        action: Action::ToggleFold,
        scope: Scope::Editor,
        specs: &["Space"],
    },
    DefaultBinding {
        action: Action::FoldSubtree,
        scope: Scope::Editor,
        specs: &["z c"],
    },
    DefaultBinding {
        action: Action::UnfoldSubtree,
        scope: Scope::Editor,
        specs: &["z o"],
    },
    DefaultBinding {
        action: Action::FoldAll,
        scope: Scope::Editor,
        specs: &["z M"],
    },
    DefaultBinding {
        action: Action::UnfoldAll,
        scope: Scope::Editor,
        specs: &["z R"],
    },
    DefaultBinding {
        action: Action::ExpandDepthPrompt,
        scope: Scope::Editor,
        specs: &["z d"],
    },
    DefaultBinding {
        action: Action::Pan(Direction::Up),
        scope: Scope::Editor,
        specs: &["Alt+Up"],
    },
    DefaultBinding {
        action: Action::Pan(Direction::Down),
        scope: Scope::Editor,
        specs: &["Alt+Down"],
    },
    DefaultBinding {
        action: Action::Pan(Direction::Left),
        scope: Scope::Editor,
        specs: &["Alt+Left"],
    },
    DefaultBinding {
        action: Action::Pan(Direction::Right),
        scope: Scope::Editor,
        specs: &["Alt+Right"],
    },
    DefaultBinding {
        action: Action::DetailIn,
        scope: Scope::Editor,
        specs: &["+", "="],
    },
    DefaultBinding {
        action: Action::DetailOut,
        scope: Scope::Editor,
        specs: &["-"],
    },
    DefaultBinding {
        action: Action::Root,
        scope: Scope::Editor,
        specs: &["0"],
    },
    DefaultBinding {
        action: Action::Center,
        scope: Scope::Editor,
        specs: &["f"],
    },
    DefaultBinding {
        action: Action::Search,
        scope: Scope::Editor,
        specs: &["/"],
    },
    DefaultBinding {
        action: Action::SearchNext,
        scope: Scope::Editor,
        specs: &["F3"],
    },
    DefaultBinding {
        action: Action::SearchPrevious,
        scope: Scope::Editor,
        specs: &["Shift+F3"],
    },
    DefaultBinding {
        action: Action::Undo,
        scope: Scope::Editor,
        specs: &["u", "Ctrl+Z"],
    },
    DefaultBinding {
        action: Action::Redo,
        scope: Scope::Editor,
        specs: &["Ctrl+R", "Ctrl+Shift+Z"],
    },
    DefaultBinding {
        action: Action::Theme,
        scope: Scope::Editor,
        specs: &["t"],
    },
    DefaultBinding {
        action: Action::Export,
        scope: Scope::Editor,
        specs: &["Ctrl+E"],
    },
    DefaultBinding {
        action: Action::Home,
        scope: Scope::Editor,
        specs: &["q"],
    },
    DefaultBinding {
        action: Action::Layout,
        scope: Scope::Editor,
        specs: &["Ctrl+L"],
    },
    DefaultBinding {
        action: Action::Settings,
        scope: Scope::Global,
        specs: &["Ctrl+,"],
    },
    DefaultBinding {
        action: Action::Fit,
        scope: Scope::Editor,
        specs: &["Ctrl+F"],
    },
    DefaultBinding {
        action: Action::Escape,
        scope: Scope::Global,
        specs: &["Esc"],
    },
];

/// Every action name accepted in `config.keys`.
pub fn known_actions() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = DEFAULT_BINDINGS
        .iter()
        .map(|binding| binding.action.name())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

impl Keymaps {
    pub fn build(config: &Config) -> Self {
        let mut warnings = Vec::new();
        let mut overrides: HashMap<&str, Vec<&str>> = HashMap::new();
        for (action, spec) in &config.keys {
            if !known_actions().contains(&action.as_str()) {
                warnings.push(format!(
                    "unknown shortcut action '{action}' in config; ignoring"
                ));
                continue;
            }
            overrides.insert(action.as_str(), spec.strings());
        }
        let mut home = Keymap::default();
        let mut editor = Keymap::default();
        for binding in DEFAULT_BINDINGS {
            let scopes: Vec<Scope> = match binding.scope {
                Scope::Global => vec![Scope::Home, Scope::Editor],
                other => vec![other],
            };
            let specs: Vec<&str> = match overrides.get(binding.action.name()) {
                Some(override_specs) => override_specs.clone(),
                None => binding.specs.to_vec(),
            };
            for scope in scopes {
                let map = if scope == Scope::Home {
                    &mut home
                } else {
                    &mut editor
                };
                map.add(binding.action, &specs, &mut warnings);
            }
        }
        for (name, specs) in overrides {
            let defaults: Vec<Action> = DEFAULT_BINDINGS
                .iter()
                .filter(|binding| binding.action.name() == name)
                .map(|binding| binding.action)
                .collect();
            if defaults.is_empty() && specs.is_empty() {
                warnings.push(format!("shortcut action '{name}' has no keys"));
            }
        }
        detect_conflicts(&home, "home", &mut warnings);
        detect_conflicts(&editor, "editor", &mut warnings);
        Self {
            home,
            editor,
            warnings,
        }
    }

    pub fn for_context(&self, context: KeyContext) -> &Keymap {
        match context {
            KeyContext::Home => &self.home,
            KeyContext::Editor => &self.editor,
        }
    }
}

fn detect_conflicts(keymap: &Keymap, context: &str, warnings: &mut Vec<String>) {
    let mut seen: HashMap<Vec<KeyCombo>, Action> = HashMap::new();
    for binding in &keymap.bindings {
        if let Some(previous) = seen.get(&binding.sequence) {
            if *previous != binding.action {
                warnings.push(format!(
                    "{context} shortcuts: '{}' is assigned to both '{}' and '{}'",
                    binding.display(),
                    previous.name(),
                    binding.action.name()
                ));
            }
        } else {
            seen.insert(binding.sequence.clone(), binding.action);
        }
    }
    let entries: Vec<Vec<KeyCombo>> = seen.keys().cloned().collect();
    let mut reported: Vec<(Vec<KeyCombo>, Vec<KeyCombo>)> = Vec::new();
    for (index, a) in entries.iter().enumerate() {
        for b in entries.iter().skip(index + 1) {
            let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
            if long.starts_with(short) && short != long {
                let already_reported = reported
                    .iter()
                    .any(|(known_short, known_long)| known_short == short && known_long == long);
                if !already_reported {
                    reported.push((short.clone(), long.clone()));
                    warnings.push(format!(
                        "{context} shortcuts: '{}' is a prefix of '{}'",
                        short
                            .iter()
                            .map(|c| c.label())
                            .collect::<Vec<_>>()
                            .join(" "),
                        long.iter().map(|c| c.label()).collect::<Vec<_>>().join(" ")
                    ));
                }
            }
        }
    }
}

/// Human-readable shortcut for an action in a context, or a fallback.
pub fn hint(keymaps: &Keymaps, context: KeyContext, action: Action, fallback: &str) -> String {
    let label = keymaps.for_context(context).label_for(action);
    if label.is_empty() {
        fallback.to_string()
    } else {
        label
    }
}

/// Helper used by the configuration docs/tests.
pub fn default_specs(action: Action) -> Vec<&'static str> {
    DEFAULT_BINDINGS
        .iter()
        .filter(|binding| binding.action == action)
        .flat_map(|binding| binding.specs.iter().copied())
        .collect()
}

/// Parse configured bindings early so the CLI can fail with a clear message.
pub fn validate_config_keys(config: &Config) -> Result<(), Vec<String>> {
    let keymaps = Keymaps::build(config);
    if keymaps.warnings.is_empty() {
        Ok(())
    } else {
        Err(keymaps.warnings)
    }
}

impl From<KeyBindingSpec> for Vec<String> {
    fn from(spec: KeyBindingSpec) -> Self {
        match spec {
            KeyBindingSpec::One(value) => vec![value],
            KeyBindingSpec::Many(values) => values,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_shortcuts() {
        assert_eq!(KeyCombo::parse("Ctrl+S").unwrap().code, KeyCode::Char('s'));
        assert!(KeyCombo::parse("Ctrl+S")
            .unwrap()
            .modifiers
            .contains(KeyModifiers::CONTROL));
        assert_eq!(KeyCombo::parse("F2").unwrap().code, KeyCode::F(2));
        assert_eq!(KeyCombo::parse("Space").unwrap().code, KeyCode::Char(' '));
        assert_eq!(
            parse_sequence("z c").unwrap().len(),
            2,
            "multi-key sequences"
        );
        assert_eq!(
            KeyCombo::parse("Shift+Up").unwrap().modifiers,
            KeyModifiers::SHIFT
        );
        assert!(KeyCombo::parse("Nope+Key").is_err());
    }

    #[test]
    fn shifted_letters_are_canonical() {
        let event = KeyEvent::new(KeyCode::Char('N'), KeyModifiers::SHIFT);
        let combo = KeyCombo::from_event(event).unwrap();
        assert_eq!(combo.code, KeyCode::Char('n'));
        assert!(combo.modifiers.contains(KeyModifiers::SHIFT));
        let plain =
            KeyCombo::from_event(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE)).unwrap();
        assert_ne!(combo, plain);
    }

    #[test]
    fn defaults_build_without_conflicts() {
        let keymaps = Keymaps::build(&Config::default());
        assert!(keymaps.warnings.is_empty(), "{:?}", keymaps.warnings);
        assert_eq!(
            keymaps.home.lookup(&[KeyCombo::parse("n").unwrap()]),
            Lookup::Complete(Action::NewMap)
        );
        assert_eq!(
            keymaps.editor.lookup(&[KeyCombo::parse("Tab").unwrap()]),
            Lookup::Complete(Action::AddChild)
        );
        assert_eq!(
            keymaps.editor.lookup(&[KeyCombo::parse("z").unwrap()]),
            Lookup::Prefix
        );
        assert_eq!(
            keymaps
                .editor
                .lookup(&[KeyCombo::parse("z").unwrap(), KeyCombo::parse("c").unwrap()]),
            Lookup::Complete(Action::FoldSubtree)
        );
    }

    #[test]
    fn custom_binding_overrides_default() {
        let mut config = Config::default();
        config
            .keys
            .insert("new_map".into(), KeyBindingSpec::One("N".into()));
        let keymaps = Keymaps::build(&config);
        assert_eq!(
            keymaps.home.lookup(&[KeyCombo::parse("N").unwrap()]),
            Lookup::Complete(Action::NewMap)
        );
        assert_eq!(
            keymaps.home.lookup(&[KeyCombo::parse("n").unwrap()]),
            Lookup::None
        );
    }

    #[test]
    fn conflicts_are_reported() {
        let mut config = Config::default();
        config
            .keys
            .insert("new_map".into(), KeyBindingSpec::One("r".into()));
        let keymaps = Keymaps::build(&config);
        assert!(keymaps
            .warnings
            .iter()
            .any(|warning| warning.contains("assigned to both")));
    }

    #[test]
    fn home_and_editor_can_reuse_a_key_for_different_actions() {
        let keymaps = Keymaps::build(&Config::default());
        assert_eq!(
            keymaps.home.lookup(&[KeyCombo::parse("q").unwrap()]),
            Lookup::Complete(Action::QuitApp)
        );
        assert_eq!(
            keymaps.editor.lookup(&[KeyCombo::parse("q").unwrap()]),
            Lookup::Complete(Action::Home)
        );
    }

    #[test]
    fn parses_every_special_key_and_reports_errors() {
        let specials = [
            ("esc", KeyCode::Esc),
            ("Escape", KeyCode::Esc),
            ("enter", KeyCode::Enter),
            ("return", KeyCode::Enter),
            ("tab", KeyCode::Tab),
            ("backtab", KeyCode::BackTab),
            ("backspace", KeyCode::Backspace),
            ("bs", KeyCode::Backspace),
            ("delete", KeyCode::Delete),
            ("del", KeyCode::Delete),
            ("insert", KeyCode::Insert),
            ("ins", KeyCode::Insert),
            ("space", KeyCode::Char(' ')),
            ("up", KeyCode::Up),
            ("down", KeyCode::Down),
            ("left", KeyCode::Left),
            ("right", KeyCode::Right),
            ("home", KeyCode::Home),
            ("end", KeyCode::End),
            ("pageup", KeyCode::PageUp),
            ("pgup", KeyCode::PageUp),
            ("pagedown", KeyCode::PageDown),
            ("pgdn", KeyCode::PageDown),
            ("plus", KeyCode::Char('+')),
            ("minus", KeyCode::Char('-')),
            ("slash", KeyCode::Char('/')),
            ("question", KeyCode::Char('?')),
            ("comma", KeyCode::Char(',')),
            ("f24", KeyCode::F(24)),
            ("F1", KeyCode::F(1)),
        ];
        for (spec, expected) in specials {
            assert_eq!(KeyCombo::parse(spec).unwrap().code, expected, "{spec}");
        }
        assert!(KeyCombo::parse("f25").is_err());
        assert!(KeyCombo::parse("").is_err());
        assert!(KeyCombo::parse("Ctrl").is_err());
        assert!(KeyCombo::parse("Nope+Key").is_err());
        assert!(KeyCombo::parse("Ctrl+").is_err());
        assert!(parse_sequence("   ").is_err());
        let meta = KeyCombo::parse("Meta+K").unwrap();
        assert_eq!(meta.code, KeyCode::Char('k'));
        let alt = KeyCombo::parse("Alt+Shift+Left").unwrap();
        assert!(alt.modifiers.contains(KeyModifiers::ALT));
        assert!(alt.modifiers.contains(KeyModifiers::SHIFT));
        assert_eq!(KeyCombo::parse("Ctrl+").unwrap_err(), "unknown key ''");
        assert_eq!(KeyCombo::parse(" f2 ").unwrap().code, KeyCode::F(2));
    }

    #[test]
    fn labels_cover_special_keys_and_display() {
        let labels = [
            ("Enter", "Enter"),
            ("Tab", "Tab"),
            ("BackTab", "Shift+Tab"),
            ("Backspace", "Backspace"),
            ("Delete", "Delete"),
            ("Insert", "Insert"),
            ("Esc", "Esc"),
            ("Up", "↑"),
            ("Down", "↓"),
            ("Left", "←"),
            ("Right", "→"),
            ("Home", "Home"),
            ("End", "End"),
            ("PageUp", "PgUp"),
            ("PageDown", "PgDn"),
            ("Space", "Space"),
            ("F5", "F5"),
        ];
        for (spec, expected) in labels {
            assert_eq!(KeyCombo::parse(spec).unwrap().label(), expected, "{spec}");
        }
        assert_eq!(KeyCombo::parse("Shift+N").unwrap().label(), "Shift+N");
        assert_eq!(KeyCombo::parse("Ctrl+S").unwrap().label(), "Ctrl+s");
        assert_eq!(KeyCombo::parse("Alt+Up").unwrap().label(), "Alt+↑");
        assert_eq!(format!("{}", KeyCombo::parse("Ctrl+S").unwrap()), "Ctrl+s");
        let binding = Binding {
            action: Action::Save,
            sequence: vec![
                KeyCombo::parse("Ctrl+S").unwrap(),
                KeyCombo::parse("F2").unwrap(),
            ],
            label: "save".into(),
        };
        assert_eq!(binding.display(), "Ctrl+s F2");
        let map = Keymap {
            bindings: vec![binding],
        };
        assert_eq!(map.label_for(Action::Save), "Ctrl+s F2");
        assert_eq!(map.label_for(Action::Help), "");
        assert!(map.binding_for(Action::Save).is_some());
        assert!(map.binding_for(Action::Help).is_none());
        assert_eq!(map.lookup(&[]), Lookup::None);
        assert_eq!(map.lookup(&[KeyCombo::parse("F9").unwrap()]), Lookup::None);
        let empty = Keymap::default();
        assert_eq!(empty.lookup(&[KeyCombo::parse("x").unwrap()]), Lookup::None);
    }

    #[test]
    fn action_names_descriptions_and_default_specs_are_populated() {
        let actions = [
            Action::Help,
            Action::Save,
            Action::QuitApp,
            Action::ContextMenu,
            Action::Escape,
            Action::Up,
            Action::Down,
            Action::Left,
            Action::Right,
            Action::Open,
            Action::NewMap,
            Action::RenameMap,
            Action::EditMapDescription,
            Action::Delete,
            Action::Duplicate,
            Action::Search,
            Action::SearchNext,
            Action::SearchPrevious,
            Action::Sort,
            Action::Import,
            Action::Export,
            Action::AddChild,
            Action::AddSibling,
            Action::EditTitle,
            Action::EditDescription,
            Action::ToggleDescriptionPanel,
            Action::Copy,
            Action::Cut,
            Action::Paste,
            Action::MoveNode,
            Action::ReorderUp,
            Action::ReorderDown,
            Action::Color,
            Action::ToggleMark,
            Action::BranchColor,
            Action::ToggleFold,
            Action::FoldSubtree,
            Action::UnfoldSubtree,
            Action::FoldAll,
            Action::UnfoldAll,
            Action::ExpandDepthPrompt,
            Action::Pan(Direction::Up),
            Action::Pan(Direction::Down),
            Action::Pan(Direction::Left),
            Action::Pan(Direction::Right),
            Action::DetailIn,
            Action::DetailOut,
            Action::Root,
            Action::Center,
            Action::Undo,
            Action::Redo,
            Action::Theme,
            Action::Settings,
            Action::Layout,
            Action::Fit,
            Action::Home,
        ];
        for action in actions {
            assert!(!action.name().is_empty());
            assert!(!action.description().is_empty());
        }
        assert!(default_specs(Action::NewMap).contains(&"n"));
        assert!(default_specs(Action::Home).contains(&"q"));
        assert!(default_specs(Action::QuitApp).contains(&"Ctrl+Q"));
        assert!(known_actions().contains(&"save"));
        assert!(known_actions().contains(&"new_map"));
    }

    #[test]
    fn event_conversion_ignores_non_key_and_modified_events() {
        assert!(KeyCombo::from_event(KeyEvent::new_with_kind(
            KeyCode::Char('a'),
            KeyModifiers::NONE,
            KeyEventKind::Release
        ))
        .is_none());
        for code in [
            KeyCode::Modifier(crossterm::event::ModifierKeyCode::LeftShift),
            KeyCode::Null,
            KeyCode::CapsLock,
            KeyCode::ScrollLock,
            KeyCode::NumLock,
        ] {
            assert!(
                KeyCombo::from_event(KeyEvent::new(code, KeyModifiers::NONE)).is_none(),
                "{code:?}"
            );
        }
        let symbol =
            KeyCombo::from_event(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::SHIFT)).unwrap();
        assert!(!symbol.modifiers.contains(KeyModifiers::SHIFT));
        let function = KeyCombo::from_event(KeyEvent::new(
            KeyCode::F(3),
            KeyModifiers::SHIFT | KeyModifiers::META,
        ))
        .unwrap();
        assert_eq!(function.modifiers, KeyModifiers::SHIFT);
    }

    #[test]
    fn config_build_reports_unknown_empty_invalid_and_prefix_shortcuts() {
        let mut config = Config::default();
        config
            .keys
            .insert("not_an_action".into(), KeyBindingSpec::One("Ctrl+X".into()));
        config
            .keys
            .insert("unknown_two".into(), KeyBindingSpec::Many(Vec::new()));
        config
            .keys
            .insert("save".into(), KeyBindingSpec::One("NotAKey".into()));
        config
            .keys
            .insert("redo".into(), KeyBindingSpec::Many(vec!["z".into()]));
        config
            .keys
            .insert("add_child".into(), KeyBindingSpec::One("z c".into()));
        let keymaps = Keymaps::build(&config);
        assert!(keymaps
            .warnings
            .iter()
            .any(|warning| warning.contains("unknown shortcut action 'not_an_action'")));
        assert!(keymaps
            .warnings
            .iter()
            .any(|warning| warning.contains("unknown shortcut action 'unknown_two'")));
        assert!(keymaps
            .warnings
            .iter()
            .any(|warning| warning.contains("invalid shortcut 'NotAKey'")));
        assert!(keymaps
            .warnings
            .iter()
            .any(|warning| warning.contains("is a prefix of")));
        assert!(validate_config_keys(&config).is_err());
        assert!(validate_config_keys(&Config::default()).is_ok());
        let fallback = hint(&keymaps, KeyContext::Home, Action::Redo, "n/a");
        assert!(!fallback.is_empty());
        let present = hint(&keymaps, KeyContext::Home, Action::QuitApp, "n/a");
        assert!(present.contains('q'));
        let empty_spec: Vec<String> = KeyBindingSpec::Many(Vec::new()).into();
        assert!(empty_spec.is_empty());
        let one_spec: Vec<String> = KeyBindingSpec::One("a".into()).into();
        assert_eq!(one_spec, vec!["a".to_string()]);
    }

    #[test]
    fn shortcut_with_no_default_binding_can_be_empty() {
        let mut config = Config::default();
        config
            .keys
            .insert("center".into(), KeyBindingSpec::Many(Vec::new()));
        let keymaps = Keymaps::build(&config);
        assert_eq!(
            keymaps.editor.lookup(&[KeyCombo::parse("f").unwrap()]),
            Lookup::None
        );
    }
}
