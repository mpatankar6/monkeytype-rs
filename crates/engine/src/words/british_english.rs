//! Port of `frontend/src/ts/test/british-english.ts`, with the replacement
//! table from `frontend/src/ts/constants/british-english.ts` (converted to
//! `data/british_english.json`).

use std::{collections::HashMap, sync::LazyLock};

use serde::Deserialize;

use crate::text::{ascii_ci_eq, capitalize_first_letter_of_each_word, is_js_word_unit, split_non_word_ends};

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Rule {
    Word(String),
    #[serde(rename_all = "camelCase")]
    WithExceptions { british_word: String, except_previous_words: Vec<String> },
}

static REPLACEMENTS: LazyLock<HashMap<String, Rule>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../data/british_english.json")).expect("british_english.json is valid")
});

/// `word.replace(/^[\W]+|[\W]+$/g, "").toLowerCase()`.
fn clean(word: &str) -> String {
    let units: Vec<u16> = word.encode_utf16().collect();
    let start = units.iter().position(|&u| is_js_word_unit(u));
    let Some(start) = start else { return String::new() };
    let end = units.iter().rposition(|&u| is_js_word_unit(u)).map_or(start, |e| e + 1);
    String::from_utf16_lossy(&units[start..end]).to_lowercase()
}

/// `replace(word, previousWord)`. `is_quote_mode` is `Config.mode === "quote"`.
pub fn replace(word: &str, previous_word: Option<&str>, is_quote_mode: bool) -> String {
    // convert American-style double quotes to British-style single quotes
    let word = word.replace('"', "'");

    if word.contains('-') {
        // handles hyphenated words like "cream-colored"
        return word.split('-').map(|w| replace(w, previous_word, is_quote_mode)).collect::<Vec<_>>().join("-");
    }

    let cleaned = clean(&word);
    let Some(rule) = REPLACEMENTS.get(&cleaned) else { return word };
    let (british_word, exceptions): (&str, &[String]) = match rule {
        Rule::Word(w) => (w, &[]),
        Rule::WithExceptions { british_word, except_previous_words } => (british_word, except_previous_words),
    };

    if is_quote_mode && previous_word.is_some_and(|p| exceptions.iter().any(|e| e == p)) {
        return word;
    }

    // RegExp(`^(?:([\W]*)(${cleanedWord})([\W]*))$`, "gi")
    let (lead, middle, trail) = split_non_word_ends(&word);
    if !ascii_ci_eq(&middle, &cleaned) {
        return word;
    }
    let matched = String::from_utf16_lossy(&middle);
    let first: String = matched.chars().next().map(String::from).unwrap_or_default();
    let replaced = if first == first.to_uppercase() {
        if matched == matched.to_uppercase() {
            british_word.to_uppercase()
        } else {
            capitalize_first_letter_of_each_word(british_word)
        }
    } else {
        british_word.to_string()
    };
    format!("{}{}{}", String::from_utf16_lossy(&lead), replaced, String::from_utf16_lossy(&trail))
}

#[cfg(test)]
mod tests {
    use super::replace;

    #[test]
    fn replaces_words() {
        assert_eq!(replace("color", None, false), "colour");
        assert_eq!(replace("Color,", None, false), "Colour,");
        assert_eq!(replace("COLOR", None, false), "COLOUR");
        assert_eq!(replace("\"color\"", None, false), "'colour'");
        assert_eq!(replace("cream-colored", None, false), "cream-coloured");
        assert_eq!(replace("hello", None, false), "hello");
    }

    #[test]
    fn exceptions_only_apply_in_quote_mode() {
        assert_eq!(replace("tire", Some("will"), true), "tire");
        assert_eq!(replace("tire", Some("will"), false), "tyre");
        assert_eq!(replace("tire", None, true), "tyre");
    }
}
