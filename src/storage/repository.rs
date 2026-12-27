//! Repository for multiple independent maps, backups and name resolution.

use super::persistence::{atomic_write, load_map_file, save_map_file, temp_sibling, MapFile};
use crate::config::Paths;
use crate::domain::{MindMap, NodeColor, NodeStyle, Rgb};
use crate::error::{AppError, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const RECENT_COLOR_LIMIT: usize = 20;

/// One swatch can represent several nodes. Keep their IDs so a later edit
/// replaces only the edited node's previous combination.
#[derive(Debug, Serialize, Deserialize)]
struct RecentStyle {
    style: NodeStyle,
    nodes: BTreeSet<Uuid>,
}

/// Lightweight map metadata for the home screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapSummary {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub color: NodeColor,
    pub node_count: usize,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub layout: crate::domain::LayoutKind,
    pub path: PathBuf,
}

impl MapSummary {
    pub fn from_map(map: &MindMap, path: PathBuf) -> Self {
        Self {
            id: map.id,
            name: map.name.clone(),
            description: map.description.clone(),
            color: map.color,
            node_count: map.nodes.len(),
            created_at: map.created_at,
            updated_at: map.updated_at,
            layout: map.layout,
            path,
        }
    }
}

/// A file that exists but cannot be read as a map. It remains visible on the
/// home page so users can inspect or remove it instead of losing track of it.
#[derive(Debug, Clone, PartialEq)]
pub struct BrokenMap {
    pub path: PathBuf,
    pub file_id: Option<Uuid>,
    pub error: String,
}

/// An entry on the home page.
#[derive(Debug, Clone, PartialEq)]
pub enum MapEntry {
    Valid(MapSummary),
    Broken(BrokenMap),
}

impl MapEntry {
    pub fn id(&self) -> Option<Uuid> {
        match self {
            MapEntry::Valid(summary) => Some(summary.id),
            MapEntry::Broken(broken) => broken.file_id,
        }
    }

    pub fn display_name(&self) -> String {
        match self {
            MapEntry::Valid(summary) => summary.name.clone(),
            MapEntry::Broken(broken) => {
                let stem = broken
                    .path
                    .file_stem()
                    .and_then(|value| value.to_str())
                    .unwrap_or("unknown");
                format!("Unreadable map ({stem})")
            }
        }
    }
}

/// A loaded map plus recovery information.
#[derive(Debug, Clone)]
pub struct LoadedMap {
    pub map: MindMap,
    pub recovered_from: Option<PathBuf>,
    pub warning: Option<String>,
}

/// Filesystem-backed map repository.
#[derive(Debug, Clone)]
pub struct Store {
    pub paths: Paths,
    pub backup_retention: usize,
}

impl Store {
    pub fn new(paths: Paths, backup_retention: usize) -> Self {
        Self {
            paths,
            backup_retention,
        }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        self.paths.ensure_dirs()
    }

    pub fn map_path(&self, id: Uuid) -> PathBuf {
        self.paths.maps_dir.join(format!("{id}.json"))
    }

    /// Custom swatches belong to the user's data directory, independent of maps.
    pub fn custom_colors(&self) -> Result<Vec<Rgb>> {
        let path = self.paths.data_dir.join("custom-colors.json");
        let contents = match fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut colors = Vec::new();
        for value in serde_json::from_str::<Vec<String>>(&contents)? {
            let rgb = Rgb::parse_hex(&value)
                .ok_or_else(|| AppError::invalid(format!("invalid saved color '{value}'")))?;
            if !colors.contains(&rgb) {
                colors.push(rgb);
            }
        }
        Ok(colors)
    }

    pub fn remember_custom_color(&self, rgb: Rgb) -> Result<()> {
        let mut colors = self.custom_colors()?;
        if colors.contains(&rgb) {
            return Ok(());
        }
        colors.insert(0, rgb);
        let values: Vec<_> = colors.into_iter().map(Rgb::hex).collect();
        let contents = serde_json::to_string_pretty(&values)?;
        atomic_write(
            &self.paths.data_dir.join("custom-colors.json"),
            contents.as_bytes(),
        )
    }

    fn recent_styles(&self) -> Result<Vec<RecentStyle>> {
        let path = self.paths.data_dir.join("recent-colors.json");
        match fs::read_to_string(path) {
            Ok(contents) => Ok(serde_json::from_str(&contents)?),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn recent_colors(&self) -> Result<Vec<NodeStyle>> {
        Ok(self
            .recent_styles()?
            .into_iter()
            .map(|entry| entry.style)
            .collect())
    }

    pub fn remember_node_colors(&self, changes: &[(Uuid, &NodeStyle)]) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut recent = self.recent_styles()?;
        let changed: BTreeSet<_> = changes.iter().map(|(id, _)| *id).collect();
        recent.retain_mut(|entry| {
            entry.nodes.retain(|id| !changed.contains(id));
            !entry.nodes.is_empty()
        });
        for &(id, style) in changes {
            if style.is_default() {
                continue;
            }
            let mut entry = match recent.iter().position(|entry| entry.style == *style) {
                Some(index) => recent.remove(index),
                None => RecentStyle {
                    style: style.clone(),
                    nodes: BTreeSet::new(),
                },
            };
            entry.nodes.insert(id);
            recent.insert(0, entry);
            recent.truncate(RECENT_COLOR_LIMIT);
        }
        let contents = serde_json::to_string_pretty(&recent)?;
        atomic_write(
            &self.paths.data_dir.join("recent-colors.json"),
            contents.as_bytes(),
        )
    }

    /// List every `.json` file in the maps directory, isolating failures.
    pub fn list_entries(&self) -> Result<Vec<MapEntry>> {
        fs::create_dir_all(&self.paths.maps_dir)?;
        let mut entries = Vec::new();
        for entry in fs::read_dir(&self.paths.maps_dir)? {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => continue,
            };
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let file_id = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| Uuid::parse_str(stem).ok());
            match load_map_file(&path) {
                Ok(map) => entries.push(MapEntry::Valid(MapSummary::from_map(&map, path))),
                Err(error) => entries.push(MapEntry::Broken(BrokenMap {
                    path,
                    file_id,
                    error: error.to_string(),
                })),
            }
        }
        entries.sort_by(|a, b| match (a, b) {
            (MapEntry::Valid(a), MapEntry::Valid(b)) => b
                .updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            (MapEntry::Valid(_), MapEntry::Broken(_)) => std::cmp::Ordering::Less,
            (MapEntry::Broken(_), MapEntry::Valid(_)) => std::cmp::Ordering::Greater,
            (MapEntry::Broken(a), MapEntry::Broken(b)) => a.path.cmp(&b.path),
        });
        Ok(entries)
    }

    pub fn valid_summaries(&self) -> Result<Vec<MapSummary>> {
        Ok(self
            .list_entries()?
            .into_iter()
            .filter_map(|entry| match entry {
                MapEntry::Valid(summary) => Some(summary),
                MapEntry::Broken(_) => None,
            })
            .collect())
    }

    /// Resolve a user-supplied map name. Exact (case-insensitive) matches win;
    /// otherwise substring matches are returned. Ambiguity is an explicit,
    /// actionable error.
    pub fn resolve(&self, query: &str) -> Result<MapSummary> {
        let query = query.trim();
        if query.is_empty() {
            return Err(AppError::msg("mind map name must not be empty"));
        }
        let summaries = self.valid_summaries()?;
        let lower = query.to_lowercase();
        let exact: Vec<MapSummary> = summaries
            .iter()
            .filter(|summary| summary.name.to_lowercase() == lower)
            .cloned()
            .collect();
        let mut matches = if exact.is_empty() {
            summaries
                .into_iter()
                .filter(|summary| summary.name.to_lowercase().contains(&lower))
                .collect::<Vec<_>>()
        } else {
            exact
        };
        matches.sort_by_cached_key(|summary| summary.name.to_lowercase());
        match matches.len() {
            0 => Err(AppError::NotFound(format!("mind map '{query}'"))),
            1 => Ok(matches.remove(0)),
            _ => {
                let names = matches
                    .iter()
                    .take(6)
                    .map(|summary| summary.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                Err(AppError::Message(format!(
                    "mind map name '{query}' is ambiguous: {names}"
                )))
            }
        }
    }

    /// True when a map with this name already exists, ignoring `except`.
    pub fn name_taken(&self, name: &str, except: Option<Uuid>) -> Result<bool> {
        let lower = name.trim().to_lowercase();
        Ok(self
            .valid_summaries()?
            .iter()
            .any(|summary| Some(summary.id) != except && summary.name.to_lowercase() == lower))
    }

    /// Return `base`, or `base 2`, `base 3`, … until it is unique.
    pub fn unique_name(&self, base: &str) -> Result<String> {
        let base = base.trim();
        let base = if base.is_empty() {
            "Imported mind map"
        } else {
            base
        };
        let mut name = base.to_string();
        let mut counter = 2usize;
        while self.name_taken(&name, None)? {
            name = format!("{base} {counter}");
            counter += 1;
        }
        Ok(name)
    }

    /// Load a map by id with recovery from an interrupted write or backup.
    pub fn load(&self, id: Uuid) -> Result<LoadedMap> {
        let path = self.map_path(id);
        match load_map_file(&path) {
            Ok(map) => Ok(LoadedMap {
                map,
                recovered_from: None,
                warning: None,
            }),
            Err(primary_error) => {
                let mut candidates = Vec::new();
                let temp = temp_sibling(&path);
                if temp.exists() {
                    candidates.push(temp);
                }
                candidates.extend(self.backups_for(id));
                for candidate in candidates {
                    if let Ok(map) = load_map_file(&candidate) {
                        return Ok(LoadedMap {
                            map,
                            recovered_from: Some(candidate.clone()),
                            warning: Some(format!(
                                "primary map file was unreadable; recovered from {}",
                                candidate.display()
                            )),
                        });
                    }
                }
                Err(AppError::Message(format!(
                    "could not open map {}: {primary_error}",
                    path.display()
                )))
            }
        }
    }

    pub fn load_by_name(&self, query: &str) -> Result<LoadedMap> {
        let summary = self.resolve(query)?;
        self.load(summary.id)
    }

    /// Save a map, copying the previous file into backups first.
    pub fn save(&self, map: &mut MindMap) -> Result<()> {
        self.ensure_dirs()?;
        map.validate()?;
        let path = self.map_path(map.id);
        if path.exists() && self.backup_retention > 0 {
            self.backup_existing(&path, map.id)?;
        }
        save_map_file(map, &path)
    }

    pub fn delete(&self, id: Uuid) -> Result<()> {
        let path = self.map_path(id);
        if path.exists() {
            fs::remove_file(&path)?;
        }
        let temp = temp_sibling(&path);
        if temp.exists() {
            let _ = fs::remove_file(temp);
        }
        Ok(())
    }

    /// Duplicate a map with fresh identifiers and a distinct name.
    pub fn duplicate(&self, id: Uuid) -> Result<MindMap> {
        let loaded = self.load(id)?;
        let base_name = format!("{} copy", loaded.map.name);
        let mut name = base_name.clone();
        let mut counter = 2;
        let summaries = self.valid_summaries()?;
        while summaries
            .iter()
            .any(|summary| summary.name.eq_ignore_ascii_case(&name))
        {
            name = format!("{base_name} {counter}");
            counter += 1;
        }
        let mut duplicate = loaded.map.with_fresh_ids(name);
        duplicate.description = loaded.map.description.clone();
        duplicate.color = loaded.map.color;
        duplicate.theme = loaded.map.theme;
        duplicate.layout = loaded.map.layout;
        self.save(&mut duplicate)?;
        Ok(duplicate)
    }

    /// Write arbitrary metadata changes for a saved map.
    pub fn update_metadata(
        &self,
        id: Uuid,
        name: Option<&str>,
        description: Option<&str>,
        color: Option<NodeColor>,
    ) -> Result<MindMap> {
        let mut loaded = self.load(id)?;
        if let Some(name) = name {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(AppError::invalid("map name must not be empty"));
            }
            loaded.map.name = trimmed.to_string();
        }
        if let Some(description) = description {
            loaded.map.description = if description.trim().is_empty() {
                None
            } else {
                Some(description.to_string())
            };
        }
        if let Some(color) = color {
            loaded.map.color = color;
        }
        loaded.map.touch();
        self.save(&mut loaded.map)?;
        Ok(loaded.map)
    }

    pub fn set_color(&self, id: Uuid, color: NodeColor) -> Result<MapSummary> {
        let map = self.update_metadata(id, None, None, Some(color))?;
        map.validate()?;
        Ok(MapSummary::from_map(&map, self.map_path(id)))
    }

    /// Persist an imported map under a fresh id. The caller is responsible for
    /// validating and regenerating ids, but this method validates again.
    pub fn save_imported(&self, mut map: MindMap) -> Result<MindMap> {
        map.regenerate_ids();
        map.created_at = Utc::now();
        map.updated_at = map.created_at;
        map.validate()?;
        self.save(&mut map)?;
        Ok(map)
    }

    pub fn backups_for(&self, id: Uuid) -> Vec<PathBuf> {
        let prefix = format!("{id}-");
        let Ok(entries) = fs::read_dir(&self.paths.backups_dir) else {
            return Vec::new();
        };
        let mut paths = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.starts_with(&prefix) && name.ends_with(".json") {
                paths.push(path);
            }
        }
        // Timestamped filenames sort chronologically.
        paths.sort();
        paths.reverse();
        paths
    }

    fn backup_existing(&self, path: &Path, id: Uuid) -> Result<PathBuf> {
        fs::create_dir_all(&self.paths.backups_dir)?;
        let timestamp = Utc::now().format("%Y%m%dT%H%M%S%.3fZ");
        let mut backup = self
            .paths
            .backups_dir
            .join(format!("{id}-{timestamp}.json"));
        let mut counter = 1;
        while backup.exists() {
            backup = self
                .paths
                .backups_dir
                .join(format!("{id}-{timestamp}-{counter}.json"));
            counter += 1;
        }
        fs::copy(path, &backup)?;
        self.prune_backups(id);
        Ok(backup)
    }

    fn prune_backups(&self, id: Uuid) {
        let backups = self.backups_for(id);
        for path in backups.into_iter().skip(self.backup_retention) {
            let _ = fs::remove_file(path);
        }
    }

    /// Write a map rendered elsewhere (e.g. a recovered copy) at `path`.
    pub fn write_raw(&self, map: &MindMap, path: &Path) -> Result<()> {
        save_map_file(map, path)
    }

    /// Read the raw bytes of a broken map for e.g. manual recovery.
    pub fn read_raw(&self, path: &Path) -> Result<Vec<u8>> {
        Ok(fs::read(path)?)
    }

    pub fn count_summaries(&self) -> Result<usize> {
        Ok(self.valid_summaries()?.len())
    }

    pub fn color_for_new_map(&self, index: usize) -> NodeColor {
        let palette = [
            crate::domain::NamedColor::Cyan,
            crate::domain::NamedColor::Blue,
            crate::domain::NamedColor::Green,
            crate::domain::NamedColor::Orange,
            crate::domain::NamedColor::Purple,
            crate::domain::NamedColor::Magenta,
            crate::domain::NamedColor::Yellow,
            crate::domain::NamedColor::Red,
        ];
        NodeColor::Named(palette[index % palette.len()])
    }

    /// Write a map to an arbitrary path (used by export tests/tools).
    pub fn save_to_path(&self, map: &MindMap, path: &Path) -> Result<()> {
        map.validate()?;
        let rendered = MapFile::new(map.clone()).to_json()?;
        atomic_write(path, rendered.as_bytes())
    }

    pub fn load_from_path(&self, path: &Path) -> Result<MindMap> {
        load_map_file(path)
    }

    pub fn map_color_rgb(&self, color: NodeColor) -> Rgb {
        color.rgb()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::NamedColor;
    use tempfile::TempDir;

    fn store() -> (TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::for_data_dir(dir.path().to_path_buf());
        (dir, Store::new(paths, 3))
    }

    fn sample(store: &Store, name: &str) -> MindMap {
        let mut map = MindMap::new(name);
        let root = map.root_id;
        let child = map.add_child_direct(root, "Child").unwrap();
        map.set_description(child, Some("A description".into()));
        map.nodes.get_mut(&child).unwrap().collapsed = true;
        store.save(&mut map).unwrap();
        map
    }

    #[test]
    fn saves_lists_and_loads() {
        let (_dir, store) = store();
        let map = sample(&store, "Alpha");
        let entries = store.list_entries().unwrap();
        assert_eq!(entries.len(), 1);
        let MapEntry::Valid(summary) = &entries[0] else {
            panic!("expected valid")
        };
        assert_eq!(summary.name, "Alpha");
        assert_eq!(summary.node_count, 2);
        assert_eq!(summary.description.as_deref(), None);
        let loaded = store.load(map.id).unwrap();
        assert_eq!(loaded.map.name, "Alpha");
        assert!(loaded.recovered_from.is_none());
    }

    #[test]
    fn recent_colors_keep_only_the_newest_distinct_combinations() {
        let (_dir, store) = store();
        let styles: Vec<_> = (0..=RECENT_COLOR_LIMIT)
            .map(|r| NodeStyle {
                background: Some(NodeColor::Rgb {
                    r: r as u8,
                    g: 0,
                    b: 0,
                }),
                ..NodeStyle::default()
            })
            .collect();
        let changes: Vec<_> = styles.iter().map(|style| (Uuid::new_v4(), style)).collect();
        store.remember_node_colors(&changes).unwrap();
        let mut recent = store.recent_colors().unwrap();
        assert_eq!(recent.len(), RECENT_COLOR_LIMIT);
        assert_eq!(recent.first(), styles.last());
        assert_eq!(recent.last(), styles.get(1));
        store
            .remember_node_colors(&[(changes[RECENT_COLOR_LIMIT].0, &NodeStyle::default())])
            .unwrap();
        recent.remove(0);
        assert_eq!(store.recent_colors().unwrap(), recent);
    }

    #[test]
    fn resolves_exact_and_partial_names() {
        let (_dir, store) = store();
        let alpha = sample(&store, "Project Alpha");
        let beta = sample(&store, "Project Beta");
        assert_eq!(store.resolve("Project Beta").unwrap().id, beta.id);
        assert_eq!(store.resolve("alpha").unwrap().id, alpha.id);
        let err = store.resolve("Project").unwrap_err().to_string();
        assert!(err.contains("ambiguous"));
        assert!(store.resolve("missing").is_err());
    }

    #[test]
    fn backs_up_previous_revision_and_prunes() {
        let (_dir, store) = store();
        let mut map = sample(&store, "Backup");
        for index in 0..5 {
            map.name = format!("Backup {index}");
            store.save(&mut map).unwrap();
        }
        let backups = store.backups_for(map.id);
        assert_eq!(backups.len(), 3);
    }

    #[test]
    fn corrupt_map_does_not_break_listing() {
        let (_dir, store) = store();
        let good = sample(&store, "Good");
        fs::write(store.paths.maps_dir.join("broken.json"), "{not valid").unwrap();
        let entries = store.list_entries().unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries
            .iter()
            .any(|entry| matches!(entry, MapEntry::Broken(_))));
        assert!(entries.iter().any(|entry| entry.id() == Some(good.id)));
        assert!(store.load(good.id).is_ok());
    }

    #[test]
    fn recovers_from_backup_when_primary_is_corrupt() {
        let (_dir, store) = store();
        let mut map = sample(&store, "Recover");
        map.name = "Changed".into();
        store.save(&mut map).unwrap();
        let primary = store.map_path(map.id);
        fs::write(&primary, "{broken").unwrap();
        let loaded = store.load(map.id).unwrap();
        assert!(loaded.recovered_from.is_some());
        assert!(loaded.warning.is_some());
        assert_eq!(loaded.map.name, "Recover");
    }

    #[test]
    fn recovers_from_interrupted_temp_write() {
        let (_dir, store) = store();
        let mut map = sample(&store, "Temp");
        let primary = store.map_path(map.id);
        let temp = temp_sibling(&primary);
        let rendered = MapFile::new(map.clone()).to_json().unwrap();
        fs::write(&temp, rendered).unwrap();
        fs::remove_file(&primary).unwrap();
        let loaded = store.load(map.id).unwrap();
        assert_eq!(loaded.recovered_from, Some(temp));
        assert_eq!(loaded.map.name, "Temp");
        map.name = "Still Temp".into();
    }

    #[test]
    fn duplicate_has_fresh_ids_and_name() {
        let (_dir, store) = store();
        let original = sample(&store, "Original");
        let copy = store.duplicate(original.id).unwrap();
        assert_ne!(copy.id, original.id);
        assert!(copy.name.starts_with("Original copy"));
        copy.validate().unwrap();
        for id in copy.nodes.keys() {
            assert!(!original.nodes.contains_key(id));
        }
        assert_eq!(store.valid_summaries().unwrap().len(), 2);
    }

    #[test]
    fn delete_removes_only_that_map() {
        let (_dir, store) = store();
        let first = sample(&store, "First");
        let second = sample(&store, "Second");
        store.delete(first.id).unwrap();
        let entries = store.valid_summaries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, second.id);
    }

    #[test]
    fn metadata_update_persists() {
        let (_dir, store) = store();
        let map = sample(&store, "Before");
        store
            .update_metadata(
                map.id,
                Some("After"),
                Some("desc"),
                Some(NodeColor::Named(NamedColor::Green)),
            )
            .unwrap();
        let loaded = store.load(map.id).unwrap();
        assert_eq!(loaded.map.name, "After");
        assert_eq!(loaded.map.description.as_deref(), Some("desc"));
        assert_eq!(loaded.map.color, NodeColor::Named(NamedColor::Green));
    }

    #[test]
    fn imported_map_gets_new_identity() {
        let (_dir, store) = store();
        let mut original = MindMap::new("Import me");
        let imported = store.save_imported(original.clone()).unwrap();
        assert_ne!(imported.id, original.id);
        for id in imported.nodes.keys() {
            assert!(!original.nodes.contains_key(id));
        }
        original.name = "x".into();
    }

    #[test]
    fn summary_sorted_by_updated_time() {
        let (_dir, store) = store();
        let first = sample(&store, "First");
        std::thread::sleep(std::time::Duration::from_millis(5));
        sample(&store, "Second");
        std::thread::sleep(std::time::Duration::from_millis(5));
        let mut first_map = store.load(first.id).unwrap().map;
        first_map.touch();
        store.save(&mut first_map).unwrap();
        let summaries = store.valid_summaries().unwrap();
        assert_eq!(summaries[0].name, "First");
    }
}
