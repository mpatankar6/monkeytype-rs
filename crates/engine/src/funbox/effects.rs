//! The non-word funbox behaviour, exposed as data for the UI layer: body
//! classes and stylesheets (`components/core/Funbox.tsx`), and the pure logic
//! of `applyConfig`, `rememberSettings`, `handleSpace` (layoutfluid),
//! `handleKeydown` (read_ahead*) and `restart` (memory) from
//! `funbox-functions.ts`. Nothing here touches a browser.

use crate::js::{math_round, utf16};
use crate::text::capitalize_first_letter;

use super::list::get_object;
use super::types::{ConfigValue, FunboxProperty};

/// The `<body>` class for an applied funbox: `fb-${name.replaceAll("_", "-")}`.
pub fn body_class(name: &str) -> String {
    format!("fb-{}", name.replace('_', "-"))
}

/// The stylesheet upstream links for a funbox with `hasCssFile`.
pub fn css_file(name: &str) -> Option<String> {
    get_object(name).filter(|f| f.has_property(FunboxProperty::HasCssFile)).map(|f| format!("funbox/{}.css", f.name))
}

/// All body classes `Funbox.tsx` sets: one per applied funbox,
/// `ignore-reduced-motion` and `crtmode`.
pub fn body_classes<S: AsRef<str>>(applied: &[S], config_funbox: &[String], is_screenshotting: bool) -> Vec<String> {
    let mut out: Vec<String> = applied.iter().map(|n| body_class(n.as_ref())).collect();
    if applied.iter().any(|n| get_object(n.as_ref()).is_some_and(|f| f.has_property(FunboxProperty::IgnoreReducedMotion)))
    {
        out.push("ignore-reduced-motion".into());
    }
    if config_funbox.iter().any(|f| f == "crt") && !is_screenshotting {
        out.push("crtmode".into());
    }
    out
}

/// A `setConfig(key, value, { nosave })` call made by `applyConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigChange {
    pub key: &'static str,
    pub value: ConfigValue,
    pub nosave: bool,
}

/// The config `applyConfig` reads.
#[derive(Debug, Clone, PartialEq)]
pub struct ApplyConfigInput<'a> {
    pub layout: &'a str,
    pub keymap_mode: &'a str,
    pub custom_layoutfluid: &'a [String],
}

/// `applyConfig()` of funbox `name`, as config changes. `memory` also calls
/// `setWordsWrapperHidden(true)` (UI state, not listed).
pub fn apply_config_changes(name: &str, c: &ApplyConfigInput<'_>) -> Vec<ConfigChange> {
    let set = |key, value: &str| ConfigChange { key, value: ConfigValue::String(value.to_string()), nosave: true };
    match name {
        "simon_says" => vec![set("keymapMode", "next")],
        "tts" => vec![set("keymapMode", "off")],
        "layout_mirror" => {
            let layout = if c.layout == "default" { "qwerty" } else { c.layout };
            vec![set("layout", layout), set("keymapLayout", "overrideSync")]
        }
        "layoutfluid" => {
            let layout = c.custom_layoutfluid.first().map(String::as_str).unwrap_or("qwerty");
            vec![set("layout", layout), set("keymapLayout", layout)]
        }
        "memory" => {
            let mut v = vec![ConfigChange { key: "showAllLines", value: ConfigValue::Bool(true), nosave: true }];
            if c.keymap_mode == "next" {
                v.push(set("keymapMode", "react"));
            }
            v
        }
        _ => Vec::new(),
    }
}

/// The config keys `rememberSettings()` of funbox `name` saves, in order.
pub fn remember_settings_keys(name: &str, keymap_mode: &str) -> Vec<&'static str> {
    match name {
        "58008" | "IPv4" | "IPv6" => vec!["numbers"],
        "simon_says" | "tts" => vec!["keymapMode"],
        "arrows" | "read_ahead_easy" | "read_ahead" | "read_ahead_hard" | "nospace" => vec!["highlightMode"],
        "layout_mirror" => vec!["keymapMode", "layout"],
        "layoutfluid" => vec!["keymapMode", "layout", "keymapLayout"],
        "memory" => {
            let mut v = vec!["mode", "showAllLines"];
            if keymap_mode == "next" {
                v.push("keymapMode");
            }
            v
        }
        "hexadecimal" => vec!["punctuation"],
        _ => Vec::new(),
    }
}

/// One state change made by `layoutfluid.handleSpace`, in call order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutfluidEffect {
    TimerText(String),
    TimerVisible(bool),
    /// `setConfig("layout", l)` and `setConfig("keymapLayout", l)`.
    SetLayout(String),
}

/// `layoutfluid.handleSpace`, minus the delayed keymap highlight. Returns
/// nothing in time mode (upstream does nothing there).
pub fn layoutfluid_handle_space(
    mode_is_time: bool,
    layouts: &[String],
    words_len: usize,
    active_word_index: usize,
) -> Vec<LayoutfluidEffect> {
    use LayoutfluidEffect::*;
    let mut out = Vec::new();
    if mode_is_time {
        return out;
    }
    let words_per_layout = (words_len as f64 / layouts.len() as f64).floor();
    let next = active_word_index as f64 + 1.0;
    let index = (next / words_per_layout).floor();
    let modv = words_per_layout - (next % words_per_layout);
    // layouts[x] is truthy only for an in-range, non-empty string
    let layout_at = |i: f64| -> Option<&String> {
        if i.is_finite() && i >= 0.0 && i.fract() == 0.0 {
            layouts.get(i as usize).filter(|s| !s.is_empty())
        } else {
            None
        }
    };
    if let Some(current) = layout_at(index) {
        match layout_at(index + 1.0) {
            Some(next_layout) if modv <= 3.0 => {
                let next_name = capitalize_first_letter(&next_layout.replace('_', " "));
                out.push(TimerText(if modv == 1.0 {
                    format!("{next_name} starting next word")
                } else {
                    format!("{next_name} in: {modv} words")
                }));
                out.push(TimerVisible(true));
            }
            _ => out.push(TimerVisible(false)),
        }
        if modv == words_per_layout {
            out.push(SetLayout(current.clone()));
            if modv > 3.0 {
                out.push(TimerVisible(false));
            }
        }
    } else {
        out.push(TimerVisible(false));
    }
    out
}

/// `readAheadHandleKeydown`: `Some(disabled)` when it calls
/// `setReadAheadDisabled`, `None` otherwise.
///
/// `current_word_display` is `TestWords.words.getCurrent()?.display`;
/// `previous_word_input` / `previous_word_text_with_commit` are the typed input
/// and `textWithCommit` of the word before the active one.
pub fn read_ahead_handle_keydown(
    key: &str,
    current_input: &str,
    current_word_display: Option<&str>,
    previous_word_input: &str,
    previous_word_text_with_commit: Option<&str>,
    freedom_mode: bool,
) -> Option<bool> {
    let display = utf16(current_word_display?);
    let input = utf16(current_input);
    // currentInput.slice(-1)
    let input_char: &[u16] = if input.is_empty() { &[] } else { &input[input.len() - 1..] };
    // display.slice(len - 1, len): a negative start counts from the end
    let len = input.len() as i64;
    let resolve = |i: i64| -> usize {
        let n = display.len() as i64;
        (if i < 0 { (n + i).max(0) } else { i.min(n) }) as usize
    };
    let (start, end) = (resolve(len - 1), resolve(len));
    let word_char: &[u16] = if start < end { &display[start..end] } else { &[] };
    let is_correct = input_char == word_char;

    if key == "Backspace"
        && !is_correct
        && (!current_input.is_empty()
            || previous_word_text_with_commit != Some(previous_word_input)
            || freedom_mode)
    {
        Some(true)
    } else if key == " " {
        Some(false)
    } else {
        None
    }
}

/// `memory.restart`: the memory timer duration,
/// `Math.round(Math.pow(words.length, 1.2))`.
pub fn memory_timer_duration(words_len: usize) -> f64 {
    math_round((words_len as f64).powf(1.2))
}

/// `layoutfluid(time)` in `test-timer.ts`: the time mode layout switches.
pub fn layoutfluid_timer(mode_is_time: bool, time: u32, config_time: u32, layouts: &[String], current_layout: &str) -> Vec<LayoutfluidEffect> {
    use LayoutfluidEffect::*;
    let mut out = Vec::new();
    if !mode_is_time || layouts.is_empty() {
        return out;
    }
    let switch_time = config_time as f64 / layouts.len() as f64;
    let index = (time as f64 / switch_time).floor();
    let layout = (index.is_finite() && index >= 0.0).then(|| layouts.get(index as usize)).flatten();
    let floored: Vec<f64> = (1..layouts.len()).map(|i| (switch_time * i as f64).floor()).collect();
    let until = [3.0, 2.0, 1.0].into_iter().find(|s| floored.contains(&(time as f64 + s)));
    if let Some(sec) = until
        && let Some(next) = layouts.get(index as usize + 1)
    {
        out.push(TimerText(format!("{} in: {sec}s", capitalize_first_letter(next))));
        out.push(TimerVisible(true));
    }
    if let Some(l) = layout
        && l != current_layout
    {
        out.push(TimerVisible(false));
        out.push(SetLayout(l.clone()));
    }
    out
}

/// A config value as `checkForcedConfig` compares it.
pub fn config_value(v: &serde_json::Value) -> ConfigValue {
    match v {
        serde_json::Value::Bool(b) => ConfigValue::Bool(*b),
        serde_json::Value::Number(n) => ConfigValue::Number(n.as_f64().unwrap_or(f64::NAN)),
        serde_json::Value::String(s) => ConfigValue::String(s.clone()),
        _ => ConfigValue::Other,
    }
}

fn json_value(v: &ConfigValue) -> serde_json::Value {
    match v {
        ConfigValue::Bool(b) => serde_json::Value::Bool(*b),
        ConfigValue::Number(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => serde_json::json!(*n as i64),
        ConfigValue::Number(n) => serde_json::json!(n),
        ConfigValue::String(s) => serde_json::Value::String(s.clone()),
        ConfigValue::Other => serde_json::Value::Null,
    }
}

/// Why `activate` turned the funboxes off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivateFailure {
    /// A notice: "Current language does not support this funbox mode".
    Notice(String),
    /// An error notification.
    Error(String),
}

/// The config half of `Funbox.activate()`: the `noJoiningScript` check, the
/// forced configs, then every `applyConfig`. On failure the caller turns the
/// funboxes off (`setConfig("funbox", [], { nosave: true })`).
pub fn activate_config(config: &mut crate::config::Config, joining_script: bool) -> Result<(), ActivateFailure> {
    let names = config.funbox.clone();
    let Ok(funboxes) = super::list::get_funboxes(&names) else { return Ok(()) };
    if funboxes.is_empty() {
        return Ok(());
    }
    if joining_script && funboxes.iter().any(|f| f.has_property(FunboxProperty::NoJoiningScript)) {
        return Err(ActivateFailure::Notice("Current language does not support this funbox mode".into()));
    }

    let mut can_set = true;
    let keys: Vec<String> = match serde_json::to_value(&*config) {
        Ok(serde_json::Value::Object(m)) => m.keys().cloned().collect(),
        _ => Vec::new(),
    };
    for key in keys {
        let value = config.get_json(&key).map(|v| config_value(&v)).unwrap_or(ConfigValue::Other);
        match super::validation::check_forced_config(&key, &value, &funboxes) {
            Ok(c) if c.result => continue,
            Ok(c) => match c.forced_configs.as_deref() {
                Some([first, ..]) => {
                    if matches!(key.as_str(), "mode" | "words" | "time" | "punctuation" | "numbers" | "highlightMode") {
                        config.set_json(&key, json_value(first));
                    }
                }
                _ => {
                    can_set = false;
                    break;
                }
            },
            Err(_) => {
                can_set = false;
                break;
            }
        }
    }
    if !can_set {
        return Err(ActivateFailure::Error(if names.len() > 1 {
            format!("Failed to activate funboxes {}: no intersecting forced configs. Disabling funbox", names.join(","))
        } else {
            format!("Failed to activate funbox {}: no forced configs. Disabling funbox", names.join(","))
        }));
    }

    for fb in &funboxes {
        if !super::functions::implemented_functions(fb.name).contains(&"applyConfig") {
            continue;
        }
        let input = ApplyConfigInput {
            layout: &config.layout.clone(),
            keymap_mode: config.keymap_mode.as_str(),
            custom_layoutfluid: &config.custom_layoutfluid.clone(),
        };
        for change in apply_config_changes(fb.name, &input) {
            config.set_json(change.key, json_value(&change.value));
        }
    }
    Ok(())
}
