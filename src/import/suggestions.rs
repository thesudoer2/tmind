//! Directory-local path completion for the import prompt.

use super::ImportFormat;
use directories::BaseDirs;
use std::fs;
use std::path::PathBuf;

pub(crate) fn resolve(text: &str) -> PathBuf {
    if let Some(base) = BaseDirs::new() {
        if text == "~" {
            return base.home_dir().to_owned();
        }
        if let Some(rest) = text.strip_prefix("~/") {
            return base.home_dir().join(rest.trim_start_matches('/'));
        }
    }
    PathBuf::from(text)
}

#[derive(Debug, Default)]
pub(crate) struct Suggestions {
    prefix: Option<String>,
    entries: Vec<String>,
    matches: Vec<usize>,
    pub selected: Option<usize>,
    pub error: Option<String>,
}

impl Suggestions {
    pub fn update(&mut self, text: &str) {
        let split = text.rfind('/').map_or(0, |i| i + 1);
        let (prefix, query) = text.split_at(split);
        // Read a directory once while the user edits its final path component.
        if self.prefix.as_deref() != Some(prefix) {
            self.prefix = Some(prefix.to_owned());
            let dir = resolve(if prefix.is_empty() { "." } else { prefix });
            self.entries.clear();
            self.error = None;
            match fs::read_dir(&dir) {
                Ok(entries) => {
                    for entry in entries.flatten() {
                        let Ok(mut name) = entry.file_name().into_string() else {
                            continue;
                        };
                        if name.chars().any(char::is_control) {
                            continue;
                        }
                        let path = entry.path();
                        if path.is_dir() {
                            name.push('/');
                        } else if !path.is_file() || ImportFormat::from_path(&path).is_none() {
                            continue;
                        }
                        self.entries.push(name);
                    }
                    self.entries.sort_unstable();
                }
                Err(err) => self.error = Some(format!("{}: {err}", dir.display())),
            }
        }

        self.selected = None;
        let query = query.to_lowercase();
        let mut ranked = Vec::new();
        for (index, name) in self.entries.iter().enumerate() {
            if name.starts_with('.') && !query.starts_with('.') {
                continue;
            }
            if let Some(score) = score(&name.to_lowercase(), &query) {
                ranked.push((score, index));
            }
        }
        ranked.sort_unstable();
        self.matches = ranked.into_iter().map(|(_, index)| index).collect();
    }

    pub fn len(&self) -> usize {
        self.matches.len()
    }

    pub fn name(&self, index: usize) -> Option<&str> {
        self.matches.get(index).map(|&i| self.entries[i].as_str())
    }

    pub fn complete(&self, index: usize) -> Option<String> {
        let prefix = self.prefix.as_deref()?;
        self.name(index).map(|name| format!("{prefix}{name}"))
    }

    pub fn step(&mut self, down: bool) {
        if self.matches.is_empty() {
            return;
        }
        let last = self.len() - 1;
        self.selected = Some(if down {
            self.selected.map_or(0, |i| (i + 1).min(last))
        } else {
            self.selected.map_or(last, |i| i.saturating_sub(1))
        });
    }
}

// Exact names, prefixes and substrings precede ordered, non-contiguous matches.
fn score(name: &str, query: &str) -> Option<(u8, usize)> {
    if name == query {
        return Some((0, 0));
    }
    if let Some(start) = name.find(query) {
        return Some((1, start));
    }
    let mut chars = name.chars();
    let mut gaps = 0;
    for wanted in query.chars() {
        gaps += chars.position(|ch| ch == wanted)?;
    }
    Some((2, gaps))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prioritizes_exact_and_contiguous_matches_and_hides_dotfiles() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "notes.md",
            "notes.md.txt",
            "a-notes.md",
            "n-o-t-e-s.md",
            ".notes.md",
        ] {
            fs::write(dir.path().join(name), "").unwrap();
        }
        let mut files = Suggestions::default();
        let prefix = format!("{}/", dir.path().display());
        files.update(&format!("{prefix}NOTES.md"));
        assert_eq!(files.len(), 4);
        assert_eq!(files.name(0), Some("notes.md"));
        assert_eq!(files.name(1), Some("notes.md.txt"));
        assert_eq!(files.name(2), Some("a-notes.md"));
        assert_eq!(files.name(3), Some("n-o-t-e-s.md"));
        files.step(false);
        assert_eq!(files.selected, Some(3));
        files.update(&format!("{prefix}.n"));
        assert_eq!(files.name(0), Some(".notes.md"));
        assert_eq!(files.selected, None);
        files.update(&format!("{prefix}missing/"));
        assert!(files.error.is_some());
        assert_eq!(files.len(), 0);
    }
}
