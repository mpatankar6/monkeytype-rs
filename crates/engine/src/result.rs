//! Port of `buildCompletedEvent` and the validity checks in `finish` from
//! `frontend/src/ts/test/test-logic.ts`.
//!
//! Upstream reads `Config`, test state and user data from globals; here they
//! arrive in [`ResultContext`] / [`ValidityContext`].

use crate::{
    events::{stats::*, types::*},
    js::round_to2,
    numbers::{calculate_wpm, kogasa, mean, std_dev},
};

#[derive(Debug, Clone, PartialEq)]
pub struct CompletedEventCustomText {
    pub text_len: usize,
    pub mode: String,
    pub pipe_delimiter: bool,
    pub limit_mode: CustomTextLimitMode,
    pub limit_value: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartData {
    pub wpm: Vec<f64>,
    pub burst: Vec<f64>,
    pub err: Vec<u32>,
}

/// Everything `buildCompletedEvent` reads from outside the event log.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultContext {
    /// `Config.language`, already passed through `removeLanguageSize` for quote mode.
    pub language: String,
    pub custom_text: Option<CompletedEventCustomText>,
    /// `getCurrentQuote()?.group`.
    pub quote_group: Option<i64>,
    pub tags: Vec<String>,
    pub punctuation: bool,
    pub numbers: bool,
    pub lazy_mode: bool,
    /// `Date.now()`.
    pub timestamp: f64,
    pub funbox: Vec<String>,
    pub difficulty: String,
    pub blind_mode: bool,
    /// `Config.stopOnError === "letter"`.
    pub stop_on_letter: bool,
    pub restart_count: u32,
    pub incomplete_tests: Vec<IncompleteTest>,
    pub incomplete_seconds: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IncompleteTest {
    pub acc: f64,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompletedResult {
    pub wpm: f64,
    pub raw_wpm: f64,
    /// `[correctWord, incorrect, extra, missed]`.
    pub char_stats: [u32; 4],
    pub char_total: u32,
    pub acc: f64,
    pub language: String,
    pub test_duration: f64,
    pub last_key_to_end: f64,
    pub start_to_first_key: f64,
    pub afk_duration: u32,
    /// Present only in quote mode.
    pub quote_length: Option<i64>,
    /// Present only in custom mode.
    pub custom_text: Option<CompletedEventCustomText>,
    pub tags: Vec<String>,
    pub punctuation: bool,
    pub numbers: bool,
    pub lazy_mode: bool,
    pub timestamp: f64,
    pub mode: Mode,
    pub mode2: String,
    pub bailed_out: bool,
    pub funbox: Vec<String>,
    pub difficulty: String,
    pub blind_mode: bool,
    pub stop_on_letter: bool,
    pub restart_count: u32,
    pub incomplete_tests: Vec<IncompleteTest>,
    pub incomplete_test_seconds: f64,
    pub consistency: f64,
    pub wpm_consistency: f64,
    pub key_consistency: f64,
    pub chart_data: ChartData,
    pub key_spacing: Vec<f64>,
    pub key_duration: Vec<f64>,
    pub key_overlap: f64,
}

/// `!x || isNaN(x) ? 0 : x`.
fn falsy_to_zero(x: f64) -> f64 {
    if x == 0.0 || x.is_nan() { 0.0 } else { x }
}

/// `buildCompletedEvent`.
pub fn build_completed_event(log: &EventLog, ctx: ResultContext) -> CompletedResult {
    let chars = get_chars(log, false, None);
    let duration = get_test_duration_ms(log) / 1000.0;

    let raw_per_second = get_burst_history(log);
    let afk_duration = get_afk_duration(log);
    let consistency = falsy_to_zero(round_to2(kogasa(std_dev(&raw_per_second) / mean(&raw_per_second))));

    let keypress_spacing = get_keypress_spacing(log);
    let key_array = if keypress_spacing.is_empty() {
        &keypress_spacing[..]
    } else {
        &keypress_spacing[..keypress_spacing.len() - 1]
    };
    let key_consistency = falsy_to_zero(round_to2(kogasa(std_dev(key_array) / mean(key_array))));

    let wpm_history = get_wpm_history(log);
    let wpm_cons = round_to2(kogasa(std_dev(&wpm_history) / mean(&wpm_history)));
    let wpm_consistency = if wpm_cons.is_nan() { 0.0 } else { wpm_cons };

    let chart_data = ChartData { wpm: wpm_history, burst: raw_per_second, err: get_error_count_history(log) };

    let mode = log.context.mode;
    let incomplete_seconds = ctx.incomplete_seconds;

    CompletedResult {
        wpm: round_to2(calculate_wpm(chars.correct_word as f64, duration)),
        raw_wpm: round_to2(calculate_wpm((chars.all_correct + chars.incorrect + chars.extra) as f64, duration)),
        char_stats: [chars.correct_word, chars.incorrect, chars.extra, chars.missed],
        char_total: chars.all_correct + chars.incorrect + chars.extra,
        acc: round_to2(get_accuracy(log, None).percentage.unwrap_or(0.0)),
        language: ctx.language,
        test_duration: duration,
        last_key_to_end: get_last_keypress_to_end_ms(log),
        start_to_first_key: get_start_to_first_keypress_ms(log),
        afk_duration,
        quote_length: if mode == Mode::Quote { Some(ctx.quote_group.unwrap_or(-1)) } else { None },
        custom_text: if mode == Mode::Custom { ctx.custom_text } else { None },
        tags: ctx.tags,
        punctuation: ctx.punctuation,
        numbers: ctx.numbers,
        lazy_mode: ctx.lazy_mode,
        timestamp: ctx.timestamp,
        mode,
        mode2: log.context.mode2.clone(),
        bailed_out: log.context.bailed_out,
        funbox: ctx.funbox,
        difficulty: ctx.difficulty,
        blind_mode: ctx.blind_mode,
        stop_on_letter: ctx.stop_on_letter,
        restart_count: ctx.restart_count,
        incomplete_tests: ctx.incomplete_tests,
        incomplete_test_seconds: if incomplete_seconds < 0.0 { 0.0 } else { round_to2(incomplete_seconds) },
        consistency,
        wpm_consistency,
        key_consistency,
        chart_data,
        key_spacing: keypress_spacing,
        key_duration: get_keypress_durations(log),
        key_overlap: get_keypress_overlap(log),
    }
}

/// Why a finished test was rejected, in upstream's check order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invalid {
    /// "Test invalid - inconsistent test duration"
    InconsistentDuration,
    /// "Test failed - {failReason}"
    DifficultyFailed,
    /// "Test invalid - too short"
    TooShort,
    /// "Test invalid - AFK detected"
    Afk,
    /// "Test invalid - repeated"
    Repeated,
    /// "Test invalid - wpm"
    Wpm,
    /// "Test invalid - raw"
    Raw,
    /// "Test invalid - accuracy"
    Accuracy,
}

impl Invalid {
    /// The notification text upstream shows (`DifficultyFailed` takes the reason).
    pub fn message(&self, fail_reason: &str) -> String {
        match self {
            Self::InconsistentDuration => "Test invalid - inconsistent test duration".into(),
            Self::DifficultyFailed => format!("Test failed - {fail_reason}"),
            Self::TooShort => "Test invalid - too short".into(),
            Self::Afk => "Test invalid - AFK detected".into(),
            Self::Repeated => "Test invalid - repeated".into(),
            Self::Wpm => "Test invalid - wpm".into(),
            Self::Raw => "Test invalid - raw".into(),
            Self::Accuracy => "Test invalid - accuracy".into(),
        }
    }

    /// Whether upstream also marks the test invalid (`setIsTestInvalid(true)`).
    /// A difficulty failure is not saved but is not flagged invalid.
    pub fn marks_invalid(&self) -> bool {
        !matches!(self, Self::DifficultyFailed)
    }
}

/// What the validity checks in `finish` read besides the result.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidityContext {
    pub difficulty_failed: bool,
    pub is_repeated: bool,
    pub custom_limit_mode: CustomTextLimitMode,
    pub custom_limit_value: u32,
    /// `getUserData()?.lbOptOut`; `None` when signed out.
    pub lb_opt_out: Option<bool>,
}

/// JS `parseInt` on a mode2 string: leading integer, or NaN.
pub fn parse_int(s: &str) -> f64 {
    let t = s.trim_start();
    let (sign, digits) = match t.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, t.strip_prefix('+').unwrap_or(t)),
    };
    let end = digits.bytes().take_while(u8::is_ascii_digit).count();
    if end == 0 {
        return f64::NAN;
    }
    sign * digits[..end].parse::<f64>().unwrap_or(f64::NAN)
}

/// The AFK check in `finish`: the last five seconds had no keypresses.
pub fn afk_detected(log: &EventLog) -> bool {
    if log.context.bailed_out {
        return false;
    }
    let kps = get_keypresses_per_second(log);
    let tail = &kps[kps.len().saturating_sub(5)..];
    tail.iter().all(|&k| k == 0)
}

/// The fail checks in `finish`, returning the first one that trips.
pub fn check_validity(log: &EventLog, result: &CompletedResult, ctx: &ValidityContext) -> Option<Invalid> {
    let mode = log.context.mode;
    let bailed_out = log.context.bailed_out;
    let mode2 = result.mode2.as_str();
    let mode2_number = parse_int(mode2);
    let date_dur = get_date_based_test_duration_ms(log) / 1000.0;
    let dur = result.test_duration;

    if mode == Mode::Time
        && !bailed_out
        && (dur < date_dur - 0.1 || dur > date_dur + 0.1)
        && dur <= 120.0
    {
        return Some(Invalid::InconsistentDuration);
    }
    if ctx.difficulty_failed {
        return Some(Invalid::DifficultyFailed);
    }
    let custom_short = mode == Mode::Custom
        && (((ctx.custom_limit_mode == CustomTextLimitMode::Word
            || ctx.custom_limit_mode == CustomTextLimitMode::Section)
            && ctx.custom_limit_value < 10)
            || (ctx.custom_limit_mode == CustomTextLimitMode::Time && ctx.custom_limit_value < 15));
    if dur < 1.0
        || (mode == Mode::Time && mode2_number < 15.0 && mode2_number > 0.0)
        || (mode == Mode::Time && mode2_number == 0.0 && dur < 15.0)
        || (mode == Mode::Words && mode2_number < 10.0 && mode2_number > 0.0)
        || (mode == Mode::Words && mode2_number == 0.0 && dur < 15.0)
        || custom_short
        || (mode == Mode::Zen && dur < 15.0)
    {
        return Some(Invalid::TooShort);
    }
    if afk_detected(log) {
        return Some(Invalid::Afk);
    }
    if ctx.is_repeated {
        return Some(Invalid::Repeated);
    }
    let out_of_range = |v: f64| {
        v < 0.0
            || (v > 350.0 && result.mode != Mode::Words && mode2 != "10")
            || (v > 420.0 && result.mode == Mode::Words && mode2 == "10")
    };
    if out_of_range(result.wpm) {
        return Some(Invalid::Wpm);
    }
    if out_of_range(result.raw_wpm) {
        return Some(Invalid::Raw);
    }
    let acc = result.acc;
    let opted_out = ctx.lb_opt_out == Some(true);
    if (!opted_out && (acc < 75.0 || acc > 100.0)) || (opted_out && (acc < 50.0 || acc > 100.0)) {
        return Some(Invalid::Accuracy);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::parse_int;

    #[test]
    fn parse_int_matches_js() {
        assert_eq!(parse_int("60"), 60.0);
        assert_eq!(parse_int("-1"), -1.0);
        assert_eq!(parse_int("12abc"), 12.0);
        assert!(parse_int("custom").is_nan());
        assert!(parse_int("zen").is_nan());
    }
}

impl CompletedResult {
    /// The `CompletedEvent` JSON upstream posts to `/results`, before `uid`
    /// and `hash` are added. Tests over 122 seconds send `"toolong"` instead
    /// of chart and key data, as `saveResult` does.
    pub fn to_completed_event_json(&self) -> serde_json::Value {
        use crate::js::json_number as n;
        use serde_json::{json, Value};
        let nums = |v: &[f64]| Value::Array(v.iter().map(|x| n(*x)).collect());
        let too_long = self.test_duration > 122.0;
        let mut m = serde_json::Map::new();
        m.insert("wpm".into(), n(self.wpm));
        m.insert("rawWpm".into(), n(self.raw_wpm));
        m.insert("charStats".into(), json!(self.char_stats));
        m.insert("charTotal".into(), json!(self.char_total));
        m.insert("acc".into(), n(self.acc));
        m.insert("language".into(), json!(self.language));
        m.insert("testDuration".into(), n(self.test_duration));
        m.insert("lastKeyToEnd".into(), n(self.last_key_to_end));
        m.insert("startToFirstKey".into(), n(self.start_to_first_key));
        m.insert("afkDuration".into(), json!(self.afk_duration));
        if let Some(q) = self.quote_length {
            m.insert("quoteLength".into(), json!(q));
        }
        if let Some(ct) = &self.custom_text {
            m.insert(
                "customText".into(),
                json!({
                    "textLen": ct.text_len,
                    "mode": ct.mode,
                    "pipeDelimiter": ct.pipe_delimiter,
                    "limit": { "mode": ct.limit_mode, "value": ct.limit_value },
                }),
            );
        }
        m.insert("tags".into(), json!(self.tags));
        m.insert("punctuation".into(), json!(self.punctuation));
        m.insert("numbers".into(), json!(self.numbers));
        m.insert("lazyMode".into(), json!(self.lazy_mode));
        m.insert("timestamp".into(), n(self.timestamp));
        m.insert("mode".into(), json!(self.mode));
        m.insert("mode2".into(), json!(self.mode2));
        m.insert("bailedOut".into(), json!(self.bailed_out));
        m.insert("funbox".into(), json!(self.funbox));
        m.insert("difficulty".into(), json!(self.difficulty));
        m.insert("blindMode".into(), json!(self.blind_mode));
        m.insert("stopOnLetter".into(), json!(self.stop_on_letter));
        m.insert("restartCount".into(), json!(self.restart_count));
        m.insert(
            "incompleteTests".into(),
            Value::Array(self.incomplete_tests.iter().map(|t| json!({ "acc": n(t.acc), "seconds": n(t.seconds) })).collect()),
        );
        m.insert("incompleteTestSeconds".into(), n(self.incomplete_test_seconds));
        m.insert("consistency".into(), n(self.consistency));
        m.insert("wpmConsistency".into(), n(self.wpm_consistency));
        m.insert("keyConsistency".into(), n(self.key_consistency));
        if too_long {
            m.insert("chartData".into(), json!("toolong"));
            m.insert("keySpacing".into(), json!("toolong"));
            m.insert("keyDuration".into(), json!("toolong"));
        } else {
            m.insert(
                "chartData".into(),
                json!({
                    "wpm": nums(&self.chart_data.wpm),
                    "burst": nums(&self.chart_data.burst),
                    "err": self.chart_data.err,
                }),
            );
            m.insert("keySpacing".into(), nums(&self.key_spacing));
            m.insert("keyDuration".into(), nums(&self.key_duration));
        }
        m.insert("keyOverlap".into(), n(self.key_overlap));
        Value::Object(m)
    }

    /// The signed body upstream posts: the event with `uid`, then
    /// `hash = objectHash(event)`.
    pub fn to_signed_event(&self, uid: &str) -> serde_json::Value {
        let mut v = self.to_completed_event_json();
        v["uid"] = serde_json::Value::from(uid);
        let hash = crate::object_hash::object_hash(&v);
        v["hash"] = serde_json::Value::from(hash);
        v
    }
}
