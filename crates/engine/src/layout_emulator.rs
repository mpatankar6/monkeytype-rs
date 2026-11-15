//! Port of `frontend/src/ts/test/layout-emulator.ts`: typing with an emulated
//! keyboard layout, from `event.code` plus shift / caps lock / AltGr state.
//!
//! Upstream fetches the active layout itself and reads caps lock and the user
//! agent from the browser; here they are parameters.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// `LayoutObject` (`packages/schemas/src/layouts.ts`), the shape of
/// `frontend/static/layouts/*.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayoutObject {
    pub keymap_show_top_row: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix_show_right_column: Option<bool>,
    #[serde(rename = "type")]
    pub layout_type: LayoutType,
    pub keys: LayoutKeys,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutType {
    Ansi,
    Iso,
    /// Not in the schema, but handled by `getCharFromEvent`.
    Matrix,
}

/// Each key is its legends: `[normal, shifted, altGr, altGr+shift]` (1–4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutKeys {
    pub row1: Vec<Vec<String>>,
    pub row2: Vec<Vec<String>>,
    pub row3: Vec<Vec<String>>,
    pub row4: Vec<Vec<String>>,
    pub row5: Vec<Vec<String>>,
}

/// The parts of a `KeyboardEvent` the emulator reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent<'a> {
    pub code: &'a str,
    pub key: &'a str,
    pub shift_key: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEventType {
    KeyDown,
    KeyUp,
    /// Any other `event.type`.
    Other,
}

const ANSI_CODES: &[&str] = &[
    "Backquote", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9",
    "Digit0", "Minus", "Equal", "KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO",
    "KeyP", "BracketLeft", "BracketRight", "Backslash", "KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH",
    "KeyJ", "KeyK", "KeyL", "Semicolon", "Quote", "KeyZ", "KeyX", "KeyC", "KeyV", "KeyB", "KeyN", "KeyM",
    "Comma", "Period", "Slash", "Space",
];

const ISO_CODES: &[&str] = &[
    "Backquote", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9",
    "Digit0", "Minus", "Equal", "KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO",
    "KeyP", "BracketLeft", "BracketRight", "KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH", "KeyJ", "KeyK",
    "KeyL", "Semicolon", "Quote", "Backslash", "IntlBackslash", "KeyZ", "KeyX", "KeyC", "KeyV", "KeyB",
    "KeyN", "KeyM", "Comma", "Period", "Slash", "Space",
];

/// Upstream's matrix list is identical to the ANSI one.
const MATRIX_CODES: &[&str] = ANSI_CODES;

/// `/\p{P}/u`.
static IS_PUNCTUATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{P}").expect("valid regex"));

/// Module state of `layout-emulator.ts` (`isAltGrPressed`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayoutEmulator {
    is_alt_gr_pressed: bool,
}

impl LayoutEmulator {
    pub fn new() -> Self {
        Self::default()
    }

    /// `updateAltGrState`. `is_mac` is `navigator.userAgent.includes("Mac")`.
    pub fn update_alt_gr_state(&mut self, code: &str, event_type: KeyEventType, is_mac: bool) {
        let should_handle_left_alt = code == "AltLeft" && is_mac;
        if code != "AltRight" && !should_handle_left_alt {
            return;
        }
        if event_type == KeyEventType::KeyDown {
            self.is_alt_gr_pressed = true;
        }
        if event_type == KeyEventType::KeyUp {
            self.is_alt_gr_pressed = false;
        }
    }

    /// `getIsAltGrPressed`.
    pub fn get_is_alt_gr_pressed(&self) -> bool {
        self.is_alt_gr_pressed
    }

    /// `getCharFromEvent`, with the input layout already loaded (upstream
    /// returns `null` and shows a notification if loading fails).
    /// `caps_lock_on` is `isCapsLockOn()`.
    pub fn get_char_from_event(&self, event: &KeyEvent<'_>, layout: &LayoutObject, caps_lock_on: bool) -> Option<String> {
        let key_event_codes: &[&str] = match layout.layout_type {
            LayoutType::Ansi => ANSI_CODES,
            LayoutType::Iso => ISO_CODES,
            LayoutType::Matrix => MATRIX_CODES,
        };

        if !key_event_codes.contains(&event.code) {
            return None;
        }

        let keys = &layout.keys;
        let layout_map: Vec<&Vec<String>> =
            keys.row1.iter().chain(&keys.row2).chain(&keys.row3).chain(&keys.row4).chain(&keys.row5).collect();

        let Some(map_index) = key_event_codes.iter().position(|c| *c == event.code) else {
            // unreachable upstream too (checked by `includes` above)
            return if event.code.contains("Numpad") { Some(event.key.to_string()) } else { None };
        };
        let empty = Vec::new();
        let variants = layout_map.get(map_index).copied().unwrap_or(&empty);
        self.emulated_layout_get_variant(event, variants, caps_lock_on)
    }

    /// `emulatedLayoutGetVariant`.
    fn emulated_layout_get_variant(&self, event: &KeyEvent<'_>, key_variants: &[String], caps_lock_on: bool) -> Option<String> {
        let mut is_capitalized = event.shift_key;
        let alt_gr_index = if self.is_alt_gr_pressed && key_variants.len() > 2 { 2 } else { 0 };
        let slice_end = (alt_gr_index + 2).min(key_variants.len());
        let joined: String = key_variants.get(alt_gr_index..slice_end).unwrap_or(&[]).concat();
        let is_not_punctuation = !IS_PUNCTUATION.is_match(&joined);
        if caps_lock_on && is_not_punctuation {
            is_capitalized = !event.shift_key;
        }

        let cap = usize::from(is_capitalized);
        let alt_version = key_variants.get(cap + alt_gr_index).map(String::as_str).unwrap_or("");
        let non_alt_version = key_variants.get(cap).map(String::as_str).unwrap_or("");
        let default_version = key_variants.first();

        if !alt_version.is_empty() {
            Some(alt_version.to_string())
        } else if !non_alt_version.is_empty() {
            Some(non_alt_version.to_string())
        } else {
            default_version.cloned()
        }
    }
}
