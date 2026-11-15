//! Port of `frontend/src/ts/test/events/helpers.ts`.

use super::types::*;
use crate::js;

pub const KEYS_TO_TRACK: &[&str] = &[
    "NumpadMultiply", "NumpadSubtract", "NumpadAdd", "NumpadDecimal", "NumpadEqual",
    "NumpadDivide", "Numpad0", "Numpad1", "Numpad2", "Numpad3", "Numpad4", "Numpad5",
    "Numpad6", "Numpad7", "Numpad8", "Numpad9", "Backquote", "Digit1", "Digit2", "Digit3",
    "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9", "Digit0", "Minus", "Equal",
    "KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP",
    "BracketLeft", "BracketRight", "Backslash", "KeyA", "KeyS", "KeyD", "KeyF", "KeyG",
    "KeyH", "KeyJ", "KeyK", "KeyL", "Semicolon", "Quote", "IntlBackslash", "KeyZ", "KeyX",
    "KeyC", "KeyV", "KeyB", "KeyN", "KeyM", "Comma", "Period", "Slash", "Space", "Enter",
    "Tab",
    // android (smells) and some keyboards might send no location data
    "NoCode",
];

pub fn is_key_tracked(code: &str) -> bool {
    KEYS_TO_TRACK.contains(&code)
}

/// `getTestEventCode`. `funbox` is the active funbox list from the config.
pub fn get_test_event_code(code: &str, key: &str, funbox: &[String]) -> String {
    if code == "NumpadEnter" && funbox.iter().any(|f| f == "58008") {
        return "Space".into();
    }
    if code.contains("Arrow") && funbox.iter().any(|f| f == "arrows") {
        return "NoCode".into();
    }
    if code.is_empty() || key == "Unidentified" {
        return "NoCode".into();
    }
    code.into()
}

fn is_dropped_last_word_commit(d: &InputEventData) -> bool {
    matches!(
        &d.op,
        InputOp::Insert {
            input_type: InsertInputType::InsertText,
            data,
            last_word: true,
            commits_word: true,
            correct: false,
            ..
        } if data == " "
    )
}

/// `applyInputEvent`.
pub fn apply_input_event(input: &str, event: &InputEventData) -> String {
    match &event.op {
        InputOp::Insert { input_type: InsertInputType::InsertText, data, input_stopped, .. } => {
            if *input_stopped {
                return input.into();
            }
            if is_dropped_last_word_commit(event) {
                // an incorrect word commit on the last word is not counted at all
                return input.into();
            }
            format!("{input}{data}")
        }
        InputOp::Insert {
            input_type: InsertInputType::InsertCompositionText,
            data,
            input_stopped,
            ..
        } => {
            if *input_stopped {
                return input.into();
            }
            format!("{input}{data}")
        }
        InputOp::Delete { input_type: DeleteInputType::DeleteContentBackward, .. } => {
            js::slice_drop_last(input).into()
        }
        InputOp::Delete { input_type: DeleteInputType::DeleteWordBackward, .. } => {
            js::delete_word_backward(input).into()
        }
        _ => input.into(),
    }
}

/// `getInputFromDom`: the input value recorded on the last input event.
pub fn get_input_from_dom<'a, I>(events: I) -> String
where
    I: IntoIterator<Item = &'a TestEventNoMs>,
    I::IntoIter: DoubleEndedIterator,
{
    let Some(last) = events.into_iter().rev().find_map(TestEventNoMs::input) else {
        return String::new();
    };
    if is_dropped_last_word_commit(last) {
        return js::trim_end(&last.input_value).into();
    }
    last.input_value.clone()
}

#[derive(Debug, Clone, PartialEq)]
pub struct InputValueMismatch {
    pub index: usize,
    pub derived: String,
    pub recorded: String,
}

/// `findInputValueMismatches`.
pub fn find_input_value_mismatches(events: &[InputEventData]) -> Vec<InputValueMismatch> {
    let mut mismatches = Vec::new();
    let mut derived = String::new();
    for (i, event) in events.iter().enumerate() {
        derived = apply_input_event(&derived, event);
        if event.input_value != derived {
            mismatches.push(InputValueMismatch {
                index: i,
                derived: derived.clone(),
                recorded: event.input_value.clone(),
            });
        }
    }
    mismatches
}

/// A JS `Map<number, TestEventNoMs[]>`: iterates in first-insertion order.
#[derive(Debug, Clone, Default)]
pub struct EventsPerWord<'a> {
    entries: Vec<(usize, Vec<&'a TestEventNoMs>)>,
    index: std::collections::HashMap<usize, usize>,
}

impl<'a> EventsPerWord<'a> {
    pub fn push(&mut self, word_index: usize, event: &'a TestEventNoMs) {
        match self.index.get(&word_index) {
            Some(&pos) => self.entries[pos].1.push(event),
            None => {
                self.index.insert(word_index, self.entries.len());
                self.entries.push((word_index, vec![event]));
            }
        }
    }

    pub fn get(&self, word_index: usize) -> Option<&[&'a TestEventNoMs]> {
        self.index.get(&word_index).map(|&p| self.entries[p].1.as_slice())
    }

    pub fn iter(&self) -> impl Iterator<Item = (usize, &[&'a TestEventNoMs])> {
        self.entries.iter().map(|(k, v)| (*k, v.as_slice()))
    }

    pub fn keys(&self) -> impl Iterator<Item = usize> + '_ {
        self.entries.iter().map(|(k, _)| *k)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// `getEventsPerWord`.
pub fn get_events_per_word(events: &[TestEventNoMs], test_ms_limit: Option<f64>) -> EventsPerWord<'_> {
    let mut map = EventsPerWord::default();
    for event in events {
        let Some(word_index) = event.data.word_index() else { continue };
        if let Some(limit) = test_ms_limit {
            if event.test_ms > limit {
                break;
            }
        }
        map.push(word_index, event);
    }
    map
}

/// `getEventsForWord`.
pub fn get_events_for_word(events: &[TestEventNoMs], word_index: usize) -> Vec<&TestEventNoMs> {
    events.iter().filter(|e| e.data.word_index() == Some(word_index)).collect()
}
