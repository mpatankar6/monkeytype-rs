//! Port of `frontend/src/ts/config/funbox-validation.ts`.

use regex::Regex;
use std::sync::OnceLock;

use super::list::get_funboxes;
use super::types::{ConfigValue, FunboxMetadata};
use super::validation::check_forced_config;

/// `canSetConfigWithCurrentFunboxes(key, value, funbox)`. `Err` is a thrown
/// error (unknown funbox name, or no intersection of forced configs).
pub fn can_set_config_with_current_funboxes<S: AsRef<str>>(
    key: &str,
    value: &ConfigValue,
    funbox: &[S],
) -> Result<bool, String> {
    let funboxes: Vec<&FunboxMetadata> = get_funboxes(funbox)?;
    if key == "mode" {
        let mut blocking = funboxes
            .iter()
            .filter(|f| {
                f.frontend_forced_config
                    .and_then(|cfg| cfg.iter().find(|(k, _)| *k == "mode"))
                    .is_some_and(|(_, values)| !values.iter().any(|v| v.to_config_value() == *value))
            })
            .count();
        let is = |s: &str| *value == ConfigValue::String(s.to_string());
        if is("zen") {
            blocking += funboxes
                .iter()
                .filter(|f| {
                    let props: Vec<String> = f.properties.iter().map(|p| p.as_str()).collect();
                    let has = |p: &str| props.iter().any(|x| x == p);
                    f.has_function("getWord")
                        || f.has_function("pullSection")
                        || f.has_function("alterText")
                        || f.has_function("withWords")
                        || has("changesCapitalisation")
                        || has("nospace")
                        || props.iter().any(|x| x.starts_with("toPush:"))
                        || has("changesWordsVisibility")
                        || has("speaks")
                        || has("changesLayout")
                        || has("changesWordsFrequency")
                })
                .count();
        }
        if is("quote") || is("custom") {
            blocking += funboxes
                .iter()
                .filter(|f| {
                    f.has_function("getWord")
                        || f.has_function("pullSection")
                        || f.has_function("withWords")
                        || f.properties.iter().any(|p| p.as_str() == "changesWordsFrequency")
                })
                .count();
        }
        if blocking > 0 {
            return Ok(false);
        }
    }
    Ok(check_forced_config(key, value, &funboxes)?.result)
}

/// A config entry that cannot be set with the funboxes (`FunboxConfigError`).
#[derive(Debug, Clone, PartialEq)]
pub struct FunboxConfigError {
    pub key: String,
    pub value: ConfigValue,
}

/// `canSetFunboxWithConfig(funbox, config)`. The config is given as its
/// `Object.entries` (key, value) pairs plus its current `funbox` list.
pub fn can_set_funbox_with_config(
    funbox: &str,
    config_funbox: &[String],
    config_entries: &[(String, ConfigValue)],
) -> Result<Result<(), Vec<FunboxConfigError>>, String> {
    let mut to_check: Vec<String> = config_funbox.to_vec();
    to_check.push(funbox.to_string());
    let mut errors = Vec::new();
    for (key, value) in config_entries {
        if !can_set_config_with_current_funboxes(key, value, &to_check)? {
            errors.push(FunboxConfigError { key: key.clone(), value: value.clone() });
        }
    }
    if errors.is_empty() {
        Ok(Ok(()))
    } else {
        Ok(Err(errors))
    }
}

/// `isOldSafari`: Safari 16.5 or earlier.
fn is_old_safari(user_agent: &str) -> bool {
    // /^((?!chrome|android).)*safari/i: a "safari" that starts no later than
    // the first "chrome" / "android"
    let lower = user_agent.to_ascii_lowercase();
    let Some(safari) = lower.find("safari") else { return false };
    let bad = [lower.find("chrome"), lower.find("android")].into_iter().flatten().min();
    if bad.is_some_and(|b| b < safari) {
        return false;
    }
    // `.` does not match JS line terminators, and `^` anchors to the start
    if lower[..safari].contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return false;
    }
    static VERSION: OnceLock<Regex> = OnceLock::new();
    let re = VERSION.get_or_init(|| Regex::new(r".*Version/([0-9]*)\.([0-9]*).*").expect("valid regex"));
    // parseInt("") is NaN, and NaN <= 16 is false
    let parse = |s: Option<&str>| -> f64 {
        match s {
            Some(d) if !d.is_empty() => d.parse::<f64>().unwrap_or(f64::NAN),
            Some(_) => f64::NAN,
            None => 0.0,
        }
    };
    let (main, minor) = match re.captures(user_agent) {
        Some(c) => (parse(c.get(1).map(|m| m.as_str())), parse(c.get(2).map(|m| m.as_str()))),
        None => (0.0, 0.0),
    };
    main <= 16.0 && minor <= 5.0
}

/// `getFunboxUnsupportedReason(funbox, userAgent)`.
pub fn get_funbox_unsupported_reason(funbox: &str, user_agent: &str) -> Option<&'static str> {
    if funbox == "crt" && is_old_safari(user_agent) {
        return Some("CRT is not available on Safari 16.5 or earlier.");
    }
    None
}
