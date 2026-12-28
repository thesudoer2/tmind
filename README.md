# tmind

A modern, keyboard-first, mouse-friendly mind-mapping application that runs
entirely in your terminal. It renders a real spatial canvas with Unicode box
drawing, supports multiple independent maps, node notes, folding, themes,
search, undo/redo, drag-and-drop reparenting, and exports professional
standalone SVG vector diagrams (plus JSON, Markdown, plain text, Mermaid,
Graphviz DOT, and FreeMind files).

Everything is local and offline. Maps are stored as individual JSON files under
the XDG data directory with atomic writes, automatic backups, and corruption
recovery.

![tmind's terminal editor with two marked nodes and a white arrow beside the focused title](docs/editor.png)


## Highlights

- **Spatial canvas** — balanced or left/right/down layouts, automatic
  non-overlapping placement, long-title wrapping, Unicode-aware sizing.
- **Keyboard and mouse parity** — every mouse action has a keyboard equivalent.
  Use Vim keys (`hjkl`) or arrow keys; click, double-click, right-click, drag,
  scroll, and use the minimap.
- **Node notes** — every node, including the root, supports multiline
  descriptions with a grapheme-aware editor, selection, clipboard, scrolling,
  word wrap, and a Markdown-ish preview.
- **Folding** — fold/unfold one branch, a whole subtree recursively, or all
  branches; expand to a chosen depth. Fold state survives restarts and exports.
- **Tree-safe editing** — create, rename, delete, duplicate, cut/copy/paste
  subtrees, reorder siblings, and drag nodes between parents with cycle
  prevention.
- **Undo/redo** — command-based history with configurable limits. Compound
  operations such as drag-and-drop are one history entry.
- **Search** — filter maps on the home page and search node titles and notes in
  the editor, with automatic ancestor unfolding and centering.
- **Themes** — Catppuccin (default), Dracula, Nord, Gruvbox, Dark, Light, and
  Terminal, plus custom TOML color overrides. True-color, 256-color, and
  16-color fallbacks.
- **SVG export** — native rectangles, text, paths, and Bézier curves with real
  fonts and scalable geometry. No screenshots, no terminal characters, no
  external assets.
- **CLI scripting** — list, create, open, import, and export maps headlessly.

## Installation

### Debian and Ubuntu (x86-64)

Download the `amd64.deb` package from the [latest release](https://github.com/thesudoer2/tmind/releases/latest).
Run these commands from the download directory, using the version you downloaded.

```bash
sudo apt install ./tmind_0.5.0_amd64.deb
tmind
```

### Portable Linux binary (x86-64)

Download the `linux-x86_64.tar.gz` archive from the [latest release](https://github.com/thesudoer2/tmind/releases/latest).
The archive contains a statically linked executable that runs directly after extraction.

```bash
tar -xzf tmind-0.5.0-linux-x86_64.tar.gz
./tmind-0.5.0-linux-x86_64/bin/tmind
```

Both downloads work without Rust. Use a terminal with a Unicode font that
supports box-drawing glyphs.

### Build from source

Building the locked dependencies requires Rust 1.89 or newer.

```bash
cd tmind
cargo build --release --locked
./target/release/tmind
```

To install into your Cargo bin directory:

```bash
cargo install --locked --path .
tmind
```

## Quick start

```bash
tmind                        # home page
tmind new "Project Plan"     # create a map headlessly
tmind open "Project Plan"    # open it in the TUI
tmind list                   # list stored maps
tmind export "Project Plan" --format svg --output project.svg
```

Inside the editor, press `Tab` to add a child, `Enter` to add a sibling, `e`
to rename, `n` to edit notes, `Space` to fold, `/` to search, `?` for help, and
`q` to return home. `Ctrl+S` saves immediately; `Ctrl+Q` quits.

## Command-line interface

```
tmind [--config PATH] [--data-dir DIR] [--no-mouse] [COMMAND]
```

| Command | Purpose |
|---|---|
| `list` | Print a table of stored maps. |
| `new <NAME> [-D TEXT] [--open]` | Create a map without the UI. |
| `open [NAME]` | Open a named map in the editor; no name opens the home page. |
| `import <FILE> [--name NAME] [--open]` | Import JSON, Markdown, or FreeMind. |
| `export <NAME> ...` | Export without launching the TUI. |

`export` formats: `svg`, `json`, `markdown`, `text`, `mermaid`, `dot`, `mm`.

SVG-specific options include `--output`, `--theme {current,light,dark}`,
`--include-descriptions`, `--no-title`, `--no-dates`,
`--no-fold-indicators`, `--transparent`, `--keep-folded`, `--expand-all`,
`--scope {entire,visible,subtree}`, and
`--connections {curved,orthogonal,straight}`. The default exports the complete
map with folded branches expanded; the current folding state is never changed.

```bash
tmind export "Project Plan" --format svg --output plan.svg \
    --theme dark --include-descriptions --connections orthogonal

tmind export "Project Plan" --format markdown --output plan.md
tmind export "Project Plan" --format mermaid
tmind export "Project Plan" --format mm
```

Ambiguous names are rejected with an error; an exact case-insensitive name wins
over a substring match. Output files are not overwritten unless `--force` is
passed.

## Keyboard shortcuts

### Global

| Key | Action |
|---|---|
| `?`, `F1` | Help |
| `Ctrl+S` | Save |
| `Ctrl+Q` | Quit |
| `Shift+F10` | Context menu |
| `Esc` | Close/cancel |
| `Ctrl+,` | Settings |

### Home page

| Key | Action |
|---|---|
| `j` / `↓` | Next map |
| `k` / `↑` | Previous map |
| `Enter` | Open map |
| `n` | New map |
| `r` | Rename map |
| `e` | Edit map description |
| `d` | Delete map (confirmation) |
| `y` | Duplicate map |
| `/` | Search/filter maps |
| `s` | Cycle sort (modified, name, created) |
| `i` | Import |
| `x` | Export |
| `q` | Quit |

### Editor

| Key | Action |
|---|---|
| `h j k l` / arrows | Navigate visible nodes |
| `Tab` | Add child |
| `Enter` | Add sibling |
| `e`, `F2` | Edit title |
| `n` | Edit notes/description |
| `Shift+N` | Toggle notes panel |
| `d` | Delete node/subtree (confirmation) |
| `y` | Copy subtree |
| `x` | Cut subtree |
| `p` | Paste subtree |
| `m` | Move node (pick a destination) |
| `Shift+↑` / `Shift+↓` | Reorder sibling |
| `v` | Mark or unmark the focused node |
| `Esc` | Clear marks in the editor |
| `c` | Color marked nodes, or the focused node when no marks are set |
| `Shift+C` | Color the marked branches and their descendants |
| `Space` | Fold/unfold |
| `z c` / `z o` | Fold/unfold subtree recursively |
| `z M` / `z R` | Fold/unfold all |
| `z d` | Expand to depth |
| `Alt+arrows` | Pan viewport |
| `+` / `-` | Zoom in/out around the focused node |
| `0` | Select and center root |
| `f` | Center selection |
| `/` | Search nodes |
| `F3` / `Shift+F3` | Next/previous match |
| `u` / `Ctrl+Z` | Undo |
| `Ctrl+R` / `Ctrl+Shift+Z` | Redo |
| `t` | Theme picker |
| `Ctrl+L` | Cycle layout |
| `Ctrl+F` | Fit map to view |
| `Ctrl+E` | Export dialog |
| `q` | Return home |

`Ctrl+S` is also used to save notes in the multiline description editor. The
first `Esc` warns about unsaved notes; a second discards them. Press `Tab` there
to toggle the preview.

Shortcuts are configurable; see `config.example.toml`. Invalid keys, duplicate
assignments, and ambiguous prefix sequences are reported in settings/help and
on stderr at startup.

## Mouse interactions

Mouse capture is enabled by default and can be disabled with `--no-mouse` or
`mouse = false` in the config (useful for native terminal text selection).

| Interaction | Action |
|---|---|
| Click map row | Select |
| Double-click map row | Open |
| Right-click map row | Context menu |
| Scroll on home | Move selection |
| Click node | Focus it. Clicking an unmarked node starts a fresh selection. |
| `Ctrl`+click node | Add or remove a mark. The first Ctrl-click also keeps the previously focused node. |
| Double-click node | Edit title |
| Right-click node | Context menu |
| Click fold indicator | Fold/unfold |
| Click notes indicator | Edit notes |
| Click color chip | Color picker |
| Drag a branch across the root | Switch sides in the Balanced layout |
| Drag node onto another node | Reparent the subtree |
| Drag empty canvas | Pan |
| Scroll | Vertical pan |
| `Shift`+scroll | Horizontal pan |
| `Ctrl`+scroll | Zoom in/out around the pointer |
| Click minimap | Center canvas |
| Click toolbar/buttons | Run action / confirm / cancel |

In the **Balanced** layout, drag a node to empty space on the opposite side
of the root or drop it on that half of the root box. Its descendants move
with it. A nested node becomes a direct child of the root. The status bar
shows the destination while you drag. Press `u` to undo the whole move.
tmind saves branch sides with the map and uses them in balanced SVG exports.

Context menus are fully keyboard-navigable: arrows move, `Enter` activates,
`Esc` closes. Dialogs use `Tab`/`Shift+Tab` for focus, arrows to change values,
`Space` to toggle, `Enter` to confirm, and `Esc` to cancel.

## Zoom and fit

Press `Ctrl+F` to fit the entire visible map in the canvas. The view adjusts
when you resize the terminal or fold a branch. Zooming out replaces boxes
with short labels and, at smaller scales, colored markers. Select a node
with the arrow keys or a click, then press `+` to zoom in. You can also
hold `Ctrl` and scroll over any point on the canvas. The header shows the
current zoom percentage.

Zoom affects the editor view only. The map, its saved layout and exports
keep their original geometry.

## Focus and multi-node coloring

The **▶** beside a title identifies the node receiving keyboard input. Its
arrow and focus border are white on dark themes and black on light themes.
A contrasting backing keeps the arrow visible even on a matching node fill.
Focus colors are reserved by the editor. Your chosen border appears again
when focus moves away.

1. Focus a node and press `v` to mark it. A **✓** appears on its top edge.
2. Navigate with the arrows or `hjkl` and press `v` on more nodes. You can also
   Ctrl-click nodes, or choose **Mark / unmark node** in the context menu.
3. Press `c` to open the color picker. The first slot, **Recently**, shows
   saved combinations. Press `Tab`, choose a combination with `↑` or `↓`,
   then press `Enter` to apply all four colors. You can also click a row.
   The picker starts on **Pair** when the list is empty.
   Use `←` or `→` to choose **Pair** for text and background, or edit
   **Text**, **Fill**, **Border**, or **Line** individually. Press `Tab`
   to choose a swatch, then `Tab` again to type or paste a custom color.
   `Shift+Tab` moves backward. Press `Enter` to apply the color.
   Use `Shift+C` to include descendants. Overlapping branches are recolored once.
4. Press `u` to undo the whole color change, or `Ctrl+R` to redo it. Press
   `Esc` in the editor to clear the marks.

Moving keyboard focus leaves the marks in place. Editing, moving, and deleting
still act on the focused node. Marks belong to the current editor session,
survive folding, and disappear when their nodes are deleted or the map closes.
Exported diagrams contain the saved node styles.

## Notes and descriptions

Select a node and press `n`, or click its notes indicator. The editor supports:

- Multiline input with grapheme-safe cursor movement.
- `Shift`+arrows / `Home` / `End` / `Ctrl+Home` / `Ctrl+End` selection.
- `Ctrl+A`, `Ctrl+C`, `Ctrl+X`, `Ctrl+V`, `Ctrl+U`.
- `Ctrl+Backspace` / `Ctrl+Delete` word deletion, page scrolling.
- `Tab` toggles a lightweight Markdown preview (headings, bullets, quotes,
  fenced code blocks).

Notes are included in search, undo/redo, duplication, storage, JSON/Markdown/
FreeMind/SVG exports where the format supports them. `Shift+N` shows the
non-editable side panel without taking permanent canvas space.

## Folding

Any node with children can be folded, including the root. A folded node keeps
its data and nested fold states; unfolding restores them exactly. Folded nodes
show a `[+N]`-style indicator and hidden-descendant count. Folding only changes
the visible layout; search automatically reveals ancestors of a match.

## Themes and appearance

Built-in themes: `catppuccin`, `dracula`, `nord`, `gruvbox`, `dark`, `light`,
`terminal`. Set `theme` in the config, or press `t` in the editor. Individual
nodes can set foreground, background, border, and connection colors; whole
branches can be recolored. Root-level branches receive automatic distinct
colors, and children inherit ancestor colors unless overridden.

Each theme gives nodes tinted backgrounds. The Light theme includes seven
text and fill pairs from the sample FreeMind map, including Lavender, Mint,
and Peach. The picker also offers named colors and custom `#rrggbb` values.
Applied custom colors appear as reusable swatches across maps and sessions
in the same data directory. Each color is saved once.
**Recently** keeps the 20 most recent distinct node color combinations across
maps and sessions. Editing a node's text, fill, border, or line updates its
entry. Nodes with matching colors share a row.
Choose **Default** to clear the selected override. Explicit fills are saved
with the map and carried into FreeMind, SVG, and Graphviz exports.

Set `color_mode = "auto" | "true_color" | "ansi256" | "ansi16"` to control
fallback. Selection, search hits, and fold indicators use text/shape cues in
addition to color.

## Configuration

Paths follow XDG conventions:

```
~/.config/tmind/config.toml
~/.local/share/tmind/
├── custom-colors.json
├── recent-colors.json
├── maps/<uuid>.json
└── backups/
```

Use `--config PATH` and `--data-dir DIR` to override them. See
[`config.example.toml`](config.example.toml) for a documented example. Key
options include theme, layout, mouse capture, autosave delay, backup retention,
history limit, spacing, node width, minimap, description panel, color mode,
custom theme colors, and shortcut overrides.

### Opening maps from a previous installation

The default data and configuration directories now use `tmind`. To open an
existing installation in place, point the new executable at its directories.

```bash
tmind --data-dir "${XDG_DATA_HOME:-$HOME/.local/share}/mindmap" \
      --config "${XDG_CONFIG_HOME:-$HOME/.config}/mindmap/config.toml"
```

Native JSON maps and backups remain compatible.

## Storage format

Each map is a separate JSON document with a versioned envelope:

```json
{
  "schema_version": 1,
  "map": {
    "id": "…",
    "name": "Project",
    "description": null,
    "color": { "kind": "named", "name": "blue" },
    "root_id": "…",
    "nodes": { "…": { "id": "…", "parent_id": null, "children": [], "…": "…" } },
    "theme": null,
    "layout": "balanced",
    "created_at": "…",
    "updated_at": "…"
  }
}
```

Writes go to a temporary file and are atomically renamed. Each previous revision
is backed up, with configurable retention. On startup, corrupted maps are
isolated and reported without preventing other maps from opening; valid backups
and interrupted temp writes are recovered when possible. Schema migrations keep
older files readable.

## Import and export

Press `i` on the home page and type or paste a file path. The prompt lists
folders and supported files in the current directory. Type part of a name
to narrow the list, even if the letters are separated. Use `↑` and `↓` to
choose a match, `Tab` to complete its path, and `Enter` to enter a folder or
import a file. Clicking a row also completes the path. Use `~/` for your
home directory and `../` to browse the parent directory.

| Format | Import | Export | Notes |
|---|---|---|---|
| Native JSON | Yes | Yes | Lossless: hierarchy, notes, colors, folding, metadata. |
| Markdown | Yes | Yes | Headings/bullets become nodes; first H1 becomes the map/root. |
| Plain text | — | Yes | Human-readable tree outline. |
| Mermaid | — | Yes | `mindmap` syntax. |
| Graphviz DOT | — | Yes | Directed graph with styling. |
| FreeMind `.mm` | Yes | Yes | Preserves notes, colors, fold state, and root branch sides. |
| SVG | — | Yes | Native vector rendering with theme and layout options. |

Import detects `.json`, `.md`/`.markdown`/`.txt`, and `.mm`, sniffing content
for unknown extensions. Imported maps always receive fresh map and node IDs, so
they cannot overwrite existing data. Invalid references, cycles, empty roots,
and oversized/deeply nested imports are rejected before persistence.

Format limitations: Markdown has no native color or folding representation;
plain text, Mermaid, and DOT do not carry notes or all styling. SVG is visual
output rather than a round-trip format.

## SVG export details

SVG files use the shared logical layout engine, converted to proportional-font
geometry. Output includes rounded node boxes, titles, parent-child paths,
colors, padding, document `viewBox`, and optional descriptions, title, dates,
and folded-descendant indicators. Text is XML-escaped; the document contains no
scripts, remote fonts, images, or external dependencies. `--scope visible`
exports only what the current view shows; `--scope subtree` exports the selected
node's subtree; the default is the entire map.

## Architecture

```
src/
├── domain/      tree invariants, styles, folding, search, snapshots
├── commands/    reversible edit commands + undo/redo history
├── layout/      terminal-independent geometry, layout, viewport, navigation
├── storage/     XDG paths, versioned JSON, atomic writes, backups, recovery
├── input/       key parsing/bindings, keyboard and mouse routing, hit tests
├── ui/          Ratatui home, editor, canvas, dialogs, context menus, help
├── themes/      palette definitions and capability-aware color conversion
├── import/      JSON, Markdown, and FreeMind import
├── export/      SVG, JSON, Markdown, text, Mermaid, DOT, FreeMind
├── app.rs       explicit state machine shared by keyboard, mouse, and menus
├── cli.rs       clap CLI, terminal lifecycle, event loop
├── editing.rs   Unicode-aware text buffer
└── text.rs      display width, wrapping, sanitizing, XML escaping
```

The domain model has no Ratatui dependency. Keyboard and mouse actions both
flow through the same `Action` dispatcher. Layout calculations are independent
of terminal coordinates, and the same layout is reused by the TUI and SVG
renderers.

## Testing and quality

The project includes unit and integration tests for tree integrity, cycle and
reparenting guards, folding states, search, undo/redo, persistence and
corruption recovery, imports/exports, SVG validity/escaping, Unicode layout,
mouse hit-testing, and CLI/TUI behavior. The release gate requires at least 90% line and region coverage. Focus tests exercise all seven built-in themes and three color capabilities. Selection tests cover keyboard and mouse marking, overlapping branches, deletion, and grouped undo/redo.

Required checks:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo build --release
```

Run the coverage gate with the LLVM tools component and `cargo-llvm-cov` installed.

```bash
rustup component add llvm-tools-preview
cargo install cargo-llvm-cov --locked
cargo llvm-cov --locked --all-features --fail-under-lines 90 --fail-under-regions 90
```

### GitHub Actions and releases

The [workflow](.github/workflows/ci.yml) runs the checks on pull requests,
pushes to `master`, version tags, and manual runs. After the checks pass,
download the Debian package, portable archive, and `SHA256SUMS` from the
`tmind-linux-x86_64` workflow artifact.

Use [the release script](scripts/release.py) with tracked changes committed and
Python 3, `dpkg-deb`, the coverage tools above, and the Rust musl target
and documentation installed. Supplying a new version updates the manifest,
lockfile and installation examples, runs the checks, verifies the packages
and commits the bump locally. Omit the version to rebuild the current one.

```bash
rustup target add x86_64-unknown-linux-musl
rustup component add rust-docs
python3 scripts/release.py 0.5.0
```

The script writes the Debian package, portable archive, `SHA256SUMS` and
`RELEASE_NOTES.md` to `target/release-assets/`. The notes list the commits
and changed files since the preceding version and link to the full GitHub diff.

Run `python3 scripts/release.py --publish` from `master` to publish a prepared
version. The script pushes `master` and the matching tag together. With an
authenticated GitHub CLI (`gh`), it uploads both packages and the checksums
directly. Otherwise, it waits for GitHub Actions to publish the tagged build.
In both cases it checks that the published release contains the three files
and notes before reporting success.

If a local tag for the current version points to an earlier commit, use
`python3 scripts/release.py --publish --replace-local-tag` to move it to
`HEAD` after the checks pass. This option requires an unpublished tag that
exists only in the local repository.

## Known limitations

- Terminal fonts have a fixed size. At very low zoom, nearby nodes can
  share a cell. Use the arrow keys to select a node and zoom in to read it.
- Some terminals do not report all mouse modifier combinations; all operations
  remain available from the keyboard.
- Markdown import recognizes headings, bullets, ordered lists, quotes, links,
  emphasis, and fenced code blocks, but not full CommonMark.
- Mermaid, DOT, and plain text exports are one-way and omit some styling.
- Deeply nested imports are intentionally rejected beyond a safety limit.


## License

tmind is licensed under the GNU General Public License, version 3 only
(`GPL-3.0-only`). See [LICENCE](LICENCE) for the full text.
