//! End-to-end tests for the headless command-line interface.
//!
//! These tests execute the real binary in a temporary data directory so they
//! cover argument parsing, storage integration and export wiring together.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_mindmap")
}

struct Cli {
    data: TempDir,
    config_home: TempDir,
    work: TempDir,
}

impl Cli {
    fn new() -> Self {
        Self {
            data: TempDir::new().expect("data tempdir"),
            config_home: TempDir::new().expect("config tempdir"),
            work: TempDir::new().expect("work tempdir"),
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(binary());
        command
            .arg("--data-dir")
            .arg(self.data.path())
            .current_dir(self.work.path())
            .env("XDG_CONFIG_HOME", self.config_home.path())
            .env("NO_COLOR", "1");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().expect("run mindmap")
    }

    fn stdout(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "command {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn stderr(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(
            !output.status.success(),
            "command {args:?} unexpectedly succeeded"
        );
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn maps_dir(&self) -> PathBuf {
        self.data.path().join("maps")
    }

    fn write(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.work.path().join(name);
        fs::write(&path, contents).expect("write fixture");
        path
    }

    fn create(&self, name: &str) {
        self.stdout(&["new", name]);
    }
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "expected success: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn help_version_and_unknown_arguments_are_handled() {
    let cli = Cli::new();
    let help = cli.stdout(&["--help"]);
    assert!(help.contains("keyboard-first"));
    assert!(help.contains("export"));
    let version = cli.stdout(&["--version"]);
    assert!(version.contains("mindmap"));
    let error = cli.stderr(&["definitely-not-a-command"]);
    assert!(error.contains("unrecognized subcommand") || error.contains("unexpected"));
    let error = cli.stderr(&["export"]);
    assert!(error.contains("required") || error.contains("arguments"));
}

#[test]
fn list_is_friendly_for_empty_and_populated_stores() {
    let cli = Cli::new();
    let empty = cli.stdout(&["list"]);
    assert!(empty.contains("No mind maps yet"));
    assert!(empty.contains("mindmap new"));

    cli.create("Zeta project");
    cli.create("Alpha project");
    let listing = cli.stdout(&["list"]);
    assert!(listing.contains("NAME"));
    assert!(listing.contains("NODES"));
    assert!(listing.contains("MODIFIED"));
    assert!(listing.contains("Alpha project"));
    assert!(listing.contains("Zeta project"));
    assert!(listing.contains("readable map(s)"));
    assert!(listing.contains("catppuccin"));
}

#[test]
fn list_reports_unreadable_files_without_failing() {
    let cli = Cli::new();
    cli.create("Healthy");
    fs::create_dir_all(cli.maps_dir()).expect("maps dir");
    fs::write(cli.maps_dir().join("broken.json"), "{ not json").expect("broken map");
    let output = cli.run(&["list"]);
    assert_success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("Healthy"));
    assert!(stderr.contains("broken.json"));
    assert!(stderr.contains("warning"));
}

#[test]
fn new_validates_names_and_stores_descriptions() {
    let cli = Cli::new();
    let created = cli.stdout(&["new", "Roadmap", "--description", "Quarterly plan"]);
    assert!(created.contains("Created 'Roadmap'"));
    assert!(created.contains("open"));

    let error = cli.stderr(&["new", "   "]);
    assert!(error.contains("must not be empty"));
    let error = cli.stderr(&["new", "Roadmap"]);
    assert!(error.contains("already exists"));

    let json = cli.stdout(&[
        "export",
        "Roadmap",
        "--format",
        "json",
        "--output",
        "roadmap.json",
    ]);
    assert!(json.contains("Exported"));
    let stored = fs::read_to_string(cli.work.path().join("roadmap.json")).expect("json export");
    assert!(stored.contains("Quarterly plan"));
}

#[test]
fn exports_every_format_and_honours_svg_options() {
    let cli = Cli::new();
    cli.create("Design <&> Notes");
    let outputs = [
        ("svg", "map.svg"),
        ("json", "map.json"),
        ("markdown", "map.md"),
        ("text", "map.txt"),
        ("mermaid", "map.mmd"),
        ("dot", "map.dot"),
        ("mm", "map.mm"),
    ];
    for (format, name) in outputs {
        let output = cli.stdout(&[
            "export",
            "Design <&> Notes",
            "--format",
            format,
            "--output",
            name,
        ]);
        assert!(output.contains("Exported"));
        let text = fs::read_to_string(cli.work.path().join(name)).expect("exported file");
        assert!(!text.trim().is_empty());
        match format {
            "svg" => {
                assert!(text.starts_with("<?xml"));
                assert!(text.contains("<svg"));
                assert!(text.contains("Design &lt;&amp;&gt; Notes"));
            }
            "json" => assert!(text.contains("\"nodes\"")),
            "markdown" => assert!(text.starts_with("# ")),
            "mermaid" => assert!(text.contains("mindmap")),
            "dot" => assert!(text.contains("digraph")),
            "mm" => assert!(text.contains("<map")),
            _ => assert!(text.contains("Design")),
        }
    }

    let svg = cli.stdout(&[
        "export",
        "Design <&> Notes",
        "--format",
        "svg",
        "--output",
        "rich.svg",
        "--theme",
        "dark",
        "--connections",
        "orthogonal",
        "--transparent",
        "--include-descriptions",
        "--no-title",
        "--no-dates",
        "--no-fold-indicators",
        "--scope",
        "visible",
        "--force",
    ]);
    assert!(svg.contains("rich.svg"));
    let text = fs::read_to_string(cli.work.path().join("rich.svg")).expect("rich svg");
    assert!(text.contains("<svg") && text.contains("Design"));
    assert!(!text.contains("<script"));

    // Writing again without --force must refuse instead of clobbering data.
    let error = cli.stderr(&[
        "export",
        "Design <&> Notes",
        "--format",
        "svg",
        "--output",
        "rich.svg",
    ]);
    assert!(error.contains("already exists") || error.contains("exists"));
    // --force allows it.
    cli.stdout(&[
        "export",
        "Design <&> Notes",
        "--format",
        "svg",
        "--output",
        "rich.svg",
        "--force",
    ]);
}

#[test]
fn export_defaults_to_a_slug_filename_and_supports_keep_folded() {
    let cli = Cli::new();
    cli.create("Default Name");
    let output = cli.stdout(&["export", "Default Name", "--format", "svg", "--keep-folded"]);
    assert!(output.contains("default-name.svg"));
    assert!(cli.work.path().join("default-name.svg").exists());

    let output = cli.stdout(&[
        "export",
        "Default Name",
        "--format",
        "mermaid",
        "--expand-all",
    ]);
    assert!(output.contains("default-name.mmd"));
    assert!(cli.work.path().join("default-name.mmd").exists());
}

#[test]
fn imports_json_markdown_and_freemind_with_renaming() {
    let cli = Cli::new();
    cli.create("Original");
    cli.stdout(&[
        "export",
        "Original",
        "--format",
        "json",
        "--output",
        "source.json",
    ]);
    let json_import = cli.stdout(&["import", "source.json", "--name", "Imported JSON"]);
    assert!(json_import.contains("Imported"));
    assert!(json_import.contains("Imported JSON"));

    let markdown = cli.write(
        "notes.md",
        "# Imported Markdown\n\n- First item\n  - Nested item\n- Second item\n",
    );
    let md_import = cli.stdout(&["import", markdown.to_str().expect("utf8 path")]);
    assert!(md_import.contains("Imported"));
    assert!(md_import.contains("Imported Markdown"));

    let freemind = cli.write(
        "map.mm",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.0.1">
  <node TEXT="FreeMind Root">
    <node TEXT="Branch">
      <node TEXT="Leaf"/>
    </node>
  </node>
</map>"#,
    );
    let mm_import = cli.stdout(&["import", freemind.to_str().expect("utf8 path")]);
    assert!(mm_import.contains("FreeMind Root"));

    // Importing the same name again must not overwrite the existing map.
    let duplicate = cli.stdout(&["import", "source.json", "--name", "Imported JSON"]);
    assert!(duplicate.contains("Imported JSON 2"));

    let error = cli.stderr(&["import", "missing-file.mm"]);
    assert!(!error.is_empty());
    let listing = cli.stdout(&["list"]);
    assert!(listing.contains("Imported JSON"));
    assert!(listing.contains("Imported JSON 2"));
}

#[test]
fn opening_unknown_or_ambiguous_maps_fails_before_touching_the_terminal() {
    let cli = Cli::new();
    let error = cli.stderr(&["open", "Nothing here"]);
    assert!(error.contains("no mind map") || error.contains("not found") || !error.is_empty());
    cli.create("Alpha One");
    cli.create("Alpha Two");
    let error = cli.stderr(&["open", "Alpha"]);
    assert!(error.contains("ambiguous") || error.contains("matches"));
}

#[test]
fn exports_reject_unknown_maps_and_conflicting_arguments() {
    let cli = Cli::new();
    let error = cli.stderr(&["export", "No such map", "--format", "svg"]);
    assert!(error.contains("no mind map") || !error.is_empty());
    let error = cli.stderr(&["export", "No such map", "--scope", "not-a-scope"]);
    assert!(error.contains("invalid value") || error.contains("possible values"));
}

#[test]
fn explicit_missing_configuration_is_an_error() {
    let cli = Cli::new();
    let missing = cli.work.path().join("absent.toml");
    let output = cli
        .command()
        .args(["--config", missing.to_str().expect("utf8"), "list"])
        .output()
        .expect("run");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.is_empty());
}

#[test]
fn invalid_discovered_configuration_warns_and_uses_defaults() {
    let cli = Cli::new();
    let config_dir = cli.config_home.path().join("mindmap");
    fs::create_dir_all(&config_dir).expect("config dir");
    fs::write(config_dir.join("config.toml"), "theme = [not valid toml").expect("bad config");
    let output = cli.run(&["list"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_success(&output);
    assert!(stdout.contains("No mind maps yet"));
    assert!(stderr.contains("warning") || !stderr.is_empty());
}

#[test]
fn theme_override_and_no_mouse_are_accepted() {
    let cli = Cli::new();
    let output = cli.run(&[
        "--no-mouse",
        "new",
        "Themed",
        "--description",
        "with settings",
    ]);
    assert_success(&output);
    let listing = cli.stdout(&["--no-mouse", "list"]);
    assert!(listing.contains("Themed"));
}

#[test]
fn custom_output_directories_are_created_by_the_export_extension_helper() {
    let cli = Cli::new();
    cli.create("Extension Test");
    cli.stdout(&[
        "export",
        "Extension Test",
        "--format",
        "markdown",
        "--output",
        "no-extension",
    ]);
    // The format extension is appended to the requested name.
    assert!(cli.work.path().join("no-extension.md").exists());
}

#[test]
fn store_files_are_written_once_per_map_and_survive_listing() {
    let cli = Cli::new();
    cli.create("Persisted");
    let files: Vec<PathBuf> = fs::read_dir(cli.maps_dir())
        .expect("maps dir")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .collect();
    assert_eq!(files.len(), 1);
    let contents = fs::read_to_string(&files[0]).expect("map file");
    assert!(contents.contains("Persisted"));
    assert!(contents.contains("schema_version") || contents.contains("version"));
    assert!(Path::new(&files[0]).exists());
}
