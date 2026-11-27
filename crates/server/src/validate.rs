//! Request validation: the zod schemas from `packages/schemas` that the
//! server checks.

use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

/// `UserNameSchema` (`slug().min(1).max(16)`; upstream also runs a
/// profanity filter, which is not ported).
pub fn user_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("String must contain at least 1 character(s)");
    }
    if name.encode_utf16().count() > 16 {
        return Err("String must contain at most 16 character(s)");
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
        return Err("Only letters, numbers, underscores, dots and hyphens allowed");
    }
    if name.starts_with('.') {
        return Err("Cannot start with a dot");
    }
    Ok(())
}

/// `nameWithSeparators().max(max)` (tag and preset names).
pub fn name_with_separators(name: &str, max: usize) -> Result<(), &'static str> {
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) {
        return Err("Only letters, numbers, underscores and hyphens allowed");
    }
    let parts_ok = name.split(['_', '-']).all(|p| !p.is_empty());
    if name.is_empty() || !parts_ok {
        return Err("Separators cannot be at the start or end, or appear multiple times in a row");
    }
    if name.len() > max {
        return Err(if max == 16 { "String must contain at most 16 character(s)" } else { "String is too long" });
    }
    Ok(())
}

/// `slug()`.
pub fn slug(s: &str) -> Result<(), &'static str> {
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
        return Err("Only letters, numbers, underscores, dots and hyphens allowed");
    }
    if s.starts_with('.') {
        return Err("Cannot start with a dot");
    }
    Ok(())
}

/// zod's `.email()` (v3): `^(?!\.)(?!.*\.\.)([A-Z0-9_'+\-\.]*)[A-Z0-9_+-]@([A-Z0-9][A-Z0-9\-]*\.)+[A-Z]{2,}$`, case-insensitive.
pub fn email(email: &str) -> bool {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^([A-Z0-9_'+\-.]*)[A-Z0-9_+-]@([A-Z0-9][A-Z0-9\-]*\.)+[A-Z]{2,}$").unwrap());
    !email.starts_with('.') && !email.contains("..") && RE.is_match(email)
}

/// `NewPasswordSchema`.
pub fn new_password(p: &str) -> Result<(), &'static str> {
    let len = p.encode_utf16().count();
    if len < 8 {
        return Err("must be at least 8 characters");
    }
    if len > 64 {
        return Err("must be at most 64 characters");
    }
    if !p.chars().any(|c| c.is_ascii_uppercase()) {
        return Err("must contain at least one capital letter");
    }
    if !p.chars().any(|c| c.is_ascii_digit()) {
        return Err("must contain at least one number");
    }
    if !p.chars().any(|c| r##"!@#$%^&*()_+-=[]{};':"\|,.<>/?"##.contains(c)) {
        return Err("must contain at least one special character");
    }
    Ok(())
}

/// `token()`: `IdSchema`.
pub fn is_token(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// zod's (v3) `.uuid()`: 8-4-4-4-12 hex digits, any case.
pub fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && parts.iter().zip([8, 4, 4, 4, 12]).all(|(p, len)| p.len() == len && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// zod's name for a JSON value's type, for "Expected …, received …".
pub fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// The zod issue for `.strict()` objects with extra keys.
pub fn unrecognized_keys(body: &serde_json::Map<String, Value>, allowed: &[&str], errors: &mut Vec<String>) {
    let extra: Vec<String> = body.keys().filter(|k| !allowed.contains(&k.as_str())).map(|k| format!("'{k}'")).collect();
    if !extra.is_empty() {
        errors.push(format!("Unrecognized key(s) in object: {}", extra.join(", ")));
    }
}

/// `number[] | "toolong"`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum OrTooLong<T> {
    Value(T),
    TooLong(String),
}

impl<T> OrTooLong<T> {
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Value(v) => Some(v),
            Self::TooLong(_) => None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartData {
    pub wpm: Vec<f64>,
    pub burst: Vec<f64>,
    pub err: Vec<f64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IncompleteTest {
    pub acc: f64,
    pub seconds: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomTextLimit {
    pub mode: String,
    pub value: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CustomText {
    pub text_len: f64,
    pub mode: String,
    pub pipe_delimiter: bool,
    pub limit: CustomTextLimit,
}

/// `CompletedEventSchema`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CompletedEvent {
    pub wpm: f64,
    pub raw_wpm: f64,
    pub char_stats: [f64; 4],
    pub char_total: f64,
    pub acc: f64,
    pub mode: String,
    pub mode2: String,
    pub quote_length: Option<f64>,
    pub timestamp: f64,
    pub test_duration: f64,
    pub consistency: f64,
    pub key_consistency: f64,
    pub wpm_consistency: f64,
    pub chart_data: OrTooLong<ChartData>,
    pub uid: String,
    pub restart_count: f64,
    pub incomplete_test_seconds: f64,
    pub afk_duration: f64,
    pub tags: Vec<String>,
    pub bailed_out: bool,
    pub blind_mode: bool,
    pub lazy_mode: bool,
    pub funbox: Vec<String>,
    pub language: String,
    pub difficulty: String,
    pub numbers: bool,
    pub punctuation: bool,
    pub challenge: Option<String>,
    pub custom_text: Option<CustomText>,
    pub hash: String,
    pub key_duration: OrTooLong<Vec<f64>>,
    pub key_spacing: OrTooLong<Vec<f64>>,
    pub key_overlap: f64,
    pub last_key_to_end: f64,
    pub start_to_first_key: f64,
    pub stop_on_letter: bool,
    pub incomplete_tests: Vec<IncompleteTest>,
}

pub const MAX_TEST_DURATION_SECONDS: f64 = 7.0 * 24.0 * 60.0 * 60.0;

fn int(x: f64) -> bool {
    x.is_finite() && x.fract() == 0.0
}

impl CompletedEvent {
    /// Parses and checks `{result: CompletedEvent}`; errors are upstream's
    /// `"result.<path>" <message>` lines.
    pub fn parse(body: &Value) -> Result<Self, Vec<String>> {
        let Some(result) = body.get("result") else {
            return Err(vec!["\"result\" Required".into()]);
        };
        if body.as_object().is_some_and(|o| o.len() > 1) {
            return Err(vec!["Unrecognized key(s) in object".into()]);
        }
        let e: Self = serde_json::from_value(result.clone()).map_err(|err| vec![format!("\"result\" {err}")])?;
        let mut errors = Vec::new();
        let mut check = |ok: bool, path: &str, msg: &str| {
            if !ok {
                errors.push(format!("\"result.{path}\" {msg}"));
            }
        };
        let pct = |x: f64| (0.0..=100.0).contains(&x);
        check((0.0..=420.0).contains(&e.wpm), "wpm", "Number must be less than or equal to 420");
        check((0.0..=420.0).contains(&e.raw_wpm), "rawWpm", "Number must be less than or equal to 420");
        check(e.char_stats.iter().all(|c| int(*c) && *c >= 0.0), "charStats", "Expected non-negative integers");
        check(int(e.char_total) && e.char_total >= 0.0, "charTotal", "Expected a non-negative integer");
        check((50.0..=100.0).contains(&e.acc), "acc", "Number must be between 50 and 100");
        check(matches!(e.mode.as_str(), "time" | "words" | "quote" | "custom" | "zen"), "mode", "Invalid enum value");
        check(
            e.mode2.chars().all(|c| c.is_ascii_digit()) && !e.mode2.is_empty() || e.mode2 == "zen" || e.mode2 == "custom",
            "mode2",
            "Needs to be either a number, \"zen\" or \"custom\".",
        );
        if let Some(q) = e.quote_length {
            check(int(q) && (0.0..=3.0).contains(&q), "quoteLength", "Number must be between 0 and 3");
        }
        check(int(e.timestamp) && e.timestamp >= 0.0, "timestamp", "Expected a non-negative integer");
        check((1.0..=MAX_TEST_DURATION_SECONDS).contains(&e.test_duration), "testDuration", "Number out of range");
        check(pct(e.consistency), "consistency", "Number must be between 0 and 100");
        check(pct(e.key_consistency), "keyConsistency", "Number must be between 0 and 100");
        check(pct(e.wpm_consistency), "wpmConsistency", "Number must be between 0 and 100");
        if let Some(c) = e.chart_data.value() {
            check(c.wpm.len() <= 122 && c.burst.len() <= 122 && c.err.len() <= 122, "chartData", "Array must contain at most 122 element(s)");
            check(c.burst.iter().all(|b| int(*b) && *b >= 0.0), "chartData.burst", "Expected non-negative integers");
        } else {
            check(matches!(&e.chart_data, OrTooLong::TooLong(s) if s == "toolong"), "chartData", "Invalid literal value, expected \"toolong\"");
        }
        check(is_token(&e.uid), "uid", "Invalid");
        check(int(e.restart_count) && e.restart_count >= 0.0, "restartCount", "Expected a non-negative integer");
        check(e.incomplete_test_seconds >= 0.0, "incompleteTestSeconds", "Number must be greater than or equal to 0");
        check(e.afk_duration >= 0.0, "afkDuration", "Number must be greater than or equal to 0");
        check(e.tags.iter().all(|t| is_token(t)), "tags", "Invalid");
        check(matches!(e.difficulty.as_str(), "normal" | "expert" | "master"), "difficulty", "Invalid enum value");
        check(is_token(&e.hash) && e.hash.len() <= 100, "hash", "Invalid");
        for (key, v) in [("keyDuration", &e.key_duration), ("keySpacing", &e.key_spacing)] {
            match v {
                OrTooLong::Value(xs) => check(xs.iter().all(|x| *x >= 0.0), key, "Number must be greater than or equal to 0"),
                OrTooLong::TooLong(s) => check(s == "toolong", key, "Invalid literal value, expected \"toolong\""),
            }
        }
        check(e.key_overlap >= 0.0, "keyOverlap", "Number must be greater than or equal to 0");
        check(e.last_key_to_end >= 0.0, "lastKeyToEnd", "Number must be greater than or equal to 0");
        check(e.start_to_first_key >= 0.0, "startToFirstKey", "Number must be greater than or equal to 0");
        check(e.incomplete_tests.iter().all(|t| pct(t.acc) && t.seconds >= 0.0), "incompleteTests", "Invalid");
        if let Some(ct) = &e.custom_text {
            check(matches!(ct.mode.as_str(), "repeat" | "random" | "shuffle"), "customText.mode", "Invalid enum value");
            check(matches!(ct.limit.mode.as_str(), "word" | "time" | "section"), "customText.limit.mode", "Invalid enum value");
        }
        if e.mode == "time" && e.mode2.parse::<f64>().is_ok_and(|s| s > MAX_TEST_DURATION_SECONDS) {
            check(false, "mode2", &format!("Time mode can't exceed {MAX_TEST_DURATION_SECONDS} seconds"));
        }
        if e.test_duration <= 122.0 {
            let too_long = [
                ("chartData", e.chart_data.value().is_none()),
                ("keySpacing", e.key_spacing.value().is_none()),
                ("keyDuration", e.key_duration.value().is_none()),
            ];
            for (key, is_too_long) in too_long {
                check(!is_too_long, key, "Only allowed for tests longer than 122 seconds");
            }
        }
        if errors.is_empty() { Ok(e) } else { Err(errors) }
    }

    /// `isTestTooShort` (`backend/src/utils/validation.ts`).
    pub fn is_too_short(&self) -> bool {
        let n = engine::result::parse_int(&self.mode2);
        let bailed_short = self.bailed_out && self.test_duration < 15.0;
        match self.mode.as_str() {
            "time" => (n > 0.0 && n < 15.0) || (n == 0.0 && self.test_duration < 15.0) || bailed_short,
            "words" => (n > 0.0 && n < 10.0) || (n == 0.0 && self.test_duration < 15.0) || bailed_short,
            "custom" => {
                let Some(ct) = &self.custom_text else { return true };
                let limit = ct.limit.value;
                let word_limit_too_short = matches!(ct.limit.mode.as_str(), "word" | "section") && limit < 10.0;
                let time_limit_too_short = ct.limit.mode == "time" && limit < 15.0;
                word_limit_too_short || time_limit_too_short || bailed_short
            }
            "zen" => self.test_duration < 15.0,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_emails_passwords() {
        assert!(user_name("monkey_1.2-3").is_ok());
        assert!(user_name(".monkey").is_err());
        assert!(user_name("way_too_long_name_x").is_err());
        assert!(user_name("no spaces").is_err());
        assert!(email("a.b+c@example.co"));
        assert!(!email("a..b@example.com"));
        assert!(!email("monkey"));
        assert_eq!(new_password("Password1!"), Ok(()));
        assert_eq!(new_password("password1!"), Err("must contain at least one capital letter"));
        assert_eq!(new_password("Pass1!"), Err("must be at least 8 characters"));
    }
}
