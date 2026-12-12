# Build a Modern TUI Mind-Mapping Application in Rust

## 1. Project Overview

Design and implement a modern, lightweight, fast, and fully interactive Terminal User Interface (TUI) mind-mapping application using Rust.

The application should provide the essential features of traditional graphical mind-mapping software while running entirely inside a terminal.

The application must be:

- Keyboard-first but fully mouse-friendly.
- Completely usable without a mouse.
- Intuitive and easy to learn.
- Visually attractive and colorful.
- Lightweight and responsive.
- Fully functional offline.
- Extensible and maintainable.
- Compatible with Linux, particularly Ubuntu.

The application should feel like a mature terminal-native tool, comparable in usability and polish to Lazygit, Yazi, and Btop.

Prioritize simplicity, correctness, performance, and user experience over unnecessary complexity.

## 2. Technology Stack

Use the following Rust libraries where appropriate:

- `ratatui` — terminal user interface.
- `crossterm` — terminal events, keyboard and mouse handling.
- `serde` — serialization and deserialization.
- `serde_json` — persistent mind map storage.
- `toml` — application configuration.
- `uuid` — unique identifiers.
- `chrono` — timestamps.
- `unicode-width` — Unicode display width.
- `unicode-segmentation` — Unicode-aware text editing.
- `directories` — platform-specific application directories.
- `clap` — command-line arguments.
- `thiserror` — structured error handling.

Use an appropriate SVG library or implement a lightweight SVG generator.

Additional dependencies may be used when justified. Avoid unnecessary dependencies and overengineering.

## 3. Home Page — Mind Map Manager

When the application starts, display a home page where users can manage multiple independent mind maps.

Each mind map should contain:

- Unique identifier.
- Name.
- Optional description.
- Identifying color.
- Creation date.
- Last modification date.
- Number of nodes.

The home page must support:

- Creating a new mind map.
- Opening an existing mind map.
- Renaming mind maps.
- Editing mind map descriptions.
- Duplicating mind maps.
- Deleting mind maps with confirmation.
- Searching and filtering mind maps.
- Sorting by name, creation date, and modification date.
- Displaying recently modified maps.
- Importing and exporting maps.
- Changing application settings.
- Exiting the application.

Provide a clean and visually attractive list or table.

The user must be able to open a mind map using either a mouse double-click or the Enter key.

Returning to the home page must preserve all changes.

Display relevant keyboard shortcuts and clickable actions.

## 4. Interactive Mind Map Editor

Implement an interactive spatial mind map editor.

Each mind map must have one primary root node and support an arbitrary number of hierarchical child nodes.

The application must render an actual spatial diagram rather than simply displaying an indented tree.

Example:

```text
                              ┌──────────────┐
                              │ Authentication│
                              └───────┬──────┘
                                      │
                  ┌──────────┐   ┌────┴─────┐
                  │ Frontend │   │ Backend  │
                  └────┬─────┘   └────┬─────┘
                       │              │
                       └──────┬───────┘
                              │
                       ╔══════╧══════╗
                       ║ My Project  ║
                       ╚══════╤══════╝
                              │
                       ┌──────┴──────┐
                       │  Database   │
                       └─────────────┘
```

Use Unicode box-drawing characters to display nodes and connections.

The layout engine must:

- Automatically position nodes.
- Prevent node overlap.
- Maintain appropriate horizontal and vertical spacing.
- Render parent-child connections.
- Support branches on both sides of the root.
- Correctly handle long node titles.
- Support Unicode text.
- Handle terminal resizing.
- Support maps larger than the visible terminal area.
- Highlight the selected node.
- Recalculate layout when nodes are added, removed, moved, folded, or unfolded.
- Preserve node positions where reasonably possible to avoid unnecessary visual movement.

Keep layout calculations independent from terminal rendering.

Support left-to-right, right-to-left, top-to-bottom, and balanced mind map layouts.

## 5. Node Management

Users must be able to:

- Create child nodes.
- Create sibling nodes.
- Edit node titles.
- Add and edit node descriptions.
- Delete nodes and their descendants.
- Duplicate individual nodes or entire subtrees.
- Cut, copy, and paste subtrees.
- Move nodes between parents.
- Reorder sibling nodes.
- Change node colors.
- Fold and unfold nodes.
- Search nodes.
- Navigate to the root node.
- Undo and redo operations.

Prevent invalid operations, including:

- Deleting the primary root node.
- Creating circular relationships.
- Moving a node into one of its descendants.
- Creating orphaned nodes.
- Assigning multiple parents to the same node.

Destructive operations must provide confirmation where appropriate.

## 6. Node Descriptions and Notes

Every node, including the primary root node, must support an optional multiline description.

A description should allow users to store:

- Additional explanations.
- Technical documentation.
- Personal notes.
- URLs.
- Code snippets.
- Requirements.
- Implementation details.
- Task-related information.

Implement a dedicated description editor with:

- Multiline text input.
- Cursor navigation.
- Text selection.
- Copy and paste.
- Scrolling.
- Word wrapping.
- Unicode support.
- Saving and canceling changes.
- Basic plain-text or lightweight Markdown preview.

Nodes containing descriptions should display a small visual indicator.

Users should be able to view descriptions without entering edit mode.

Provide two ways to display descriptions:

1. A toggleable side panel showing the selected node's description.
2. A popup for viewing or editing longer descriptions.

The description panel must not permanently occupy canvas space. Users must be able to hide it whenever they want.

Descriptions must be:

- Persisted between sessions.
- Searchable.
- Included in undo and redo operations.
- Preserved during subtree duplication and movement.
- Included in supported export formats.

Both keyboard and mouse interactions must support description management.

## 7. Folding and Unfolding

Implement a complete hierarchical folding system.

Any node containing children must be foldable, including the primary root node.

Folding a node must:

- Keep the selected node visible.
- Hide all its descendants.
- Hide connections to hidden descendants.
- Recalculate the visible layout.
- Display a folded-state indicator.
- Optionally display the number of hidden descendants.

Unfolding a node must restore its children while preserving their previous nested folding states.

Support the following operations:

- Toggle folding of the selected node.
- Fold the selected subtree recursively.
- Unfold the selected subtree recursively.
- Fold all branches.
- Unfold all branches.
- Fold or unfold the primary root node.
- Expand branches up to a specified depth.
- Automatically unfold ancestors when navigating to a hidden search result.

Example of an unfolded branch:

```text
Project
├── Backend [-]
│   ├── Authentication
│   ├── REST API
│   └── Database
└── Frontend [-]
    ├── Components
    └── Pages
```

Example of a folded branch:

```text
Project
├── Backend [+3]
└── Frontend [-]
    ├── Components
    └── Pages
```

These examples illustrate folding behavior; the actual editor must remain a spatial mind map.

A folded node must never lose its underlying data.

Folding states must persist across application restarts.

Users must be able to toggle folding through keyboard shortcuts or clickable fold indicators.

## 8. Mouse Support and Keyboard Accessibility

The application must be both mouse-friendly and completely keyboard-accessible.

Mouse support is a mandatory core feature, not an optional enhancement.

Every action available through the mouse must also have a keyboard equivalent.

The user must never be required to use a mouse.

### Mouse interactions

Support the following interactions:

| Mouse interaction | Action |
|---|---|
| Left-click on node | Select node |
| Double-click on node | Edit node title |
| Right-click on node | Open context menu |
| Click fold indicator | Fold or unfold branch |
| Click description indicator | Open node description |
| Scroll wheel | Scroll canvas vertically |
| Shift + scroll wheel | Scroll canvas horizontally |
| Ctrl + scroll wheel | Change canvas detail level, where supported |
| Drag empty canvas | Pan viewport |
| Drag and drop node | Move or reparent node |
| Click color indicator | Open color picker |
| Click toolbar action | Execute action |
| Click map in home page | Select map |
| Double-click map | Open map |
| Click dialog button | Confirm or cancel |

Implement visual feedback for drag-and-drop operations, including valid and invalid drop targets.

Dragging a node onto another node should allow reparenting, subject to tree integrity validation.

Provide context menus containing relevant operations such as:

- Edit title.
- Edit description.
- Add child.
- Add sibling.
- Delete.
- Duplicate.
- Cut.
- Copy.
- Paste.
- Move.
- Change color.
- Fold or unfold.
- Center on node.

### Keyboard accessibility

All menus, dialogs, popups, editors, context menus, settings, and color pickers must support complete keyboard navigation.

Use:

- Arrow keys for navigation.
- Tab and Shift+Tab for focus traversal in dialogs.
- Enter for confirmation.
- Escape for cancellation.
- Space for toggling options.

Implement mouse hit-testing independently of the domain model.

Handle terminal-specific mouse limitations gracefully. Do not rely on modifier combinations or mouse events that are unavailable on certain terminals.

Provide a configuration option to disable mouse capture, allowing native terminal text selection.

## 9. Colorization and Appearance

Implement a flexible colorization system supporting:

- Individual node colors.
- Entire branch colors.
- Foreground colors.
- Background colors.
- Border colors.
- Connection colors.
- Map-identifying colors.
- Automatic branch color assignment.
- Parent color inheritance.

Provide an interactive color picker accessible through both mouse and keyboard.

Include at least:

- Red.
- Green.
- Blue.
- Yellow.
- Cyan.
- Magenta.
- Orange.
- Purple.
- White.
- Gray.
- Terminal default.
- Custom RGB or hexadecimal colors.

Provide built-in themes:

- Terminal default.
- Dark.
- Light.
- Nord.
- Dracula.
- Catppuccin.
- Gruvbox.

Support true-color terminals with graceful fallback to 256-color and basic-color terminals.

Allow users to customize themes through the configuration file.

All appearance settings must persist.

Selection, search results, and folding indicators must remain visually distinguishable regardless of assigned colors.

Do not rely exclusively on color to communicate application states.

## 10. Simple Keyboard Shortcuts

Provide intuitive and memorable keyboard shortcuts inspired by Vim, while also supporting conventional arrow keys.

### Global shortcuts

| Shortcut | Action |
|---|---|
| `?` or `F1` | Open help |
| `Ctrl+S` | Save |
| `Ctrl+Q` | Quit application |
| `Esc` | Close popup or cancel |
| `Shift+F10` | Open context menu |

### Home page shortcuts

| Shortcut | Action |
|---|---|
| `↑` / `k` | Previous map |
| `↓` / `j` | Next map |
| `Enter` | Open map |
| `n` | Create map |
| `r` | Rename map |
| `e` | Edit map description |
| `d` | Delete map |
| `y` | Duplicate map |
| `/` | Search maps |
| `s` | Change sorting |
| `i` | Import map |
| `x` | Export map |
| `q` | Quit |

### Mind map editor shortcuts

| Shortcut | Action |
|---|---|
| Arrow keys / `h j k l` | Navigate between visible nodes |
| `Tab` | Add child node |
| `Enter` | Add sibling node |
| `e` or `F2` | Edit node title |
| `n` | Edit node description |
| `Shift+N` | Toggle description panel |
| `d` | Delete node |
| `y` | Copy subtree |
| `x` | Cut subtree |
| `p` | Paste subtree |
| `m` | Move node |
| `Shift+↑` / `Shift+↓` | Reorder siblings |
| `c` | Change node color |
| `Shift+C` | Change branch color |
| `Space` | Toggle fold/unfold |
| `z c` | Fold selected subtree recursively |
| `z o` | Unfold selected subtree recursively |
| `z M` | Fold all |
| `z R` | Unfold all |
| `Alt+Arrow keys` | Pan viewport |
| `+` / `-` | Change canvas detail level |
| `0` | Select and center on root |
| `f` | Center on selected node |
| `/` | Search nodes |
| `u` | Undo |
| `Ctrl+R` | Redo |
| `t` | Select theme |
| `Ctrl+E` | Open export dialog |
| `q` | Return to home page |

Support configurable shortcuts through a TOML configuration file.

Detect conflicting shortcut assignments and provide informative errors.

Keyboard commands must not interfere with typing when the application is in text input mode.

Display context-sensitive shortcuts in the footer and provide a searchable help screen.

## 11. Canvas and Viewport

The mind map must behave like a navigable virtual canvas rather than being restricted to physical terminal dimensions.

Implement:

- Horizontal and vertical panning.
- Mouse-based canvas dragging.
- Automatic scrolling when selecting off-screen nodes.
- Centering on the selected node.
- Centering on the primary root node.
- Adjustable node spacing.
- Compact and expanded display modes.
- Fit-to-view functionality.
- Optional minimap for large mind maps.
- Viewport clipping.
- Terminal resize handling.

Because terminal cells have fixed dimensions, implement zoom-like behavior using different levels of detail, node dimensions, and spacing rather than attempting graphical scaling.

Keep canvas coordinates independent from terminal screen coordinates.

## 12. SVG Export

SVG export is a mandatory core feature.

The application must generate professional, standalone, scalable SVG files representing mind maps as actual vector diagrams.

Do not export a screenshot of the terminal or reproduce terminal box-drawing characters inside SVG.

Instead, render the map using native SVG elements such as:

- Rectangles.
- Rounded rectangles.
- Text elements.
- Groups.
- Lines.
- Paths.
- Bézier curves.

The generated SVG must include:

- All selected nodes.
- Node titles.
- Parent-child connections.
- Node colors.
- Border colors.
- Background colors.
- Branch colors.
- Appropriate spacing and padding.
- Configurable typography.
- Correct document dimensions and viewBox.
- Unicode text.

Support optional inclusion of:

- Node descriptions.
- Mind map title.
- Creation and modification dates.
- Fold indicators.
- Hidden descendant counts.

Provide export options for:

- Entire mind map.
- Currently visible nodes.
- Selected subtree.
- Current folding state.
- Fully unfolded mind map.
- Transparent background.
- Solid background.
- Light theme.
- Dark theme.
- Current custom theme.
- Straight, orthogonal, or curved connections.

The default SVG export should include the complete mind map, even if some branches are currently folded.

Exporting must not modify the current folding state.

SVG generation must:

- Be independent of terminal dimensions.
- Never clip nodes outside the current viewport.
- Avoid node overlap.
- Correctly escape XML special characters.
- Avoid external assets and remote dependencies.
- Produce valid SVG documents.
- Work completely offline.
- Preserve node descriptions as optional visible text and escaped metadata.
- Avoid executable scripts or active content.

Use the shared logical graph and layout engine to generate the SVG. Allow output-specific geometry where necessary to account for proportional fonts and graphical dimensions.

Provide an interactive export dialog for selecting the destination path and export options.

Example CLI usage:

```bash
mindmap export "My Project" --format svg --output project.svg

mindmap export "My Project" \
    --format svg \
    --output project.svg \
    --theme dark \
    --include-descriptions \
    --expand-all
```

The resulting SVG must be suitable for use in browsers, documentation, GitHub repositories, presentations, and vector graphics editors.

## 13. Import and Other Export Formats

In addition to SVG, support exporting mind maps to:

- Native JSON.
- Markdown hierarchical lists.
- Plain-text trees.
- Mermaid mind-map syntax.
- Graphviz DOT.
- FreeMind `.mm` format.

Support importing at least:

- Native JSON.
- Markdown hierarchical lists.
- FreeMind `.mm` format.

Validate imported data before accepting it.

Imported maps must receive unique identifiers to prevent accidental overwriting.

Preserve node descriptions, hierarchy, colors, and folding states whenever the destination format supports them.

Document limitations and potential data loss for each format.

## 14. Search Functionality

Implement interactive search on the home page and within the mind map editor.

Node search must support:

- Searching node titles.
- Searching node descriptions.
- Case-insensitive matching.
- Highlighting matching nodes.
- Displaying matching results.
- Navigating between results.
- Automatically unfolding ancestors of matching nodes.
- Centering on selected search results.

Search should remain responsive for large mind maps.

## 15. Persistent Storage

The application must work completely offline without requiring a database or external server.

Follow the XDG directory specification on Linux.

Suggested structure:

```text
~/.local/share/<app-name>/
├── maps/
│   ├── <uuid>.json
│   └── <uuid>.json
└── backups/

~/.config/<app-name>/
└── config.toml
```

Each mind map should be stored in a separate file.

Persist:

- Mind map metadata.
- Node identifiers.
- Node titles.
- Node descriptions.
- Parent-child relationships.
- Node ordering.
- Node colors.
- Folding states.
- Layout preferences.
- Theme settings.

Implement:

- Debounced automatic saving.
- Manual saving.
- Atomic file writes.
- Automatic backups.
- Configurable backup retention.
- Recovery from interrupted writes.
- Storage schema versioning.
- Backward-compatible migrations.
- Error handling for corrupted files.

A corrupted map must not prevent the application from starting or opening other maps.

Never silently discard user data.

## 16. Data Model

Use a strongly typed Rust domain model.

Suggested starting point:

```rust
struct MindMap {
    id: Uuid,
    name: String,
    description: Option<String>,
    root_id: Uuid,
    nodes: HashMap<Uuid, Node>,
    theme: Option<String>,
    layout: LayoutKind,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

struct Node {
    id: Uuid,
    parent_id: Option<Uuid>,
    children: Vec<Uuid>,
    title: String,
    description: Option<String>,
    style: NodeStyle,
    collapsed: bool,
}

struct NodeStyle {
    foreground: Option<Color>,
    background: Option<Color>,
    border: Option<Color>,
    connection: Option<Color>,
    inherit_color: bool,
}
```

Treat these structures as suggestions and improve them when necessary.

Use stable identifiers to avoid invalid references when nodes are moved, deleted, or reordered.

Separate persistent domain data from temporary UI state, rendering coordinates, mouse state, selection state, and viewport information.

Enforce tree integrity through controlled mutation APIs.

## 17. Undo and Redo

Implement a command-based undo/redo system.

The following operations should be reversible:

- Creating nodes.
- Deleting nodes.
- Editing titles.
- Editing descriptions.
- Moving nodes.
- Reordering nodes.
- Pasting subtrees.
- Changing colors.
- Folding and unfolding branches.

Treat compound operations as a single undoable transaction.

For example, moving a subtree using mouse drag-and-drop should create one history entry.

Use a configurable history limit.

New modifications after an undo must clear the redo history.

## 18. Software Architecture

Use a modular architecture with clear separation of concerns.

Suggested project structure:

```text
src/
├── main.rs
├── app.rs
├── error.rs
├── event.rs
├── config.rs
├── domain/
│   ├── mod.rs
│   ├── mind_map.rs
│   ├── node.rs
│   └── style.rs
├── commands/
│   ├── mod.rs
│   ├── operations.rs
│   └── history.rs
├── storage/
│   ├── mod.rs
│   ├── repository.rs
│   ├── persistence.rs
│   └── backup.rs
├── layout/
│   ├── mod.rs
│   ├── engine.rs
│   ├── geometry.rs
│   └── viewport.rs
├── ui/
│   ├── mod.rs
│   ├── home.rs
│   ├── editor.rs
│   ├── canvas.rs
│   ├── dialogs.rs
│   ├── context_menu.rs
│   ├── description.rs
│   ├── color_picker.rs
│   ├── export_dialog.rs
│   ├── help.rs
│   └── widgets.rs
├── input/
│   ├── mod.rs
│   ├── keyboard.rs
│   ├── mouse.rs
│   ├── keymap.rs
│   └── hit_test.rs
├── themes/
│   ├── mod.rs
│   └── palette.rs
├── import/
│   └── mod.rs
└── export/
    ├── mod.rs
    ├── svg.rs
    ├── markdown.rs
    ├── mermaid.rs
    ├── graphviz.rs
    └── freemind.rs

tests/
```

Improve this structure if a simpler or more idiomatic Rust architecture is appropriate.

Architectural requirements:

- Separate business logic from presentation.
- Separate layout calculations from rendering.
- Keep the domain model independent from Ratatui.
- Route keyboard and mouse actions through the same command system.
- Share domain operations between CLI and TUI.
- Use explicit application state and state transitions.
- Prefer composition over unnecessary abstraction.
- Avoid global mutable state.
- Avoid unnecessary cloning and memory allocations.
- Use idiomatic Rust.
- Avoid unsafe code unless strictly justified.
- Avoid unchecked `unwrap()` and `expect()` in production paths.
- Avoid unnecessary asynchronous execution or multithreading.
- Restore terminal state on normal exits, errors, and panics.

The architecture should make it possible to implement a graphical or web frontend in the future without rewriting the core domain logic.

## 19. User Experience

Design a polished TUI containing:

- Clean borders.
- Consistent visual hierarchy.
- Clickable toolbar actions.
- Context-sensitive status bars.
- Confirmation dialogs.
- Notifications.
- Interactive input fields.
- Visible selection indicators.
- Folding indicators.
- Description indicators.
- Context menus.
- Empty-state screens.
- Informative error messages.
- Consistent focus management.

Support explicit interaction modes:

- Home.
- Normal.
- Insert.
- Search.
- Description editing.
- Color selection.
- Node movement.
- Context menu.
- Export.
- Confirmation.
- Help.

Always indicate the current interaction mode.

Avoid cluttering the main editor with unnecessary permanent panels.

## 20. Performance Requirements

The application should remain responsive with thousands of nodes.

Implement:

- Efficient tree traversal.
- Layout caching.
- Viewport-based rendering.
- Mouse hit-testing limited to relevant visible elements.
- Event-driven rendering.
- Minimal unnecessary screen refreshes.
- Layout invalidation only when necessary.
- Efficient folding of large subtrees.
- Safe handling of deeply nested trees.
- Low memory and CPU consumption.

Do not prematurely optimize at the cost of correctness or maintainability.

## 21. Command-Line Interface

Provide a basic CLI alongside the TUI.

Example commands:

```bash
mindmap
mindmap --help
mindmap --version

mindmap list
mindmap new "Project Planning"
mindmap open "Project Planning"
mindmap import project.mm

mindmap export "Project Planning" --format markdown
mindmap export "Project Planning" --format svg
mindmap export "Project Planning" --format svg --expand-all

mindmap --config /path/to/config.toml
mindmap --no-mouse
```

Running without arguments should open the home page.

Handle ambiguous mind map names gracefully.

Export commands should work without launching the TUI.

## 22. Testing and Code Quality

Write comprehensive unit and integration tests covering:

- Mind map creation and deletion.
- Node creation and deletion.
- Tree integrity.
- Cycle prevention.
- Subtree movement.
- Copy and paste.
- Undo and redo.
- Color inheritance.
- Description editing and persistence.
- Multiline and Unicode descriptions.
- Folding and unfolding the primary root.
- Folding and unfolding nested branches.
- Preservation of nested folding states.
- Recursive folding.
- Search within folded branches.
- Serialization and deserialization.
- Storage corruption handling.
- Atomic persistence.
- Import and export.
- SVG validity.
- SVG XML escaping.
- SVG export of folded and unfolded maps.
- SVG export of nodes outside the terminal viewport.
- Layout correctness.
- Node overlap prevention.
- Viewport calculations.
- Mouse hit-testing.
- Mouse drag-and-drop.
- Keyboard event handling.
- Keyboard and mouse command equivalence.
- Terminal resizing.
- Unicode text width.

Use Ratatui's testing capabilities to verify important UI states.

The project must pass:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo build --release
```

Do not claim that tests pass unless they have actually been executed successfully.

## 23. Documentation

Create a professional `README.md` containing:

- Project overview.
- Feature list.
- Installation instructions.
- Build instructions.
- Usage examples.
- Keyboard shortcut reference.
- Mouse interaction reference.
- Configuration documentation.
- Storage format documentation.
- Architecture overview.
- Folding and unfolding instructions.
- Node description management.
- Import and export compatibility.
- SVG export examples.
- Screenshots or representative terminal output.
- Known limitations.

Provide an example configuration file.

## 24. Implementation Strategy

Implement the application incrementally.

### Phase 1 — Core MVP

- Domain model.
- Persistent storage.
- Multiple mind map management.
- Home page.
- Spatial mind map rendering.
- Node creation, editing, and deletion.
- Keyboard navigation.
- Mouse selection and interaction.
- Node descriptions.
- Root and subtree folding.
- Node colorization.
- Basic SVG export.
- Automatic saving.

### Phase 2 — Advanced Editing

- Subtree operations.
- Mouse drag-and-drop.
- Context menus.
- Undo and redo.
- Search.
- Recursive folding.
- Viewport navigation.
- Multiline description editor.
- Improved layout engine.

### Phase 3 — Customization and Interoperability

- Themes.
- Configurable shortcuts.
- Advanced SVG export options.
- Additional import and export formats.
- CLI commands.
- Backups and recovery.

### Phase 4 — Quality and Optimization

- Comprehensive testing.
- Performance benchmarks.
- Error handling.
- Documentation.
- Release build.

## 25. Final Instructions

Do not deliver only a design document, pseudocode, or implementation examples.

Create a complete, functional, compilable Rust application.

Before implementing:

1. Analyze the requirements.
2. Identify architectural decisions and technical trade-offs.
3. Select appropriate dependencies and compatible versions.
4. Define the domain model.
5. Define the layout and rendering strategy.
6. Establish the project structure.
7. Define a shared command system for keyboard and mouse interactions.

Then proceed with implementation.

Do not leave essential functionality as placeholders, TODO comments, mock implementations, or unimplemented functions.

When requirements are ambiguous, choose a reasonable and maintainable default and document the decision.

Prioritize a fully functional core application before implementing optional enhancements.

The finished application must provide an intuitive mind-mapping experience with the convenience of mouse interaction, the speed of keyboard-driven navigation, and the portability of high-quality SVG exports.
