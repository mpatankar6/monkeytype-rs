//! The command line (`commandline/*`, `CommandlineModal.tsx`): commands built
//! from the config metadata, searched with the ported `findMatchingCommands`.

use engine::{
    commandline::{find_matching_commands, Searchable},
    config::*,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::sync::LazyLock;

#[derive(Debug, Clone, Deserialize)]
pub struct KeyMeta {
    pub display: Option<String>,
    #[serde(default)]
    pub options: Map<String, Value>,
    pub commandline: bool,
    pub restart: bool,
    #[allow(dead_code)]
    pub group: Option<String>,
    #[serde(rename = "cmdOptions")]
    pub cmd_options: Option<String>,
    #[serde(default)]
    pub input: Option<InputMeta>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InputMeta {
    #[serde(rename = "secondKey")]
    pub second_key: Option<String>,
    pub display: Option<String>,
}

/// `config/metadata.tsx`, extracted (in upstream order).
pub static META: LazyLock<Map<String, Value>> =
    LazyLock::new(|| serde_json::from_str(include_str!("config_meta.json")).expect("config_meta.json"));

pub static LANGUAGES: LazyLock<Vec<String>> =
    LazyLock::new(|| serde_json::from_str(include_str!("languages.json")).expect("languages.json"));

/// `constants/fonts.ts`: `(name, display)`.
pub static FONTS: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
    let list: Vec<Value> = serde_json::from_str(include_str!("fonts.json")).unwrap_or_default();
    list.iter()
        .filter_map(|f| Some((f.get("name")?.as_str()?.to_string(), f.get("display")?.as_str()?.to_string())))
        .collect()
});

/// `static/layouts/*.json` names.
pub static LAYOUTS: LazyLock<Vec<String>> =
    LazyLock::new(|| serde_json::from_str(include_str!("layouts.json")).unwrap_or_default());

pub static THEME_NAMES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let themes: Map<String, Value> =
        serde_json::from_str(include_str!("../../../web/static/themes.json")).unwrap_or_default();
    themes.keys().cloned().collect()
});

pub fn key_meta(key: &str) -> Option<KeyMeta> {
    META.get(key).and_then(|v| serde_json::from_value(v.clone()).ok())
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Open a subgroup.
    Open(usize),
    /// Set a config key to a value (`setConfig(key, value)`).
    Set { key: String, value: Value },
    /// Ask for a value (`input: true` commands).
    Input { key: String, display: String },
    /// Toggle a funbox (`toggleFunbox`); `None` clears all ("none").
    ToggleFunbox(Option<String>),
    /// Toggle a tag's active state (sticky); `None` clears them ("Clear tags").
    ToggleTag(Option<String>),
    CreateTag,
    ApplyPreset(String),
    CreatePreset,
    /// A saved custom theme (`setCustomThemeId...`).
    SetCustomTheme(crate::theme::Colors),
    /// "Next random theme".
    RandomizeTheme,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub id: String,
    pub display: String,
    pub alias: Option<String>,
    pub action: Action,
    /// Parent display, for the single list.
    pub parent: Option<String>,
    /// Font Awesome icon (the option's, else its parent's).
    pub fa: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Subgroup {
    pub title: String,
    pub config_key: Option<String>,
    pub list: Vec<Command>,
}

/// The values a config key can take (`getOptions(schema)`), as JSON.
pub fn schema_options(key: &str, current: &Value) -> Option<Vec<Value>> {
    macro_rules! e {
        ($t:ty) => {
            Some(<$t>::ALL.iter().map(|v| Value::String(v.as_str().into())).collect())
        };
    }
    match key {
        "mode" => Some(["time", "words", "quote", "zen", "custom"].iter().map(|s| Value::String((*s).into())).collect()),
        "smoothCaret" => e!(SmoothCaret),
        "quickRestart" => e!(QuickRestart),
        "caretStyle" | "paceCaretStyle" => e!(CaretStyle),
        "confidenceMode" => e!(ConfidenceMode),
        "indicateTypos" => e!(IndicateTypos),
        "compositionDisplay" => e!(CompositionDisplay),
        "timerStyle" => e!(TimerStyle),
        "liveSpeedStyle" | "liveAccStyle" | "liveBurstStyle" => e!(LiveStyle),
        "randomTheme" => e!(RandomTheme),
        "timerColor" => e!(TimerColor),
        "timerOpacity" => e!(TimerOpacity),
        "stopOnError" => e!(StopOnError),
        "deleteOnError" => e!(DeleteOnError),
        "keymapMode" => e!(KeymapMode),
        "keymapStyle" => e!(KeymapStyle),
        "keymapLegendStyle" => e!(KeymapLegendStyle),
        "keymapKeys" => e!(KeymapKeys),
        "singleListCommandLine" => e!(SingleListCommandLine),
        "playSoundOnError" => e!(PlaySoundOnError),
        "playSoundOnClick" => e!(PlaySoundOnClick),
        "paceCaret" => e!(PaceCaret),
        "minWpm" => e!(MinWpm),
        "minAcc" => e!(MinAcc),
        "highlightMode" => e!(HighlightMode),
        "typedEffect" => e!(TypedEffect),
        "tapeMode" => e!(TapeMode),
        "typingSpeedUnit" => e!(TypingSpeedUnit),
        "ads" => e!(Ads),
        "repeatQuotes" => e!(RepeatQuotes),
        "oppositeShiftMode" => e!(OppositeShiftMode),
        "customBackgroundSize" => e!(CustomBackgroundSize),
        "monkeyPowerLevel" => e!(MonkeyPowerLevel),
        "minBurst" => e!(MinBurst),
        "showAverage" => e!(ShowAverage),
        "playTimeWarning" => e!(PlayTimeWarning),
        "difficulty" => e!(Difficulty),
        "language" => Some(LANGUAGES.iter().map(|l| Value::String(l.clone())).collect()),
        "layout" => Some(std::iter::once("default".to_string()).chain(LAYOUTS.iter().cloned()).map(Value::String).collect()),
        "keymapLayout" => Some(std::iter::once("overrideSync".to_string()).chain(LAYOUTS.iter().cloned()).map(Value::String).collect()),
        "fontFamily" => Some(FONTS.iter().map(|f| Value::String(f.0.clone())).collect()),
        "themeLight" | "themeDark" => Some(THEME_NAMES.iter().map(|t| Value::String(t.clone())).collect()),
        _ if current.is_boolean() => Some(vec![Value::Bool(false), Value::Bool(true)]),
        _ => None,
    }
}

/// `capitalizeFirstLetter`.
fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// The label of one option (`commandDisplay?.(value) ?? optionLabel(...)`).
fn option_display(key: &str, value: &Value, meta: &KeyMeta) -> String {
    match key {
        // commandline display overrides in config/metadata.tsx
        "blindMode" => return if value == &Value::Bool(true) { "on".into() } else { "off".into() },
        "soundVolume" => {
            return match value.as_f64() {
                Some(v) if v == 0.1 => "quiet".into(),
                Some(v) if v == 0.5 => "medium".into(),
                Some(v) if v == 1.0 => "loud".into(),
                _ => "custom...".into(),
            }
        }
        "quoteLength" => {
            let arr: Vec<i64> = value.as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
            let mut sorted = arr.clone();
            sorted.sort();
            if sorted == [0, 1, 2, 3] {
                return "all".into();
            }
            return match arr.first() {
                Some(0) => "short",
                Some(1) => "medium",
                Some(2) => "long",
                Some(3) => "thicc",
                Some(-3) => "favorite",
                _ => "",
            }
            .into();
        }
        _ => {}
    }
    // optionLabel
    let k = match value {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    };
    if let Some(Value::String(d)) = meta.options.get(&k) {
        return d.clone();
    }
    match value {
        Value::Bool(true) => "on".into(),
        Value::Bool(false) => "off".into(),
        Value::String(s) => s.replace('_', " "),
        v => v.to_string(),
    }
}

/// The "Tags..." and "Presets..." commands (signed in only).
fn account_commands(root: &mut Vec<Command>, groups: &mut Vec<Subgroup>) {
    use leptos::prelude::With;
    if !crate::account::get().is_some_and(|a| a.user.with(Option::is_some)) {
        return;
    }
    let cmd = |id: String, display: String, action: Action, parent: &str, fa: Option<&str>| Command {
        id,
        display,
        alias: None,
        action,
        parent: Some(parent.into()),
        fa: fa.map(String::from),
    };
    let tags = crate::tags::get_tags();
    let mut list = Vec::new();
    if !tags.is_empty() {
        list.push(cmd("clearTags".into(), "Clear tags".into(), Action::ToggleTag(None), "Tags", Some("fa-times")));
        for t in tags {
            list.push(cmd(format!("toggleTag{}", t.id), t.name, Action::ToggleTag(Some(t.id)), "Tags", None));
        }
    }
    list.push(cmd("createTag".into(), "Create tag".into(), Action::CreateTag, "Tags", Some("fa-plus")));
    let index = groups.len();
    groups.push(Subgroup { title: "Tags...".into(), config_key: Some("tags".into()), list });
    root.push(Command { id: "changeTags".into(), display: "Tags...".into(), alias: None, action: Action::Open(index), parent: None, fa: Some("fa-tag".into()) });

    let presets = crate::tags::get_presets();
    if !presets.is_empty() {
        let mut list: Vec<Command> = presets
            .iter()
            .map(|p| {
                let id = p["_id"].as_str().unwrap_or_default().to_string();
                cmd(format!("applyPreset{id}"), p["name"].as_str().unwrap_or_default().into(), Action::ApplyPreset(id), "Presets", None)
            })
            .collect();
        list.push(cmd("createPreset".into(), "Create preset".into(), Action::CreatePreset, "Presets", Some("fa-plus")));
        // `visible: false`: no root command, only the subgroup
        groups.push(Subgroup { title: "Presets...".into(), config_key: Some("presets".into()), list });
    }
}

/// Build the root list and its subgroups from the metadata.
pub fn build(config: &Config) -> (Vec<Command>, Vec<Subgroup>) {
    let current = serde_json::to_value(config).unwrap_or(Value::Null);
    let mut root = Vec::new();
    let mut groups = Vec::new();

    let mut account_added = false;
    for (key, _) in META.iter() {
        let Some(meta) = key_meta(key) else { continue };
        // lists/tags.ts and lists/presets.ts, before the behavior settings
        if !account_added && meta.group.as_deref() == Some("behavior") {
            account_added = true;
            account_commands(&mut root, &mut groups);
        }
        if key == "funbox" {
            let display = "Funbox...".to_string();
            let mut list = vec![Command {
                id: "changeFunboxNone".into(),
                display: "none".into(),
                alias: None,
                action: Action::ToggleFunbox(None),
                parent: Some("Funbox".into()), fa: Some("fa-gamepad".into()),
            }];
            for name in engine::funbox::list::get_funbox_names() {
                list.push(Command {
                    id: format!("changeFunbox{name}"),
                    display: name.replace('_', " "),
                    alias: None,
                    action: Action::ToggleFunbox(Some(name.to_string())),
                    parent: Some("Funbox".into()),
                    fa: Some("fa-gamepad".into()),
                });
            }
            let index = groups.len();
            groups.push(Subgroup { title: display.clone(), config_key: Some(key.clone()), list });
            root.push(Command { id: "changeFunbox".into(), display, alias: None, action: Action::Open(index), parent: None, fa: Some("fa-gamepad".into()) });
            continue;
        }
        if !meta.commandline && !matches!(key.as_str(), "theme" | "minBurst" | "autoSwitchTheme" | "themeLight" | "themeDark") {
            continue;
        }
        let display = format!("{}...", capitalize(meta.display.as_deref().unwrap_or(key)));
        let key_fa = META.get(key).and_then(|m| m.get("fa")).and_then(Value::as_str).map(String::from);
        let option_fa = |v: &Value| {
            META.get(key)
                .and_then(|m| m.get("optionFa"))
                .and_then(|o| o.get(v.as_str().map(String::from).unwrap_or_else(|| v.to_string())))
                .and_then(Value::as_str)
                .map(String::from)
        };
        let cur = current.get(key).cloned().unwrap_or(Value::Null);

        let values: Option<Vec<Value>> = if key == "theme" {
            Some(THEME_NAMES.iter().map(|t| Value::String(t.clone())).collect())
        } else if let Some(opts) = meta.cmd_options.as_deref().and_then(|o| serde_json::from_str::<Vec<Value>>(o).ok()) {
            Some(opts)
        } else {
            schema_options(key, &cur)
        };
        // keys with an input command: "custom..." in the subgroup, or a root command
        let input_cmd = meta.input.as_ref().filter(|_| !matches!(key.as_str(), "customLayoutfluid" | "customPolyglot")).map(|im| {
            let target = im.second_key.clone().unwrap_or_else(|| key.clone());
            let in_subgroup = values.is_some();
            let disp = im.display.clone().unwrap_or_else(|| if in_subgroup { "custom...".into() } else { display.clone() });
            Command {
                id: format!("set{}Custom", capitalize(key)),
                display: disp.clone(),
                alias: None,
                action: Action::Input { key: target, display: disp },
                parent: in_subgroup.then(|| display.trim_end_matches("...").to_string()),
                fa: key_fa.clone(),
            }
        });
        let Some(mut values) = values else {
            if let Some(cmd) = input_cmd {
                root.push(cmd);
            }
            continue;
        };
        // "off"/false first
        values.sort_by_key(|v| !(v == &Value::String("off".into()) || v == &Value::Bool(false)));

        let list: Vec<Command> = values
            .into_iter()
            .map(|value| {
                let label = if key == "theme" {
                    value.as_str().unwrap_or_default().replace('_', " ")
                } else {
                    option_display(key, &value, &meta)
                };
                Command {
                    id: format!("set{}{}", capitalize(key), capitalize(&value.to_string().replace('"', ""))),
                    display: label,
                    alias: None,
                    fa: option_fa(&value).or_else(|| key_fa.clone()),
                    action: Action::Set { key: key.clone(), value },
                    parent: Some(display.trim_end_matches("...").to_string()),
                }
            })
            .collect();
        let mut list = list;
        if let Some(cmd) = input_cmd {
            list.push(cmd);
        }
        let index = groups.len();
        groups.push(Subgroup { title: display.clone(), config_key: Some(key.clone()), list });
        root.push(Command {
            id: format!("change{}", capitalize(key)),
            display,
            alias: if key == "quoteLength" { Some("quotes".into()) } else { None },
            action: Action::Open(index),
            parent: None,
            fa: key_fa.clone(),
        });
        // lists/custom-themes-list.ts, after "customTheme"
        if key == "customTheme" && crate::account::is_authenticated() {
            let list = crate::theme::custom_themes()
                .into_iter()
                .map(|t| Command {
                    id: format!("setCustomThemeId{}", t.id),
                    display: t.name.replace('_', " "),
                    alias: None,
                    action: Action::SetCustomTheme(t.colors),
                    parent: Some("Custom themes".into()),
                    fa: Some("fa-palette".into()),
                })
                .collect();
            let index = groups.len();
            groups.push(Subgroup { title: "Custom themes list...".into(), config_key: None, list });
            root.push(Command {
                id: "setCustomThemeId".into(),
                display: "Custom themes...".into(),
                alias: None,
                action: Action::Open(index),
                parent: None,
                fa: Some("fa-palette".into()),
            });
        }
        // after the theme commands
        if key == "randomTheme" && config.random_theme != RandomTheme::Off {
            root.push(Command {
                id: "randomizeTheme".into(),
                display: "Next random theme".into(),
                alias: None,
                action: Action::RandomizeTheme,
                parent: None,
                fa: Some("fa-random".into()),
            });
        }
    }
    (root, groups)
}

/// Whether `command` sets the config to its current value (the check icon).
pub fn is_active(command: &Command, config: &Config) -> bool {
    if let Action::ToggleTag(Some(id)) = &command.action {
        return crate::tags::is_tag_active(id);
    }
    if let Action::ToggleFunbox(name) = &command.action {
        return match name {
            Some(n) => config.funbox.contains(n),
            None => config.funbox.is_empty(),
        };
    }
    if let Action::SetCustomTheme(colors) = &command.action {
        return config.custom_theme && config.custom_theme_colors == *colors;
    }
    let Action::Set { key, value } = &command.action else { return false };
    let current = serde_json::to_value(config).unwrap_or(Value::Null);
    current.get(key) == Some(value)
}

/// Apply a `Set` action with upstream's override rules. Returns whether the
/// change requires a restart.
pub fn apply(config: &mut Config, key: &str, value: &Value) -> bool {
    let mut json = serde_json::to_value(&*config).unwrap_or(Value::Null);
    if let Some(obj) = json.as_object_mut() {
        obj.insert(key.to_string(), value.clone());
    }
    if let Ok(new) = serde_json::from_value::<Config>(json) {
        let previous = config.clone();
        *config = new;
        config.apply_overrides(key, &previous);
    }
    key_meta(key).is_some_and(|m| m.restart)
}

/// Filter `list` by the search input.
pub fn filter(list: &[Command], input: &str, single_list: bool) -> Vec<Command> {
    let searchable: Vec<Searchable> = list
        .iter()
        .map(|c| Searchable {
            display: c.display.clone(),
            single_list_display_no_icon: c.parent.as_ref().map(|p| format!("{p} {}", c.display)),
            alias: c.alias.clone(),
        })
        .collect();
    let avail = vec![true; list.len()];
    let found = find_matching_commands(&searchable, &avail, input, single_list);
    list.iter().zip(found).filter(|(_, f)| *f).map(|(c, _)| c.clone()).collect()
}

/// The current value of `key`, as the input's default (`Config[key].toString()`).
pub fn current_value_string(config: &Config, key: &str) -> String {
    let json = serde_json::to_value(config).unwrap_or(Value::Null);
    match json.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => engine::format::js_number_to_string(n.as_f64().unwrap_or(0.0)),
        Some(v) => v.to_string(),
        None => String::new(),
    }
}

/// Convert and validate an input value against upstream's schema for `key`.
pub fn parse_input(key: &str, input: &str, config: &Config) -> Result<Value, String> {
    let current = serde_json::to_value(config).unwrap_or(Value::Null);
    let is_number = current.get(key).is_some_and(Value::is_number);
    if !is_number {
        return Ok(Value::String(input.to_string()));
    }
    // inputValueConvert: Number
    let n: f64 = if input.trim().is_empty() { 0.0 } else { input.trim().parse().map_err(|_| "Invalid number".to_string())? };
    let check = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(msg.to_string()) };
    match key {
        "time" | "words" => check(n >= 0.0 && n.fract() == 0.0, "Must be a non-negative whole number")?,
        "soundVolume" => check((0.0..=1.0).contains(&n), "Must be between 0 and 1")?,
        "minAccCustom" => check((0.0..=100.0).contains(&n), "Must be between 0 and 100")?,
        "fontSize" => check(n > 0.0, "Must be positive")?,
        "tapeMargin" => check((10.0..=90.0).contains(&n), "Must be between 10 and 90")?,
        "maxLineWidth" => check(n == 0.0 || (20.0..=1000.0).contains(&n), "Must be 0 or between 20 and 1000")?,
        "keymapSize" => check((0.5..=3.5).contains(&n), "Must be between 0.5 and 3.5")?,
        _ => check(n >= 0.0, "Must be non-negative")?,
    }
    let value = if n.fract() == 0.0 && n.abs() < 9.0e15 { Value::from(n as i64) } else { Value::from(n) };
    Ok(value)
}
