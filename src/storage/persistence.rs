//! On-disk map format and atomic persistence helpers.

use crate::domain::MindMap;
use crate::error::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Current storage schema version. New maps are always written with this
/// version; older versions are migrated on read.
pub const SCHEMA_VERSION: u32 = 1;

/// The on-disk envelope keeps room for future migrations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapFile {
    pub schema_version: u32,
    pub map: MindMap,
}

impl MapFile {
    pub fn new(map: MindMap) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            map,
        }
    }

    pub fn to_json(&self) -> Result<String> {
        let mut rendered = serde_json::to_string_pretty(self)?;
        rendered.push('\n');
        Ok(rendered)
    }

    /// Parse a map file, accepting both the current envelope and legacy bare
    /// `MindMap` JSON objects.
    pub fn parse(contents: &str) -> Result<MindMap> {
        #[derive(Deserialize)]
        struct VersionProbe {
            #[serde(default)]
            schema_version: Option<u32>,
            #[serde(default, rename = "map")]
            _map: Option<serde_json::Value>,
        }
        let value: serde_json::Value = serde_json::from_str(contents)?;
        if let Some(object) = value.as_object() {
            if object.contains_key("map") {
                let probe: VersionProbe = serde_json::from_value(value.clone())?;
                let version = probe.schema_version.unwrap_or(0);
                if version > SCHEMA_VERSION {
                    return Err(AppError::invalid(format!(
                        "unsupported map schema version {version} (this build supports up to {SCHEMA_VERSION})"
                    )));
                }
                let envelope: MapFile = serde_json::from_value(value)?;
                return Ok(envelope.map);
            }
            if object.contains_key("nodes") && object.contains_key("root_id") {
                // Legacy bare map.
                let map: MindMap = serde_json::from_value(value)?;
                return Ok(map);
            }
        }
        Err(AppError::invalid(
            "JSON does not look like a mind map (missing map envelope or nodes)",
        ))
    }
}

/// Write UTF-8 text to `path` atomically using a sibling temporary file.
pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let temp = temp_sibling(path);
    {
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&temp)?;
        file.write_all(contents)?;
        file.sync_all()?;
    }
    if let Err(err) = fs::rename(&temp, path) {
        // Leave the temp file in place: it is a recovery source.
        return Err(err.into());
    }
    // Best-effort directory sync so the rename survives a crash.
    if let Some(parent) = path.parent() {
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    Ok(())
}

pub fn temp_sibling(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Load and validate a map from a specific file.
pub fn load_map_file(path: &Path) -> Result<MindMap> {
    let contents = fs::read_to_string(path)?;
    let map = MapFile::parse(&contents)?;
    map.validate()?;
    Ok(map)
}

/// Save a map at a specific path atomically, validating first.
pub fn save_map_file(map: &MindMap, path: &Path) -> Result<()> {
    map.validate()?;
    let rendered = MapFile::new(map.clone()).to_json()?;
    atomic_write(path, rendered.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> MindMap {
        let mut map = MindMap::new("Atomic");
        let root = map.root_id;
        let child = map.add_child_direct(root, "Child").unwrap();
        map.set_description(child, Some("notes & <xml>".into()));
        map
    }

    #[test]
    fn envelope_round_trips() {
        let mut source = map();
        source.set_collapsed(source.children(source.root_id).unwrap()[0], true);
        let rendered = MapFile::new(source.clone()).to_json().unwrap();
        let loaded = MapFile::parse(&rendered).unwrap();
        assert_eq!(loaded, source);
        loaded.validate().unwrap();
    }

    #[test]
    fn accepts_legacy_bare_map_json() {
        let source = map();
        let json = serde_json::to_string(&source).unwrap();
        let loaded = MapFile::parse(&json).unwrap();
        assert_eq!(loaded.name, "Atomic");
    }

    #[test]
    fn rejects_future_schema_and_garbage() {
        let mut rendered = MapFile::new(map()).to_json().unwrap();
        rendered = rendered.replacen("\"schema_version\": 1", "\"schema_version\": 99", 1);
        let error = MapFile::parse(&rendered).unwrap_err().to_string();
        assert!(error.contains("unsupported"));
        assert!(MapFile::parse("{\"hello\": 1}").is_err());
        assert!(MapFile::parse("not json").is_err());
    }

    #[test]
    fn atomic_file_round_trip_leaves_no_temp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("map.json");
        let map = map();
        save_map_file(&map, &path).unwrap();
        assert!(path.exists());
        assert!(!temp_sibling(&path).exists());
        let loaded = load_map_file(&path).unwrap();
        assert_eq!(loaded, map);
    }

    #[test]
    fn invalid_map_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("map.json");
        let mut map = map();
        let root = map.root_id;
        map.nodes.get_mut(&root).unwrap().parent_id = map.children(root).unwrap().first().copied();
        assert!(save_map_file(&map, &path).is_err());
        assert!(!path.exists());
    }
}
