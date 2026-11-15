//! Port of `frontend/src/ts/test/pace-caret.ts`: the pace caret's state machine.
//!
//! Upstream drives a DOM caret and a `setTimeout` chain. Here every step is
//! returned as data ([`PaceCaretStep`]): the caller moves its caret to
//! `(word_index, letter_index)` over `duration` ms and, after `timeout_ms`,
//! calls [`PaceCaret::on_timeout`] with the step's `generation` and
//! `next_expected_step_end`. Upstream's `settings !== currentSettings` identity
//! check becomes the generation counter, bumped whenever settings are replaced.

use std::collections::HashMap;

use crate::config::{Config, Mode, PaceCaret as PaceCaretMode};
use crate::js::{js_len, math_round};
use crate::words::test_words::Words;

/// The speeds `init` may pick from. Upstream fetches only the one that the
/// `paceCaret` setting needs, so the caller only has to fill that one.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PaceSources {
    /// `getLocalPB(...)?.wpm` (`None` when there is no PB).
    pub pb_wpm: Option<f64>,
    /// `getActiveTagsPB(...)`.
    pub tag_pb_wpm: f64,
    /// `getUserAverage10Once(...).wpm` (unrounded; `init` rounds it).
    pub average10_wpm: f64,
    /// `getUserDailyBestOnce(...).wpm` (unrounded; `init` rounds it).
    pub daily_best_wpm: f64,
}

/// Upstream's `Settings` (minus the timeout handle, which the caller owns).
#[derive(Debug, Clone, PartialEq)]
pub struct PaceCaretSettings {
    pub wpm: f64,
    pub cps: f64,
    pub spc: f64,
    pub correction: i64,
    pub current_word_index: i64,
    pub current_letter_index: i64,
    /// `wordsStatus`: `true` entries only (`undefined` is a missing key).
    pub words_status: HashMap<usize, bool>,
}

/// Per-update context that upstream reads from global state.
#[derive(Debug, Clone, Copy)]
pub struct UpdateContext<'a> {
    pub words: &'a Words,
    pub is_test_active: bool,
    pub is_test_finished: bool,
    pub blind_mode: bool,
    /// `performance.now()`.
    pub now: f64,
}

/// What one `update` asks the renderer to do.
#[derive(Debug, Clone, PartialEq)]
pub struct PaceCaretStep {
    /// `caret.show()` was called because the caret was hidden. The caller
    /// tracks visibility; this is `true` when the step should make it visible.
    pub show: bool,
    /// `caret.hide()` was called (pace caret ran out of words). The `goTo`
    /// below is still issued upstream, on the now-hidden caret.
    pub hide: bool,
    /// `caret.goTo({ wordIndex, letterIndex, animate: true, ... })`.
    pub word_index: i64,
    pub letter_index: i64,
    /// Animation duration (linear easing). May be negative, as upstream.
    pub duration: f64,
    /// `setTimeout` delay: `Math.max(0, duration)`.
    pub timeout_ms: f64,
    /// Argument for the next `update` when the timeout fires.
    pub next_expected_step_end: f64,
    /// Settings identity at scheduling time; pass back to `on_timeout`.
    pub generation: u64,
}

/// Module state of `pace-caret.ts`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaceCaret {
    start_timestamp: f64,
    settings: Option<PaceCaretSettings>,
    last_test_wpm: f64,
    generation: u64,
}

impl PaceCaret {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn settings(&self) -> Option<&PaceCaretSettings> {
        self.settings.as_ref()
    }

    pub fn last_test_wpm(&self) -> f64 {
        self.last_test_wpm
    }

    pub fn start_timestamp(&self) -> f64 {
        self.start_timestamp
    }

    /// Current settings identity (changes whenever `settings` is replaced).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn set_settings(&mut self, settings: Option<PaceCaretSettings>) {
        self.settings = settings;
        self.generation += 1;
    }

    /// `setLastTestWpm`.
    pub fn set_last_test_wpm(&mut self, wpm: f64, is_pace_repeat: bool) {
        if !is_pace_repeat || (is_pace_repeat && wpm > self.last_test_wpm) {
            self.last_test_wpm = wpm;
        }
    }

    /// `resetCaretPosition`: `true` when the caller should hide the caret,
    /// stop its animations, clear margins and move it (unanimated) to (0, 0).
    pub fn reset_caret_position(config: &Config, is_pace_repeat: bool) -> bool {
        if config.pace_caret == PaceCaretMode::Off && !is_pace_repeat {
            return false;
        }
        if config.mode == Mode::Zen {
            return false;
        }
        true
    }

    /// `init` (the caller hides the caret first). Returns the value passed to
    /// `setPaceCaretWpm` (`None` for `undefined`).
    pub fn init(&mut self, config: &Config, is_pace_repeat: bool, sources: &PaceSources) -> Option<f64> {
        let mut wpm = 0.0;
        match config.pace_caret {
            PaceCaretMode::Pb => wpm = sources.pb_wpm.unwrap_or(0.0),
            PaceCaretMode::TagPb => wpm = sources.tag_pb_wpm,
            PaceCaretMode::Average => wpm = math_round(sources.average10_wpm),
            PaceCaretMode::Daily => wpm = math_round(sources.daily_best_wpm),
            PaceCaretMode::Custom => wpm = config.pace_caret_custom_speed,
            PaceCaretMode::Last | PaceCaretMode::Off => {
                if config.pace_caret == PaceCaretMode::Last || is_pace_repeat {
                    wpm = self.last_test_wpm;
                }
            }
        }
        if wpm < 1.0 || wpm.is_nan() {
            self.set_settings(None);
            return None;
        }

        let characters = wpm * 5.0;
        let cps = characters / 60.0; // characters per step
        let spc = 60.0 / characters; // seconds per character

        self.set_settings(Some(PaceCaretSettings {
            wpm,
            cps,
            spc,
            correction: 0,
            current_word_index: 0,
            current_letter_index: 0,
            words_status: HashMap::new(),
        }));
        Some(wpm)
    }

    /// `update(expectedStepEnd)`. `caret_hidden` is `caret?.isHidden()`.
    /// Returns `None` when upstream returns early.
    pub fn update(&mut self, expected_step_end: f64, caret_hidden: bool, ctx: &UpdateContext<'_>) -> Option<PaceCaretStep> {
        if self.settings.is_none() || !ctx.is_test_active || ctx.is_test_finished {
            return None;
        }
        let generation = self.generation;

        // `currentSettings` keeps referring to the object even if
        // incrementLetterIndex drops it from module state.
        let (current, out_of_words) = {
            let s = self.settings.as_mut().expect("checked above");
            let ok = increment_letter_index(s, ctx.words, ctx.blind_mode);
            (s.clone(), !ok)
        };
        if out_of_words {
            // "pace caret out of words"
            self.set_settings(None);
        }

        let absolute_step_end = self.start_timestamp + expected_step_end;
        let duration = absolute_step_end - ctx.now;

        Some(PaceCaretStep {
            show: caret_hidden,
            hide: out_of_words,
            word_index: current.current_word_index,
            letter_index: current.current_letter_index,
            duration,
            timeout_ms: duration.max(0.0),
            next_expected_step_end: expected_step_end + current.spc * 1000.0,
            generation,
        })
    }

    /// The scheduled `setTimeout` callback: a no-op (`None`) if settings were
    /// replaced since the step was scheduled.
    pub fn on_timeout(
        &mut self,
        generation: u64,
        next_expected_step_end: f64,
        caret_hidden: bool,
        ctx: &UpdateContext<'_>,
    ) -> Option<PaceCaretStep> {
        if generation != self.generation {
            return None;
        }
        self.update(next_expected_step_end, caret_hidden, ctx)
    }

    /// `reset` (the caller clears its pending timeout).
    pub fn reset(&mut self) {
        self.set_settings(None);
        self.start_timestamp = 0.0;
    }

    /// `handleSpace(correct, currentWord)`. `current_word` is the active
    /// word's `textWithCommit` (or `""`).
    pub fn handle_space(&mut self, correct: bool, current_word: &str, active_word_index: usize, blind_mode: bool) {
        let Some(s) = self.settings.as_mut() else { return };
        let len = js_len(current_word) as i64;
        if correct {
            if s.words_status.get(&active_word_index) == Some(&true) && !blind_mode {
                s.words_status.remove(&active_word_index);
                s.correction -= len;
            }
        } else if !s.words_status.contains_key(&active_word_index) && !blind_mode {
            s.words_status.insert(active_word_index, true);
            s.correction += len;
        }
    }

    /// `start`: records `now` and runs the first `update(spc * 1000)`.
    pub fn start(&mut self, caret_hidden: bool, ctx: &UpdateContext<'_>) -> Option<PaceCaretStep> {
        self.start_timestamp = ctx.now;
        let spc = self.settings.as_ref().map_or(0.0, |s| s.spc);
        self.update(spc * 1000.0, caret_hidden, ctx)
    }
}

/// `TestWords.words.get(i)!.text.length`; `None` where upstream throws.
fn word_len(words: &Words, i: i64) -> Option<i64> {
    if i < 0 {
        return None;
    }
    words.get(i as usize).map(|w| js_len(&w.text) as i64)
}

/// `incrementLetterIndex`. Returns `false` where upstream throws ("out of
/// words"); mutations made before that point are kept, as upstream.
fn increment_letter_index(s: &mut PaceCaretSettings, words: &Words, blind_mode: bool) -> bool {
    let Some(len) = word_len(words, s.current_word_index) else { return false };
    if s.current_letter_index >= len {
        // go to the next word
        s.current_letter_index = -1;
        s.current_word_index += 1;
    }
    s.current_letter_index += 1;

    if !blind_mode {
        if s.correction < 0 {
            while s.correction < 0 {
                s.current_letter_index -= 1;
                if s.current_letter_index <= -1 {
                    // go to the previous word
                    let Some(prev) = word_len(words, s.current_word_index - 1) else { return false };
                    s.current_letter_index = prev;
                    s.current_word_index -= 1;
                }
                s.correction += 1;
            }
        } else if s.correction > 0 {
            while s.correction > 0 {
                s.current_letter_index += 1;
                let Some(len) = word_len(words, s.current_word_index) else { return false };
                if s.current_letter_index >= len + 1 {
                    // go to the next word
                    s.current_letter_index = 0;
                    s.current_word_index += 1;
                }
                s.correction -= 1;
            }
        }
    }
    true
}
