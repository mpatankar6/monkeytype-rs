//! The checks of `config/setters.ts` (`setConfig`, `toggleFunbox`) and the
//! `isBlocked` / `afterSet` rules of `config/metadata.tsx`: whether a config
//! change is allowed, and the notice shown when it is not.

use serde_json::Value;

use crate::config::{Config, Mode, PaceCaret};
use crate::funbox::config_validation::{can_set_config_with_current_funboxes, can_set_funbox_with_config, get_funbox_unsupported_reason};
use crate::funbox::effects::config_value;
use crate::funbox::types::ConfigValue;
use crate::funbox::validation::check_compatibility;

/// What the checks read besides the config.
#[derive(Debug, Clone, Default)]
pub struct SetContext {
    pub test_active: bool,
    pub authenticated: bool,
    pub custom_themes: usize,
    pub user_agent: String,
}

/// A notice notification.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub text: String,
    pub duration_ms: Option<u32>,
    pub important: bool,
    /// The text is html (`useInnerHtml`).
    pub html: bool,
}

impl Notice {
    fn new(text: impl Into<String>) -> Self {
        Notice { text: text.into(), duration_ms: None, important: false, html: false }
    }

    fn lasting(mut self, ms: u32) -> Self {
        self.duration_ms = Some(ms);
        self
    }
}

/// `camelCaseToWords`: "showAllLines" is "show all lines".
pub fn camel_case_to_words(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_uppercase() {
            out.push(' ');
        }
        out.push(ch);
    }
    out.trim().to_lowercase()
}

fn capitalize_first_letter(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `String(value)` in JavaScript.
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => crate::format::js_number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        Value::Array(a) => a.iter().map(|v| if v.is_null() { String::new() } else { js_string(v) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

fn config_value_string(v: &ConfigValue) -> String {
    match v {
        ConfigValue::Bool(b) => b.to_string(),
        ConfigValue::Number(n) => crate::format::js_number_to_string(*n),
        ConfigValue::String(s) => s.clone(),
        ConfigValue::Other => String::new(),
    }
}

/// The config as `Object.entries(Config)`.
fn entries(config: &Config) -> Vec<(String, ConfigValue)> {
    match serde_json::to_value(config) {
        Ok(Value::Object(m)) => m.iter().map(|(k, v)| (k.clone(), config_value(v))).collect(),
        _ => Vec::new(),
    }
}

fn no_quit(config: &Config, ctx: &SetContext) -> Option<Notice> {
    (ctx.test_active && config.funbox.iter().any(|f| f == "no_quit")).then(|| Notice {
        important: true,
        ..Notice::new("No quit funbox is active. Please finish the test.")
    })
}

/// `metadata[key].isBlocked`. `Some` holds the notice (if the rule shows one).
fn blocked(config: &Config, key: &str, value: &Value, ctx: &SetContext) -> Option<Option<Notice>> {
    match key {
        "showAllLines" if value == &Value::Bool(true) && config.tape_mode != crate::config::TapeMode::Off => {
            Some(Some(Notice::new("Show all lines doesn't support tape mode.")))
        }
        "paceCaret" if (value == "pb" || value == "tagPb") && !ctx.authenticated => {
            Some(Some(Notice::new("Pace caret \"pb\" and \"tag pb\" are unavailable without an account")))
        }
        "randomTheme" if value == "custom" && !ctx.authenticated => {
            Some(Some(Notice::new("Random theme 'custom' is unavailable without an account")))
        }
        "randomTheme" if value == "custom" && ctx.custom_themes == 0 => {
            Some(Some(Notice::new("Random theme 'custom' requires at least one custom theme to be saved")))
        }
        "funbox" => {
            let list: Vec<String> = value.as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
            if !check_compatibility::<String>(&list, None) {
                return Some(Some(Notice::new(format!("{} is an invalid combination of funboxes", capitalize_first_letter(&list.join(", "))))));
            }
            for f in &list {
                if let Some(reason) = get_funbox_unsupported_reason(f, &ctx.user_agent) {
                    return Some(Some(Notice::new(reason).lasting(5000)));
                }
            }
            let entries = entries(config);
            for f in &list {
                if !matches!(can_set_funbox_with_config(f, &config.funbox, &entries), Ok(Ok(()))) {
                    return Some(Some(Notice::new(format!("\"{f}\" cannot be enabled with the current config"))));
                }
            }
            None
        }
        _ => None,
    }
}

/// `setConfig(key, value)`'s checks, in upstream's order: no quit, blocked,
/// then the active funboxes. `Err` holds the notice to show, if any.
/// `requires_restart` is the key's `changeRequiresRestart`.
pub fn check_set(config: &Config, key: &str, value: &Value, requires_restart: bool, ctx: &SetContext) -> Result<(), Option<Notice>> {
    if requires_restart && let Some(n) = no_quit(config, ctx) {
        return Err(Some(n));
    }
    if let Some(notice) = blocked(config, key, value, ctx) {
        return Err(notice);
    }
    match can_set_config_with_current_funboxes(key, &config_value(value), &config.funbox) {
        Ok(true) => Ok(()),
        // an unknown funbox name throws upstream; nothing is set
        Err(_) => Err(None),
        Ok(false) if key == "words" || key == "time" => Err(Some(Notice::new("Active funboxes do not support infinite tests"))),
        Ok(false) => Err(Some(
            Notice::new(format!("You can't set {} to {} with currently active funboxes.", camel_case_to_words(key), js_string(value))).lasting(5000),
        )),
    }
}

/// `metadata[key].afterSet`'s notices.
pub fn after_set_notice(config: &Config, key: &str) -> Option<Notice> {
    (key == "mode" && config.mode == Mode::Zen && config.pace_caret != PaceCaret::Off).then(|| Notice::new("Pace caret will not work with zen mode."))
}

/// `toggleFunbox(funbox)` (test/funbox/funbox.ts, then config/setters.ts):
/// the new sorted list, or the notice that stops it.
pub fn toggle_funbox(config: &Config, funbox: &str, ctx: &SetContext) -> Result<Vec<String>, Notice> {
    let active = config.funbox.iter().any(|f| f == funbox);
    if !active && !check_compatibility(&config.funbox, Some(funbox)) {
        return Err(Notice::new(format!(
            "{} funbox is not compatible with the current funbox selection",
            capitalize_first_letter(&funbox.replace('_', " "))
        )));
    }
    if let Some(n) = no_quit(config, ctx) {
        return Err(n);
    }
    if !active && let Some(reason) = get_funbox_unsupported_reason(funbox, &ctx.user_agent) {
        return Err(Notice::new(reason).lasting(5000));
    }
    match can_set_funbox_with_config(funbox, &config.funbox, &entries(config)) {
        Ok(Ok(())) => {}
        Ok(Err(errors)) => {
            let lines: Vec<String> = errors
                .iter()
                .map(|e| crate::search::escape_html(&format!("{} cannot be set to {}.", capitalize_first_letter(&camel_case_to_words(&e.key)), config_value_string(&e.value))))
                .collect();
            return Err(Notice {
                html: true,
                ..Notice::new(format!("You can't enable {}:<br />{}", crate::search::escape_html(&funbox.replace('_', " ")), lines.join("<br />"))).lasting(5000)
            });
        }
        Err(e) => return Err(Notice::new(e)),
    }
    let mut list: Vec<String> = config.funbox.iter().filter(|f| *f != funbox).cloned().collect();
    if !active {
        list.push(funbox.to_string());
        list.sort();
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config() -> Config {
        Config::default()
    }

    fn ctx() -> SetContext {
        SetContext { authenticated: true, custom_themes: 1, ..Default::default() }
    }

    fn text(r: Result<(), Option<Notice>>) -> Option<String> {
        r.err().flatten().map(|n| n.text)
    }

    #[test]
    fn camel_case_words() {
        assert_eq!(camel_case_to_words("showAllLines"), "show all lines");
        assert_eq!(camel_case_to_words("mode"), "mode");
    }

    #[test]
    fn plain_changes_pass() {
        assert_eq!(check_set(&config(), "punctuation", &json!(true), true, &ctx()), Ok(()));
        assert_eq!(check_set(&config(), "time", &json!(0), true, &ctx()), Ok(()));
    }

    #[test]
    fn no_quit_blocks_restarting_keys_mid_test() {
        let mut c = config();
        c.funbox = vec!["no_quit".into()];
        let active = SetContext { test_active: true, ..ctx() };
        let err = check_set(&c, "punctuation", &json!(true), true, &active).unwrap_err().unwrap();
        assert_eq!(err.text, "No quit funbox is active. Please finish the test.");
        assert!(err.important);
        // keys that don't restart, or no test running: allowed
        assert_eq!(check_set(&c, "fontSize", &json!(2), false, &active), Ok(()));
        assert_eq!(check_set(&c, "punctuation", &json!(true), true, &ctx()), Ok(()));
    }

    #[test]
    fn blocked_values() {
        let mut c = config();
        c.tape_mode = crate::config::TapeMode::Letter;
        assert_eq!(text(check_set(&c, "showAllLines", &json!(true), false, &ctx())).as_deref(), Some("Show all lines doesn't support tape mode."));
        assert_eq!(check_set(&c, "showAllLines", &json!(false), false, &ctx()), Ok(()));
        let guest = SetContext::default();
        assert_eq!(
            text(check_set(&config(), "paceCaret", &json!("tagPb"), false, &guest)).as_deref(),
            Some("Pace caret \"pb\" and \"tag pb\" are unavailable without an account")
        );
        assert_eq!(check_set(&config(), "paceCaret", &json!("last"), false, &guest), Ok(()));
        assert_eq!(
            text(check_set(&config(), "randomTheme", &json!("custom"), false, &guest)).as_deref(),
            Some("Random theme 'custom' is unavailable without an account")
        );
        let none = SetContext { custom_themes: 0, ..ctx() };
        assert_eq!(
            text(check_set(&config(), "randomTheme", &json!("custom"), false, &none)).as_deref(),
            Some("Random theme 'custom' requires at least one custom theme to be saved")
        );
    }

    #[test]
    fn active_funboxes_limit_settings() {
        let mut c = config();
        // simon says forces highlight mode letter or off
        c.funbox = vec!["simon_says".into()];
        let r = check_set(&c, "highlightMode", &json!("word"), false, &ctx()).unwrap_err().unwrap();
        assert_eq!(r.text, "You can't set highlight mode to word with currently active funboxes.");
        assert_eq!(r.duration_ms, Some(5000));
        assert_eq!(check_set(&c, "highlightMode", &json!("off"), false, &ctx()), Ok(()));
        // zen mode is off limits for funboxes that hide words
        assert!(check_set(&c, "mode", &json!("zen"), true, &ctx()).is_err());
    }

    #[test]
    fn infinite_tests_get_their_own_notice() {
        let mut c = config();
        c.funbox = vec!["plus_one".into()];
        assert_eq!(text(check_set(&c, "time", &json!(0), true, &ctx())).as_deref(), Some("Active funboxes do not support infinite tests"));
        assert_eq!(text(check_set(&c, "words", &json!(0), true, &ctx())).as_deref(), Some("Active funboxes do not support infinite tests"));
        assert_eq!(check_set(&c, "time", &json!(30), true, &ctx()), Ok(()));
    }

    #[test]
    fn funbox_lists_are_checked() {
        // two funboxes that both hide words don't mix
        let n = check_set(&config(), "funbox", &json!(["plus_one", "plus_two"]), true, &ctx()).unwrap_err().unwrap();
        assert_eq!(n.text, "Plus_one, plus_two is an invalid combination of funboxes");
        assert_eq!(check_set(&config(), "funbox", &json!(["mirror"]), true, &ctx()), Ok(()));
    }

    #[test]
    fn zen_with_pace_caret_warns_after() {
        let mut c = config();
        c.mode = Mode::Zen;
        assert_eq!(after_set_notice(&c, "mode"), None);
        c.pace_caret = PaceCaret::Average;
        assert_eq!(after_set_notice(&c, "mode").map(|n| n.text).as_deref(), Some("Pace caret will not work with zen mode."));
        assert_eq!(after_set_notice(&c, "paceCaret"), None);
    }

    #[test]
    fn toggling_sorts_and_removes() {
        let mut c = config();
        c.funbox = vec!["mirror".into()];
        assert_eq!(toggle_funbox(&c, "choo_choo", &ctx()).unwrap(), ["choo_choo", "mirror"]);
        assert_eq!(toggle_funbox(&c, "mirror", &ctx()).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn toggling_reports_conflicts() {
        let mut c = config();
        c.funbox = vec!["no_quit".into()];
        let active = SetContext { test_active: true, ..ctx() };
        assert_eq!(toggle_funbox(&c, "mirror", &active).unwrap_err().text, "No quit funbox is active. Please finish the test.");
        // simon says needs highlight mode letter or off
        let mut c = config();
        c.highlight_mode = crate::config::HighlightMode::Word;
        let n = toggle_funbox(&c, "simon_says", &ctx()).unwrap_err();
        assert!(n.html);
        assert_eq!(n.text, "You can't enable simon says:<br />Highlight mode cannot be set to word.");
        // and an incompatible pick
        let mut c = config();
        c.funbox = vec!["plus_one".into()];
        assert_eq!(toggle_funbox(&c, "plus_two", &ctx()).unwrap_err().text, "Plus two funbox is not compatible with the current funbox selection");
    }

    #[test]
    fn js_strings() {
        assert_eq!(js_string(&json!(["a", "b"])), "a,b");
        assert_eq!(js_string(&json!(1.5)), "1.5");
        assert_eq!(js_string(&json!(true)), "true");
    }
}
