//! Persistent storage with atomic writes and automatic backups.

pub mod persistence;
pub mod repository;

pub use persistence::{load_map_file, save_map_file, MapFile, SCHEMA_VERSION};
pub use repository::{BrokenMap, LoadedMap, MapEntry, MapSummary, Store};
