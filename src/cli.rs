//! Command-line interface and terminal lifecycle.
//!
//! Commands that do not need the interactive UI (`list`, `export`, `new`,
//! `import`) run headlessly. `open` and the bare invocation launch the TUI.

use crate::app::App;
use crate::config::{Config, Paths};
use crate::domain::MindMap;
use crate::error::{AppError, Result};
use crate::export::{
    default_filename, export_to_file, with_format_extension, would_overwrite, ConnectionStyle,
    ExportFormat, ExportSettings, SvgBackground, SvgScope, SvgThemeChoice,
};
use crate::storage::{MapEntry, Store};
use crate::text::{display_width, truncate_to_width};
use crate::themes::Theme;
use clap::{Args, Parser, Subcommand};
use crossterm::cursor::Show;
use crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event,
};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io::{self, Write};
use std::panic;
use std::path::{Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

/// Terminal refresh / autosave tick.
const TICK: Duration = Duration::from_millis(200);

#[derive(Debug, Parser)]
#[command(
    name = "mindmap",
    version,
    about = "Spatial mind maps for the terminal",
    long_about = "mindmap is a keyboard-first, mouse-friendly TUI mind-mapping tool.\n\
                  Run without a command to open the home page, or use the commands below\n\
                  for scripting and headless exports.",
    after_help = "Examples:\n  mindmap\n  mindmap new \"Project Planning\" --open\n  mindmap open \"Project Planning\"\n  mindmap export \"Project Planning\" --format svg --output project.svg --theme dark --include-descriptions\n  mindmap export \"Project Planning\" --format markdown"
)]
struct Cli {
    /// Use a specific configuration file instead of the XDG default.
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Override the data directory containing maps and backups.
    #[arg(long, global = true, value_name = "DIR")]
    data_dir: Option<PathBuf>,

    /// Start with mouse capture disabled (keeps native terminal selection).
    #[arg(long, global = true)]
    no_mouse: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// List stored mind maps.
    List,

    /// Create a new mind map without opening the UI.
    New {
        /// Name of the new mind map.
        name: String,
        /// Optional description stored with the map.
        #[arg(long, short = 'D', default_value = "")]
        description: String,
        /// Open the new map in the editor immediately.
        #[arg(long)]
        open: bool,
    },

    /// Open a mind map in the editor (no name opens the home page).
    Open {
        /// Map name, case-insensitive. Exact matches win over substrings.
        name: Option<String>,
    },

    /// Import a JSON, Markdown or FreeMind map into the store.
    Import {
        /// File to import (.json, .md/.markdown/.txt, .mm).
        file: PathBuf,
        /// Override the imported map name.
        #[arg(long)]
        name: Option<String>,
        /// Open the imported map in the editor immediately.
        #[arg(long)]
        open: bool,
    },

    /// Export a mind map without launching the UI.
    Export(ExportArgs),
}

#[derive(Debug, Args)]
struct ExportArgs {
    /// Map name, case-insensitive. Exact matches win over substrings.
    name: String,

    /// Output format.
    #[arg(long, value_enum, default_value = "svg")]
    format: ExportFormat,

    /// Output file. Defaults to a slug of the map name plus the format extension.
    #[arg(long, short = 'o', value_name = "PATH")]
    output: Option<PathBuf>,

    /// Which part of the map to export (SVG only).
    #[arg(long, value_enum, default_value = "entire")]
    scope: SvgScope,

    /// Include folded branches (the default; accepted for explicitness).
    #[arg(long, conflicts_with = "keep_folded")]
    expand_all: bool,

    /// Preserve folding in the export instead of expanding all branches.
    #[arg(long)]
    keep_folded: bool,

    /// Include node descriptions/notes in SVG output.
    #[arg(long)]
    include_descriptions: bool,

    /// Omit the map title from SVG output.
    #[arg(long)]
    no_title: bool,

    /// Omit creation/modification dates from SVG output.
    #[arg(long)]
    no_dates: bool,

    /// Omit folded/hidden-descendant markers from SVG output.
    #[arg(long)]
    no_fold_indicators: bool,

    /// Export SVG with a transparent background.
    #[arg(long)]
    transparent: bool,

    /// SVG theme choice.
    #[arg(long, value_enum, default_value = "current")]
    theme: SvgThemeChoice,

    /// Connection style for SVG output.
    #[arg(long, value_enum, default_value = "curved")]
    connections: ConnectionStyle,

    /// Replace the output file if it already exists.
    #[arg(long)]
    force: bool,
}

/// Parse arguments and run.
pub fn run() -> Result<()> {
    let cli = Cli::parse();
    let paths = Paths::discover(cli.config.clone(), cli.data_dir.clone())?;
    paths.ensure_dirs()?;

    let mut warnings = Vec::new();
    let mut config = match load_config(&paths, cli.config.as_deref()) {
        Ok(config) => config,
        Err(err) if cli.config.is_none() => {
            warnings.push(format!("{err}; using default settings"));
            Config::default()
        }
        Err(err) => return Err(err),
    };
    if cli.no_mouse {
        config.mouse = false;
    }
    let store = Store::new(paths, config.backup_retention);

    match cli.command {
        None => launch_tui(paths_for(&store), config, warnings, None),
        Some(Command::List) => list_maps(&store, &config, &warnings),
        Some(Command::New {
            name,
            description,
            open,
        }) => new_map(store, config, warnings, name, description, open),
        Some(Command::Open { name }) => open_map(store, config, warnings, name),
        Some(Command::Import { file, name, open }) => {
            import_map(store, config, warnings, file, name, open)
        }
        Some(Command::Export(args)) => export_map(&store, &config, args),
    }
}

fn paths_for(store: &Store) -> Paths {
    store.paths.clone()
}

fn load_config(paths: &Paths, explicit: Option<&Path>) -> Result<Config> {
    match explicit {
        Some(path) => Config::load(Some(path)),
        None if paths.config_file.exists() => Config::load(Some(&paths.config_file)),
        None => Config::load(None),
    }
}

fn print_warnings(warnings: &[String]) {
    for warning in warnings {
        eprintln!("mindmap: warning: {warning}");
    }
}

// ---------------------------------------------------------------------------
// Headless commands
// ---------------------------------------------------------------------------

fn pad(text: &str, width: usize) -> String {
    let fitted = truncate_to_width(text, width, true);
    let used = display_width(&fitted);
    let mut out = fitted;
    if used < width {
        out.push_str(&" ".repeat(width - used));
    }
    out
}

fn list_maps(store: &Store, config: &Config, warnings: &[String]) -> Result<()> {
    print_warnings(warnings);
    let entries = store.list_entries()?;
    let mut valid = 0usize;
    let mut stdout = io::stdout().lock();
    if entries.is_empty() {
        writeln!(stdout, "No mind maps yet.")?;
        writeln!(stdout, "Create one with: mindmap new \"My Project\"")?;
        return Ok(());
    }
    writeln!(
        stdout,
        "{}  {}  {}  {}  ID",
        pad("NAME", 34),
        pad("NODES", 5),
        pad("MODIFIED", 16),
        pad("CREATED", 16)
    )?;
    writeln!(stdout, "{}", "─".repeat(112))?;
    for entry in &entries {
        match entry {
            MapEntry::Valid(summary) => {
                valid += 1;
                writeln!(
                    stdout,
                    "{}  {}  {}  {}  {}",
                    pad(&summary.name, 34),
                    pad(&summary.node_count.to_string(), 5),
                    pad(
                        &summary
                            .updated_at
                            .with_timezone(&chrono::Local)
                            .format("%Y-%m-%d %H:%M")
                            .to_string(),
                        16
                    ),
                    pad(
                        &summary
                            .created_at
                            .with_timezone(&chrono::Local)
                            .format("%Y-%m-%d %H:%M")
                            .to_string(),
                        16
                    ),
                    summary.id
                )?;
            }
            MapEntry::Broken(broken) => {
                eprintln!(
                    "mindmap: warning: unreadable map file {}: {}",
                    broken.path.display(),
                    broken.error
                );
            }
        }
    }
    writeln!(
        stdout,
        "\n{valid} readable map(s) · data directory: {} · theme: {}",
        store.paths.data_dir.display(),
        config.theme
    )?;
    Ok(())
}

fn new_map(
    store: Store,
    config: Config,
    warnings: Vec<String>,
    name: String,
    description: String,
    open: bool,
) -> Result<()> {
    print_warnings(&warnings);
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::invalid("mind map name must not be empty"));
    }
    if store.name_taken(name, None)? {
        return Err(AppError::invalid(format!(
            "a mind map named '{name}' already exists"
        )));
    }
    let mut map = MindMap::new(name);
    map.layout = config.layout;
    map.description = Some(description.trim().to_string()).filter(|text| !text.is_empty());
    map.color = store.color_for_new_map(store.count_summaries().unwrap_or(0));
    store.save(&mut map)?;
    println!("Created '{}' ({}).", map.name, map.id);
    if open {
        launch_tui(store.paths.clone(), config, warnings, Some(map.id))
    } else {
        println!("Open it with: mindmap open \"{}\"", map.name);
        Ok(())
    }
}

fn open_map(
    store: Store,
    config: Config,
    warnings: Vec<String>,
    name: Option<String>,
) -> Result<()> {
    match name {
        None => launch_tui(store.paths.clone(), config, warnings, None),
        Some(query) => {
            let summary = store.resolve(&query)?;
            let paths = store.paths.clone();
            launch_tui(paths, config, warnings, Some(summary.id))
        }
    }
}

fn import_map(
    store: Store,
    config: Config,
    warnings: Vec<String>,
    file: PathBuf,
    name: Option<String>,
    open: bool,
) -> Result<()> {
    print_warnings(&warnings);
    let mut map = crate::import::import_path(&file)?;
    if let Some(name) = name
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
    {
        map.name = name;
    }
    map.name = store.unique_name(&map.name)?;
    let map = store.save_imported(map)?;
    println!(
        "Imported '{}' as '{}' ({} nodes, {}).",
        file.display(),
        map.name,
        map.node_count(),
        map.id
    );
    if open {
        launch_tui(store.paths.clone(), config, warnings, Some(map.id))
    } else {
        println!("Open it with: mindmap open \"{}\"", map.name);
        Ok(())
    }
}

fn export_map(store: &Store, config: &Config, args: ExportArgs) -> Result<()> {
    let _ = args.expand_all;
    let summary = store.resolve(&args.name)?;
    let loaded = store.load(summary.id)?;
    let map = loaded.map;
    if let Some(warning) = &loaded.warning {
        eprintln!("mindmap: warning: {warning}");
    }
    let (theme, theme_warnings) = Theme::resolve(&config.theme, config.custom_theme.as_ref());
    print_warnings(&theme_warnings);

    let settings = ExportSettings {
        scope: args.scope,
        subtree_root: None,
        // The default is a complete, expanded map; --keep-folded opts out.
        expand_all: !args.keep_folded,
        include_descriptions: args.include_descriptions,
        include_title: !args.no_title,
        include_dates: !args.no_dates,
        include_fold_indicators: !args.no_fold_indicators,
        background: if args.transparent {
            SvgBackground::Transparent
        } else {
            SvgBackground::Solid
        },
        theme: args.theme,
        connections: args.connections,
    };
    let output = args
        .output
        .unwrap_or_else(|| PathBuf::from(default_filename(&map.name, args.format)));
    let output = with_format_extension(&output, args.format);
    if would_overwrite(&output) && !args.force {
        return Err(AppError::AlreadyExists(output));
    }
    export_to_file(&map, args.format, &settings, &theme, &output)?;
    println!(
        "Exported '{}' ({} nodes) to {} [{}]",
        map.name,
        map.node_count(),
        output.display(),
        args.format.label()
    );
    if !args.format.supports_theme() {
        // Keep the note explicit but non-noisy for plain formats.
        let _ = SvgThemeChoice::Current;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Interactive UI
// ---------------------------------------------------------------------------

fn launch_tui(
    paths: Paths,
    config: Config,
    warnings: Vec<String>,
    initial_map: Option<Uuid>,
) -> Result<()> {
    let store = Store::new(paths.clone(), config.backup_retention);
    let mouse = config.mouse;
    let mut app = App::new(paths, config, store, warnings)?;
    if let Some(id) = initial_map {
        if !app.open_map_id(id) {
            let message = app
                .notice
                .as_ref()
                .map(|notice| notice.text.clone())
                .unwrap_or_else(|| "could not open the mind map".to_string());
            return Err(AppError::msg(message));
        }
    }
    app.show_startup_warnings();
    run_tui(&mut app, mouse)
}

fn run_tui(app: &mut App, mouse: bool) -> Result<()> {
    install_panic_hook(mouse);
    let _session = TerminalSession::start(mouse)?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    let mut redraw = true;
    while !app.should_quit {
        if redraw {
            terminal.draw(|frame| {
                if let Some((x, y)) = crate::ui::render(app, frame) {
                    frame.set_cursor_position((x, y));
                }
            })?;
            redraw = false;
        }
        if event::poll(TICK)? {
            match event::read()? {
                Event::Key(key) => {
                    if app.handle_key(key) {
                        redraw = true;
                    }
                }
                Event::Mouse(mouse) => {
                    if app.handle_mouse(mouse) {
                        redraw = true;
                    }
                }
                Event::Paste(text) => {
                    if app.handle_paste(text) {
                        redraw = true;
                    }
                }
                Event::Resize(_, _) | Event::FocusGained | Event::FocusLost => {
                    redraw = true;
                }
            }
        } else {
            app.tick();
            // Notices expire and autosave updates the "modified" marker; a
            // redraw is cheap because Ratatui only writes buffer differences.
            redraw = true;
        }
    }
    terminal.show_cursor()?;
    Ok(())
}

/// Restore the terminal to a usable state. Safe to call more than once and
/// from a panic hook.
fn restore_terminal(mouse: bool) {
    let _ = disable_raw_mode();
    let mut stdout = io::stdout();
    if mouse {
        let _ = execute!(stdout, DisableMouseCapture);
    }
    let _ = execute!(stdout, DisableBracketedPaste, LeaveAlternateScreen, Show);
    let _ = stdout.flush();
}

fn install_panic_hook(mouse: bool) {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        restore_terminal(mouse);
        previous(info);
    }));
}

struct TerminalSession {
    mouse: bool,
}

impl TerminalSession {
    fn start(mouse: bool) -> Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        if let Err(err) = execute!(stdout, EnterAlternateScreen, EnableBracketedPaste) {
            let _ = disable_raw_mode();
            return Err(err.into());
        }
        if mouse {
            if let Err(err) = execute!(stdout, EnableMouseCapture) {
                restore_terminal(false);
                return Err(err.into());
            }
        }
        Ok(Self { mouse })
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        restore_terminal(self.mouse);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padding_is_unicode_aware() {
        assert_eq!(pad("abc", 5), "abc  ");
        assert_eq!(display_width(&pad("日本", 5)), 5);
        assert_eq!(pad("abcdefgh", 4), "abc…");
    }
}
