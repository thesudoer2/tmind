//! Application configuration loaded from TOML.

use crate::domain::LayoutKind;
use crate::error::{AppError, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "mindmap";

/// One or more shortcut sequences assigned to an action.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum KeyBindingSpec {
    One(String),
    Many(Vec<String>),
}

impl KeyBindingSpec {
    pub fn strings(&self) -> Vec<&str> {
        match self {
            KeyBindingSpec::One(value) => vec![value.as_str()],
            KeyBindingSpec::Many(values) => values.iter().map(String::as_str).collect(),
        }
    }
}

/// How aggressively to quantize theme colors for the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    #[default]
    Auto,
    TrueColor,
    Ansi256,
    Ansi16,
}

impl ColorMode {
    pub const ALL: [ColorMode; 4] = [
        ColorMode::Auto,
        ColorMode::TrueColor,
        ColorMode::Ansi256,
        ColorMode::Ansi16,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColorMode::Auto => "Auto",
            ColorMode::TrueColor => "True color",
            ColorMode::Ansi256 => "256 colors",
            ColorMode::Ansi16 => "16 colors",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ColorMode::Auto => ColorMode::TrueColor,
            ColorMode::TrueColor => ColorMode::Ansi256,
            ColorMode::Ansi256 => ColorMode::Ansi16,
            ColorMode::Ansi16 => ColorMode::Auto,
        }
    }
}

/// Optional color overrides. Any omitted field falls back to `base` (or the
/// dark built-in theme).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomThemeConfig {
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub surface: Option<String>,
    #[serde(default)]
    pub surface_alt: Option<String>,
    #[serde(default)]
    pub foreground: Option<String>,
    #[serde(default)]
    pub muted: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub selection: Option<String>,
    #[serde(default)]
    pub selection_bg: Option<String>,
    #[serde(default)]
    pub border: Option<String>,
    #[serde(default)]
    pub root: Option<String>,
    #[serde(default)]
    pub connection: Option<String>,
    #[serde(default)]
    pub success: Option<String>,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(default)]
    pub danger: Option<String>,
    #[serde(default)]
    pub palette: Vec<String>,
}

/// Persistent user settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Built-in theme name or `custom`.
    pub theme: String,
    pub layout: LayoutKind,
    /// Enable mouse capture. When false the terminal keeps native selection.
    pub mouse: bool,
    pub autosave: bool,
    pub autosave_delay_ms: u64,
    pub backup_retention: usize,
    pub history_limit: usize,
    pub horizontal_gap: u32,
    pub vertical_gap: u32,
    pub node_max_width: u32,
    pub show_minimap: bool,
    pub description_panel: bool,
    pub color_mode: ColorMode,
    /// Action name -> shortcut sequence(s), e.g. `save = "Ctrl+S"`.
    pub keys: BTreeMap<String, KeyBindingSpec>,
    pub custom_theme: Option<CustomThemeConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "catppuccin".to_string(),
            layout: LayoutKind::Balanced,
            mouse: true,
            autosave: true,
            autosave_delay_ms: 1200,
            backup_retention: 10,
            history_limit: 100,
            horizontal_gap: 6,
            vertical_gap: 1,
            node_max_width: 34,
            show_minimap: false,
            description_panel: false,
            color_mode: ColorMode::Auto,
            keys: BTreeMap::new(),
            custom_theme: None,
        }
    }
}

impl Config {
    /// Load a config, or return defaults when no path is supplied or the
    /// default file does not exist.
    pub fn load(path: Option<&Path>) -> Result<Self> {
        match path {
            Some(path) if path.exists() => {
                let contents = fs::read_to_string(path)?;
                let mut config: Config = toml::from_str(&contents).map_err(|err| {
                    AppError::msg(format!(
                        "invalid configuration in {}: {err}",
                        path.display()
                    ))
                })?;
                config.normalize();
                Ok(config)
            }
            Some(path) => Err(AppError::NotFound(format!(
                "configuration file {}",
                path.display()
            ))),
            None => Ok(Config::default()),
        }
    }

    /// Clamp settings to values that keep the UI usable.
    pub fn normalize(&mut self) {
        self.theme = self.theme.trim().to_string();
        if self.theme.is_empty() {
            self.theme = "catppuccin".to_string();
        }
        self.autosave_delay_ms = self.autosave_delay_ms.clamp(200, 60_000);
        self.backup_retention = self.backup_retention.min(500);
        self.history_limit = self.history_limit.min(10_000);
        self.horizontal_gap = self.horizontal_gap.clamp(2, 24);
        self.vertical_gap = self.vertical_gap.clamp(0, 8);
        self.node_max_width = self.node_max_width.clamp(16, 80);
    }

    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self)
            .map_err(|err| AppError::msg(format!("could not serialize configuration: {err}")))
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let rendered = self.to_toml()?;
        let temp = temp_path(path);
        fs::write(&temp, rendered)?;
        if let Err(err) = fs::rename(&temp, path) {
            let _ = fs::remove_file(&temp);
            return Err(err.into());
        }
        Ok(())
    }

    pub fn key_bindings(&self, action: &str) -> Vec<&str> {
        self.keys
            .get(action)
            .map(|spec| spec.strings())
            .unwrap_or_default()
    }

    pub fn autosave_delay(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.autosave_delay_ms)
    }
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Platform application paths following XDG conventions.
#[derive(Debug, Clone)]
pub struct Paths {
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub maps_dir: PathBuf,
    pub backups_dir: PathBuf,
}

impl Paths {
    pub fn discover(
        config_override: Option<PathBuf>,
        data_override: Option<PathBuf>,
    ) -> Result<Self> {
        let project = ProjectDirs::from("", "", APP_NAME)
            .ok_or_else(|| AppError::msg("could not determine XDG application directories"))?;
        let data_dir = data_override.unwrap_or_else(|| project.data_dir().to_path_buf());
        let config_file =
            config_override.unwrap_or_else(|| project.config_dir().join("config.toml"));
        let maps_dir = data_dir.join("maps");
        let backups_dir = data_dir.join("backups");
        Ok(Self {
            config_file,
            data_dir,
            maps_dir,
            backups_dir,
        })
    }

    /// Build paths rooted at a custom data directory, useful for tests.
    pub fn for_data_dir(data_dir: PathBuf) -> Self {
        Self {
            config_file: data_dir.join("config.toml"),
            maps_dir: data_dir.join("maps"),
            backups_dir: data_dir.join("backups"),
            data_dir,
        }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(&self.maps_dir)?;
        fs::create_dir_all(&self.backups_dir)?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<Config> {
        let config = Config::load(Some(&self.config_file))?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn defaults_are_sensible() {
        let config = Config::default();
        assert_eq!(config.layout, LayoutKind::Balanced);
        assert!(config.mouse);
        assert!(config.autosave);
        assert!(config.history_limit > 0);
        assert_eq!(config.theme, "catppuccin");
    }

    #[test]
    fn parses_partial_toml() {
        let config: Config = toml::from_str(
            r#"
theme = "nord"
mouse = false
[keys]
save = "Ctrl+S"
help = ["F1", "?"]
"#,
        )
        .unwrap();
        assert_eq!(config.theme, "nord");
        assert!(!config.mouse);
        assert_eq!(config.key_bindings("save"), vec!["Ctrl+S"]);
        assert_eq!(config.key_bindings("help"), vec!["F1", "?"]);
    }

    #[test]
    fn normalizes_out_of_range_values() {
        let mut config = Config {
            node_max_width: 1,
            horizontal_gap: 1000,
            autosave_delay_ms: 1,
            history_limit: 999_999,
            ..Config::default()
        };
        config.normalize();
        assert_eq!(config.node_max_width, 16);
        assert_eq!(config.horizontal_gap, 24);
        assert_eq!(config.autosave_delay_ms, 200);
        assert_eq!(config.history_limit, 10_000);
    }

    fn temp_paths() -> (TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::for_data_dir(dir.path().to_path_buf());
        (dir, paths)
    }

    #[test]
    fn config_round_trips_atomically() {
        let (_dir, paths) = temp_paths();
        let config = Config {
            theme: "dracula".into(),
            keys: [(
                "save".to_string(),
                KeyBindingSpec::One("Ctrl+Shift+S".into()),
            )]
            .into_iter()
            .collect(),
            ..Config::default()
        };
        config.save_to(&paths.config_file).unwrap();
        assert!(paths.config_file.exists());
        assert!(!paths.config_file.with_extension("toml.tmp").exists());
        let loaded = Config::load(Some(&paths.config_file)).unwrap();
        assert_eq!(loaded.theme, "dracula");
        assert_eq!(loaded.key_bindings("save"), vec!["Ctrl+Shift+S"]);
    }

    #[test]
    fn explicit_missing_config_errors() {
        let dir = tempfile::tempdir().unwrap();
        let result = Config::load(Some(&dir.path().join("missing.toml")));
        assert!(result.is_err());
    }

    #[test]
    fn parses_custom_theme() {
        let config: Config = toml::from_str(
            r##"
theme = "custom"
[custom_theme]
base = "nord"
background = "#101010"
palette = ["#ff0000", "#00ff00"]
"##,
        )
        .unwrap();
        let custom = config.custom_theme.unwrap();
        assert_eq!(custom.base.as_deref(), Some("nord"));
        assert_eq!(custom.palette.len(), 2);
    }
}
