//! Keyboard event helpers shared by every interactive mode.

use super::keymap::{KeyCombo, Keymap, Lookup};
use crate::layout::Direction;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// Printable character typed with no shortcuts held.
pub fn typed_char(event: KeyEvent) -> Option<char> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    if event
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::META)
    {
        return None;
    }
    match event.code {
        KeyCode::Char(ch) if !ch.is_control() => Some(ch),
        _ => None,
    }
}

/// True for keys that should never be inserted into text fields.
pub fn is_navigation_key(event: KeyEvent) -> bool {
    matches!(
        event.code,
        KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Delete
            | KeyCode::Backspace
            | KeyCode::Tab
            | KeyCode::BackTab
            | KeyCode::Enter
            | KeyCode::Esc
    )
}

pub fn direction_for(code: KeyCode, modifiers: KeyModifiers) -> Option<Direction> {
    match code {
        KeyCode::Up => Some(Direction::Up),
        KeyCode::Down => Some(Direction::Down),
        KeyCode::Left => Some(Direction::Left),
        KeyCode::Right => Some(Direction::Right),
        KeyCode::Char('k') if modifiers.is_empty() => Some(Direction::Up),
        KeyCode::Char('j') if modifiers.is_empty() => Some(Direction::Down),
        KeyCode::Char('h') if modifiers.is_empty() => Some(Direction::Left),
        KeyCode::Char('l') if modifiers.is_empty() => Some(Direction::Right),
        _ => None,
    }
}

/// Parse a key event into a canonical combo, ignoring release events.
pub fn combo_for(event: KeyEvent) -> Option<KeyCombo> {
    KeyCombo::from_event(event)
}

/// Resolve a sequence, returning an action and whether the input was consumed.
pub fn resolve_sequence(
    keymap: &Keymap,
    sequence: &mut Vec<KeyCombo>,
    combo: KeyCombo,
) -> SequenceResult {
    sequence.push(combo);
    match keymap.lookup(sequence) {
        Lookup::Complete(action) => {
            sequence.clear();
            SequenceResult::Action(action)
        }
        Lookup::Prefix => SequenceResult::Pending,
        Lookup::None => {
            // If a multi-key prefix was pending, retry the latest key on its
            // own so a mistyped prefix does not swallow the next command.
            let pending = sequence.len() > 1;
            sequence.clear();
            if pending {
                sequence.push(combo);
                match keymap.lookup(sequence) {
                    Lookup::Complete(action) => {
                        sequence.clear();
                        SequenceResult::Action(action)
                    }
                    Lookup::Prefix => SequenceResult::Pending,
                    Lookup::None => {
                        sequence.clear();
                        SequenceResult::None
                    }
                }
            } else {
                SequenceResult::None
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SequenceResult {
    Action(super::keymap::Action),
    Pending,
    None,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::input::Keymaps;

    #[test]
    fn typed_chars_ignore_shortcuts() {
        assert_eq!(
            typed_char(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
            Some('x')
        );
        assert_eq!(
            typed_char(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL)),
            None
        );
        assert_eq!(
            typed_char(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            None
        );
    }

    #[test]
    fn sequence_resolution_handles_prefixes() {
        let keymaps = Keymaps::build(&Config::default());
        let mut sequence = Vec::new();
        let z = combo_for(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE)).unwrap();
        let c = combo_for(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE)).unwrap();
        assert_eq!(
            resolve_sequence(&keymaps.editor, &mut sequence, z),
            SequenceResult::Pending
        );
        assert_eq!(
            resolve_sequence(&keymaps.editor, &mut sequence, c),
            SequenceResult::Action(super::super::keymap::Action::FoldSubtree)
        );
        assert!(sequence.is_empty());
    }

    #[test]
    fn failed_prefix_retries_latest_key() {
        let keymaps = Keymaps::build(&Config::default());
        let mut sequence = Vec::new();
        let z = combo_for(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE)).unwrap();
        let j = combo_for(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE)).unwrap();
        assert_eq!(
            resolve_sequence(&keymaps.editor, &mut sequence, z),
            SequenceResult::Pending
        );
        assert_eq!(
            resolve_sequence(&keymaps.editor, &mut sequence, j),
            SequenceResult::Action(super::super::keymap::Action::Down)
        );
        assert!(sequence.is_empty());
    }
}
