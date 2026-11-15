//! Port of `buildWordsHistory` from `frontend/src/ts/test/words-history.ts`:
//! the result screen's input history.

use crate::{
    config::Mode,
    events::{
        stats::{get_corrected_words_history, get_input_history, get_word_burst_history},
        types::{CustomTextLimitMode, EventLog},
    },
    js::js_len,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryLetterState {
    Correct,
    Corrected,
    Incorrect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLetter {
    pub ch: String,
    pub state: Option<HistoryLetterState>,
    pub extra: bool,
    pub extra_corrected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryWord {
    /// What was typed, spaces as underscores.
    pub input: String,
    pub burst: Option<f64>,
    /// Committed with space or newline.
    pub typed: bool,
    pub error: bool,
    pub letters: Vec<HistoryLetter>,
}

fn strip_commit(s: Option<&str>) -> Option<&str> {
    s.map(|s| s.strip_suffix(' ').or_else(|| s.strip_suffix('\n')).unwrap_or(s))
}

fn chars(s: &str) -> Vec<String> {
    s.chars().map(String::from).collect()
}

/// `buildWordLetters`.
fn build_word_letters(
    mode: Mode,
    korean: bool,
    raw_input: Option<&str>,
    raw_corrected: Option<&str>,
    raw_target: Option<&str>,
) -> Vec<HistoryLetter> {
    let input = strip_commit(raw_input);
    let corrected = strip_commit(raw_corrected);
    let target = strip_commit(raw_target);
    let input_chars = chars(input.unwrap_or(""));
    let target_chars = chars(target.unwrap_or(""));
    let corrected_chars = chars(corrected.unwrap_or(""));
    let history_word = if korean { crate::hangul::assemble_str(corrected.unwrap_or("")) } else { corrected.unwrap_or("").to_string() };
    let history_word_len = js_len(&history_word);

    let mut out = Vec::new();
    for c in 0..target_chars.len().max(input_chars.len()) {
        let input_char = input_chars.get(c);
        let target_char = target_chars.get(c);
        let corrected_char = corrected_chars.get(c);
        let extra_corrected =
            c as i64 >= target_chars.len() as i64 - 1 && c + 1 == input_chars.len() && history_word_len > input_chars.len();

        let mut display = input_char.or(target_char).cloned().unwrap_or_default();
        if display == " " {
            display = "_".into();
        }

        let letter = |ch: String, state: Option<HistoryLetterState>, extra: bool, extra_corrected: bool| HistoryLetter {
            ch,
            state,
            extra,
            extra_corrected,
        };
        if mode == Mode::Zen || target_char.is_some() {
            if mode == Mode::Zen || input_char == target_char {
                if corrected_char == input_char || corrected_char.is_none() {
                    out.push(letter(display, Some(HistoryLetterState::Correct), false, extra_corrected));
                } else {
                    out.push(letter(display, Some(HistoryLetterState::Corrected), false, extra_corrected));
                }
            } else if input_char.is_none() {
                out.push(letter(target_char.cloned().unwrap_or_default(), None, false, false));
            } else {
                out.push(letter(target_char.cloned().unwrap_or_default(), Some(HistoryLetterState::Incorrect), false, extra_corrected));
            }
        } else {
            out.push(letter(display, Some(HistoryLetterState::Incorrect), true, false));
        }
    }
    out
}

/// `buildWordsHistory`. `performance_now` resolves `computeBurst`'s fallback.
pub fn build_words_history(
    log: &EventLog,
    custom_limit_mode: CustomTextLimitMode,
    custom_limit_value: u32,
    performance_now: f64,
) -> Vec<HistoryWord> {
    let mode = log.context.mode;
    let input_history = get_input_history(log);
    let burst_history = get_word_burst_history(log, performance_now);
    let corrected_history = get_corrected_words_history(log);
    let is_timed = mode == Mode::Time
        || (mode == Mode::Custom && custom_limit_mode == CustomTextLimitMode::Time)
        || (mode == Mode::Custom && custom_limit_value == 0);

    let mut words = Vec::new();
    let len = input_history.len();
    for i in 0..len + 2 {
        let input = input_history.get(i).map(String::as_str);
        let target = log.context.target_words.get(i).map(String::as_str).unwrap_or("");
        let corrected_owned = corrected_history.get(i).map(|c| {
            if log.context.has_korean { crate::hangul::assemble_str(c) } else { c.clone() }
        });
        let corrected = corrected_owned.as_deref();

        let is_last_word = len > 0 && i == len - 1;
        let partially_correct = target.starts_with(input.unwrap_or(""));
        let show_error = mode != Mode::Zen
            && !(is_last_word && is_timed && partially_correct)
            && input.is_some_and(|s| !s.is_empty());

        let mut attr = input.unwrap_or("").to_string();
        if let Some(c) = corrected.filter(|c| !c.is_empty()) {
            attr = c.to_string();
        }
        if js_len(&attr) >= js_len(target) && (attr.ends_with(' ') || attr.ends_with('\n')) {
            attr.pop();
        }

        words.push(HistoryWord {
            input: attr.replace(' ', "_"),
            burst: burst_history.get(i).copied(),
            typed: input.is_some_and(|s| strip_commit(Some(s)) != Some(s)),
            error: input != Some(target) && show_error,
            letters: build_word_letters(mode, log.context.has_korean, input, corrected, Some(target)),
        });
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_incorrect_extra_and_corrected_letters() {
        let l = build_word_letters(Mode::Words, false, Some("hxllo! "), Some("hello! "), Some("hello "));
        let states: Vec<_> = l.iter().map(|l| (l.ch.as_str(), l.state, l.extra)).collect();
        assert_eq!(states[0], ("h", Some(HistoryLetterState::Correct), false));
        assert_eq!(states[1], ("e", Some(HistoryLetterState::Incorrect), false));
        assert_eq!(states[5], ("!", Some(HistoryLetterState::Incorrect), true));

        let fixed = build_word_letters(Mode::Words, false, Some("hello "), Some("hxllo "), Some("hello "));
        assert_eq!(fixed[1].state, Some(HistoryLetterState::Corrected));

        let short = build_word_letters(Mode::Words, false, Some("he"), None, Some("hello "));
        assert_eq!(short[2].state, None);
        assert_eq!(short[2].ch, "l");
    }
}
