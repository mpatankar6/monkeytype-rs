//! Port of `frontend/src/ts/test/practise-words.ts`: building the "practice
//! missed / slow words" custom text, and remembering the settings to revert to.
//!
//! Upstream mutates Config and the custom-text store and shows notifications;
//! here [`PractiseWords::init`] returns all of that as data.

use crate::config::{Config, Mode};
use crate::events::stats::{get_input_history, get_missed_words, get_word_burst_history};
use crate::events::types::{CustomTextLimitMode, EventLog};
use crate::js::math_round;
use crate::words::data::{CustomTextMode, CustomTextSettings};
use crate::words::test_words::Words;

/// The `missed` argument of `init`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missed {
    Off,
    Words,
    Biwords,
}

/// `before`: what to revert to after practising.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Before {
    pub mode: Option<Mode>,
    pub punctuation: Option<bool>,
    pub numbers: Option<bool>,
    pub custom_text: Option<CustomTextSettings>,
}

/// Inputs `init` reads from global state upstream.
#[derive(Debug, Clone, Copy)]
pub struct PractiseInput<'a> {
    /// `getLastEventLog()`.
    pub event_log: Option<&'a EventLog>,
    pub config: &'a Config,
    /// `TestWords.words`.
    pub words: &'a Words,
    /// `CustomText.getData()`.
    pub custom_text: &'a CustomTextSettings,
    /// `performance.now()`, for `getWordBurstHistory`.
    pub performance_now: f64,
}

/// `setCustomTextIndicator({ name, isLong })`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomTextIndicator {
    pub name: String,
    pub is_long: bool,
}

/// The state changes `init` makes when it starts a practice test.
#[derive(Debug, Clone, PartialEq)]
pub struct PractiseApply {
    /// `setConfig("mode", mode, { nosave: true })` — always `Mode::Custom`.
    /// Upstream's `configEvent` for this change runs `resetBefore()` *before*
    /// `before` is assigned, so the caller must not reset `before` after
    /// applying this.
    pub mode: Mode,
    pub nosave: bool,
    /// The new custom-text store contents.
    pub custom_text: CustomTextSettings,
    pub custom_text_indicator: CustomTextIndicator,
}

/// Result of `init`.
#[derive(Debug, Clone, PartialEq)]
pub struct PractiseOutcome {
    /// `init`'s return value.
    pub started: bool,
    /// `showNoticeNotification` messages, in order.
    pub notices: Vec<String>,
    pub apply: Option<PractiseApply>,
}

impl PractiseOutcome {
    fn fail(notices: Vec<String>) -> Self {
        Self { started: false, notices, apply: None }
    }
}

/// Module state of `practise-words.ts`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PractiseWords {
    pub before: Before,
}

/// `(a, b) => a - b` as a sort comparator (NaN counts as equal).
fn cmp_num(a: f64, b: f64) -> std::cmp::Ordering {
    let d = a - b;
    if d < 0.0 {
        std::cmp::Ordering::Less
    } else if d > 0.0 {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

/// Stable insertion sort that tolerates inconsistent comparators (unlike
/// `slice::sort_by`, which may panic on them).
fn stable_sort_by<T>(v: &mut [T], mut cmp: impl FnMut(&T, &T) -> std::cmp::Ordering) {
    for i in 1..v.len() {
        let mut j = i;
        while j > 0 && cmp(&v[j - 1], &v[j]) == std::cmp::Ordering::Greater {
            v.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// `arr.slice(0, end)` for a possibly negative `end`.
fn js_slice_end(len: usize, end: i64) -> usize {
    if end < 0 { (len as i64 + end).max(0) as usize } else { (end as usize).min(len) }
}

impl PractiseWords {
    pub fn new() -> Self {
        Self::default()
    }

    /// `init(missed, slow)`.
    pub fn init(&mut self, missed: Missed, slow: bool, input: &PractiseInput<'_>) -> PractiseOutcome {
        let mut notices = Vec::new();
        let Some(event_log) = input.event_log else { return PractiseOutcome::fail(notices) };
        let config = input.config;
        if config.mode == Mode::Zen {
            return PractiseOutcome::fail(notices);
        }
        let limit: usize =
            if (missed == Missed::Words && !slow) || (missed == Missed::Off && slow) { 20 } else { 10 };

        let missed_words = get_missed_words(event_log);
        let lookup = |w: &str| missed_words.iter().find(|(k, _)| k == w).map(|(_, c)| *c);

        // missed word, count
        let mut sortable_missed_words: Vec<(String, u32)> = Vec::new();
        if missed == Missed::Words {
            sortable_missed_words = missed_words.clone();
            stable_sort_by(&mut sortable_missed_words, |a, b| cmp_num(b.1 as f64, a.1 as f64));
            sortable_missed_words.truncate(limit);
        }

        // missed word, previous word, count
        let mut sortable_missed_biwords: Vec<(String, String, u32)> = Vec::new();
        if missed == Missed::Biwords {
            for (i, word) in input.words.all().iter().enumerate() {
                if let Some(count) = lookup(&word.text) {
                    let previous =
                        i.checked_sub(1).and_then(|p| input.words.get(p)).map(|w| w.text.clone()).unwrap_or_default();
                    sortable_missed_biwords.push((word.text.clone(), previous, count));
                }
            }
            stable_sort_by(&mut sortable_missed_biwords, |a, b| cmp_num(b.2 as f64, a.2 as f64));
            sortable_missed_biwords.truncate(limit);
        }

        if ((missed == Missed::Words && sortable_missed_words.is_empty())
            || (missed == Missed::Biwords && sortable_missed_biwords.is_empty()))
            && !slow
        {
            notices.push("You haven't missed any words".to_string());
            return PractiseOutcome::fail(notices);
        }

        let mut sortable_slow_words: Vec<(String, f64)> = Vec::new();
        if slow {
            let all = input.words.all();
            let end = js_slice_end(all.len(), get_input_history(event_log).len() as i64 - 1);
            let typed_words: Vec<&str> = all[..end].iter().map(|w| w.text.as_str()).collect();

            let burst_history = get_word_burst_history(event_log, input.performance_now);

            sortable_slow_words = typed_words
                .iter()
                .enumerate()
                .map(|(i, e)| (e.to_string(), burst_history.get(i).copied().unwrap_or(0.0)))
                .collect();
            stable_sort_by(&mut sortable_slow_words, |a, b| cmp_num(a.1, b.1));
            let n = (limit as f64).min(math_round(typed_words.len() as f64 * 0.2));
            sortable_slow_words.truncate(n as usize);
            if sortable_slow_words.is_empty() {
                notices.push("Test too short to classify slow words.".to_string());
            }
        }

        if sortable_missed_words.is_empty() && sortable_missed_biwords.is_empty() && sortable_slow_words.is_empty() {
            notices.push("Could not start a new custom test".to_string());
            return PractiseOutcome::fail(notices);
        }

        let mut new_custom_text: Vec<String> = Vec::new();
        for (word, count) in &sortable_missed_words {
            for _ in 0..*count {
                new_custom_text.push(word.clone());
            }
        }

        for (word, previous, count) in &sortable_missed_biwords {
            for _ in 0..*count {
                if !previous.is_empty() {
                    new_custom_text.push(format!("{previous} {word}"));
                } else {
                    new_custom_text.push(word.clone());
                }
            }
        }

        let slow_len = sortable_slow_words.len();
        for (index, (word, _)) in sortable_slow_words.iter().enumerate() {
            for _ in 0..slow_len - index {
                new_custom_text.push(word.clone());
            }
        }

        let mode = self.before.mode.unwrap_or(config.mode);
        let punctuation = self.before.punctuation.unwrap_or(config.punctuation);
        let numbers = self.before.numbers.unwrap_or(config.numbers);

        let custom_text = if config.mode == Mode::Custom { Some(input.custom_text.clone()) } else { None };

        let mut ct = input.custom_text.clone();
        ct.pipe_delimiter = true; // setPipeDelimiter(true)
        ct.set_text(new_custom_text);
        ct.limit_mode = CustomTextLimitMode::Section; // setLimitMode("section")
        ct.set_mode(CustomTextMode::Shuffle);
        // setLimitValue
        ct.limit_value = ((slow_len + sortable_missed_words.len() + sortable_missed_biwords.len()) * 5) as u32;

        self.before = Before {
            mode: Some(mode),
            punctuation: Some(punctuation),
            numbers: Some(numbers),
            custom_text,
        };

        PractiseOutcome {
            started: true,
            notices,
            apply: Some(PractiseApply {
                mode: Mode::Custom,
                nosave: true,
                custom_text: ct,
                custom_text_indicator: CustomTextIndicator { name: "practice".to_string(), is_long: false },
            }),
        }
    }

    /// `resetBefore` (upstream also runs it on every `mode` config change).
    pub fn reset_before(&mut self) {
        self.before = Before::default();
    }
}
