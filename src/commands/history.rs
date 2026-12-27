//! Undo/redo history built from reversible command batches.

use super::operations::EditCommand;
use crate::domain::{MindMap, NodeStyle};
use crate::error::Result;
use uuid::Uuid;

/// One undoable transaction. Both directions are stored so undo and redo do
/// not have to reconstruct snapshots.
#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub label: String,
    pub undo: Vec<EditCommand>,
    pub redo: Vec<EditCommand>,
}

/// Bounded undo/redo stacks.
#[derive(Debug, Clone)]
pub struct History {
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    limit: usize,
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit,
        }
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
        while self.undo.len() > limit {
            self.undo.remove(0);
        }
        while self.redo.len() > limit {
            self.redo.remove(0);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|entry| entry.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|entry| entry.label.as_str())
    }

    /// The actual styles written by the last successful edit, undo or redo.
    pub(crate) fn last_style_changes(&self, undone: bool) -> Vec<(Uuid, &NodeStyle)> {
        let commands = if undone {
            self.redo.last().map(|entry| &entry.undo)
        } else {
            self.undo.last().map(|entry| &entry.redo)
        };
        commands
            .into_iter()
            .flatten()
            .filter_map(|command| match command {
                EditCommand::SetStyle { id, after, .. } => Some((*id, after)),
                _ => None,
            })
            .collect()
    }

    pub fn record(
        &mut self,
        label: impl Into<String>,
        undo: Vec<EditCommand>,
        redo: Vec<EditCommand>,
    ) {
        if self.limit == 0 || redo.is_empty() {
            return;
        }
        self.undo.push(HistoryEntry {
            label: label.into(),
            undo,
            redo,
        });
        self.redo.clear();
        while self.undo.len() > self.limit {
            self.undo.remove(0);
        }
    }

    pub fn undo(&mut self, map: &mut MindMap) -> Result<Option<String>> {
        let Some(entry) = self.undo.pop() else {
            return Ok(None);
        };
        for command in &entry.undo {
            if let Err(err) = command.apply(map) {
                // Put the entry back; a failed undo should not silently vanish.
                self.undo.push(entry);
                return Err(err);
            }
        }
        let label = entry.label.clone();
        self.redo.push(entry);
        Ok(Some(label))
    }

    pub fn redo(&mut self, map: &mut MindMap) -> Result<Option<String>> {
        let Some(entry) = self.redo.pop() else {
            return Ok(None);
        };
        for command in &entry.redo {
            if let Err(err) = command.apply(map) {
                self.redo.push(entry);
                return Err(err);
            }
        }
        let label = entry.label.clone();
        self.undo.push(entry);
        Ok(Some(label))
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
}

/// Apply a batch as one transaction. If any command fails, previously applied
/// commands in the batch are rolled back and no history entry is stored.
pub fn execute(
    map: &mut MindMap,
    history: &mut History,
    label: impl Into<String>,
    commands: Vec<EditCommand>,
) -> Result<()> {
    if commands.is_empty() {
        return Ok(());
    }
    let mut inverses: Vec<EditCommand> = Vec::with_capacity(commands.len());
    for command in &commands {
        match command.apply(map) {
            Ok(()) => match command.inverse(map) {
                Ok(inverse) => inverses.push(inverse),
                Err(err) => {
                    for inverse in inverses.iter().rev() {
                        let _ = inverse.apply(map);
                    }
                    return Err(err);
                }
            },
            Err(err) => {
                for inverse in inverses.iter().rev() {
                    let _ = inverse.apply(map);
                }
                return Err(err);
            }
        }
    }
    inverses.reverse();
    history.record(label, inverses, commands);
    map.touch();
    Ok(())
}

impl Default for History {
    fn default() -> Self {
        Self::new(100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::operations::{create_child, edit_title};
    use uuid::Uuid;

    fn setup() -> MindMap {
        let mut map = MindMap::new("History");
        let a = map.add_child_direct(map.root_id, "A").unwrap();
        map.add_child_direct(a, "A1").unwrap();
        map
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut map = setup();
        let a = map.children(map.root_id).unwrap()[0];
        let mut history = History::new(10);
        let command = edit_title(&map, a, "First").unwrap().unwrap();
        execute(&mut map, &mut history, "title", vec![command]).unwrap();
        history.undo(&mut map).unwrap();
        assert!(history.can_redo());
        let command = create_child(&map, a, "New", None).unwrap();
        execute(&mut map, &mut history, "create", vec![command]).unwrap();
        assert!(!history.can_redo());
    }

    #[test]
    fn limit_trims_oldest_entries() {
        let mut map = setup();
        let root = map.root_id;
        let mut history = History::new(2);
        for index in 0..4 {
            let command = create_child(&map, root, &format!("n{index}"), None).unwrap();
            execute(&mut map, &mut history, "create", vec![command]).unwrap();
        }
        assert_eq!(history.undo_len(), 2);
        while history.can_undo() {
            history.undo(&mut map).unwrap();
        }
        // Setup contributes three nodes; only two of the four creations were
        // undone because the older entries were trimmed.
        assert_eq!(map.node_count(), 5);
    }

    #[test]
    fn zero_limit_disables_history() {
        let mut map = setup();
        let root = map.root_id;
        let mut history = History::new(0);
        let command = create_child(&map, root, "x", None).unwrap();
        execute(&mut map, &mut history, "x", vec![command]).unwrap();
        assert!(!history.can_undo());
    }

    #[test]
    fn failed_batch_leaves_history_untouched() {
        let mut map = setup();
        let node = map.children(map.root_id).unwrap()[0];
        let mut history = History::new(10);
        let command = create_child(&map, node, "ok", None).unwrap();
        let mut invalid = create_child(&map, node, "bad", None).unwrap();
        if let crate::commands::operations::EditCommand::CreateNode { node, .. } = &mut invalid {
            node.id = map.root_id;
        }
        let err = execute(&mut map, &mut history, "batch", vec![command, invalid]);
        assert!(err.is_err());
        assert!(!history.can_undo());
        assert_eq!(map.children(node).unwrap().len(), 1);
    }

    #[test]
    fn undo_of_missing_node_returns_error() {
        let mut map = setup();
        let a = map.children(map.root_id).unwrap()[0];
        let mut history = History::new(10);
        let command = edit_title(&map, a, "New").unwrap().unwrap();
        execute(&mut map, &mut history, "title", vec![command]).unwrap();
        let bogus = Uuid::new_v4();
        map.nodes.remove(&a);
        map.nodes
            .get_mut(&map.root_id)
            .unwrap()
            .children
            .retain(|id| *id != a);
        let err = history.undo(&mut map);
        assert!(err.is_err());
        assert!(history.can_undo());
        let _ = bogus;
    }
}
