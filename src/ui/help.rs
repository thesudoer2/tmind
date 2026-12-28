//! Searchable help content shared by the help overlay.

use crate::app::App;

#[derive(Debug, Clone)]
pub struct HelpEntry {
    pub key: String,
    pub description: String,
    pub scope: &'static str,
}

/// Collect configured shortcuts plus static text-editing and mouse hints.
pub fn entries(app: &App) -> Vec<HelpEntry> {
    let mut out = Vec::new();
    for binding in &app.keymaps.home.bindings {
        out.push(HelpEntry {
            key: binding.display(),
            description: binding.action.description().to_string(),
            scope: "Home",
        });
    }
    for binding in &app.keymaps.editor.bindings {
        out.push(HelpEntry {
            key: binding.display(),
            description: binding.action.description().to_string(),
            scope: "Editor",
        });
    }
    let static_entries: &[(&str, &str, &str)] = &[
        ("Works everywhere", "Open this help with ? or F1", "Global"),
        (
            "Ctrl+S",
            "Save immediately (also closes notes/export dialogs)",
            "Global",
        ),
        ("Ctrl+Q", "Quit (saves the open map first)", "Global"),
        ("Esc", "Cancel dialogs, clear search, hide menus", "Global"),
        (
            "Shift+F10",
            "Open the context menu for the selection or cursor",
            "Global",
        ),
        (
            "Ctrl+click",
            "Add or remove a node from the color selection",
            "Mouse",
        ),
        ("Mouse click", "Select a map or node", "Mouse"),
        (
            "Mouse double-click",
            "Open a map or edit a node title",
            "Mouse",
        ),
        ("Mouse right-click", "Open the context menu", "Mouse"),
        ("Wheel", "Scroll the map list or pan the canvas", "Mouse"),
        ("Shift+Wheel", "Pan the canvas horizontally", "Mouse"),
        ("Ctrl+Wheel", "Zoom around the pointer", "Mouse"),
        ("Drag empty canvas", "Pan the canvas", "Mouse"),
        (
            "Drag across root",
            "Drop on empty space or the other half of the root to switch sides in Balanced layout",
            "Mouse",
        ),
        (
            "Drag node onto node",
            "Reparent a subtree (invalid targets are red)",
            "Mouse",
        ),
        ("Click fold marker", "Fold or unfold that branch", "Mouse"),
        ("Click ✎ marker", "Edit that node's notes", "Mouse"),
        ("Click ■ marker", "Open the color picker", "Mouse"),
        (
            "Ctrl+A / Ctrl+C",
            "Select all text / copy text in an input",
            "Text",
        ),
        ("Ctrl+X / Ctrl+V", "Cut / paste text in an input", "Text"),
        ("Ctrl+U", "Clear the current text field", "Text"),
        ("Ctrl+Backspace", "Delete the previous word", "Text"),
        ("Shift+Arrows", "Extend a text selection", "Text"),
        ("Home / End", "Move to the start or end of a line", "Text"),
        (
            "PgUp / PgDn",
            "Scroll notes or move through help results",
            "Text",
        ),
        (
            "Tab (notes)",
            "Switch between note editing and Markdown preview",
            "Notes",
        ),
        (
            "Esc (notes)",
            "First press warns about unsaved changes; second discards",
            "Notes",
        ),
    ];
    for (key, description, scope) in static_entries {
        out.push(HelpEntry {
            key: (*key).to_string(),
            description: (*description).to_string(),
            scope,
        });
    }
    out
}
