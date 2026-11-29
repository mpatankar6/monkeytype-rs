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
    /// One of the commands that aren't settings.
    Run(Run),
    /// A command that asks for text (`input: true` without a config key):
    /// `(what, prompt, initial value)`.
    RunInput(RunInput, String, String),
}

/// The `exec` of the commands that aren't settings (`lists.ts` and `lists/*`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Run {
    NextTest,
    RepeatTest,
    PractiseMissed,
    PractiseSlow,
    PractiseBoth,
    PractiseCustom,
    ToggleWordHistory,
    CopyScreenshot,
    DownloadScreenshot,
    CopyWords,
    CustomText,
    QuoteSearch,
    AddQuoteFavorite,
    RemoveQuoteFavorite,
    BailOutNo,
    BailOut,
    ShareTestSettings,
    AddThemeFavorite,
    RemoveThemeFavorite,
    ViewTypingPage,
    ViewLeaderboards,
    ViewAbout,
    ViewSettings,
    ViewAccount,
    ToggleFullscreen,
    ClearNotifications,
    ClearSwCache,
    GetSwCache,
    CopyResultStats,
    ShowFpsCounter,
    HideFpsCounter,
    FixSkillIssue,
    JoinDiscord,
    SignOut,
    LoadChallenge(usize),
    /// lists/custom-background.ts: pick an image file.
    LocalBackground,
    RemoveCustomBackground,
    /// lists/font-family.ts: pick a font file.
    LocalFont,
    RemoveLocalFont,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RunInput {
    SearchProfile,
    ImportSettings,
    ExportSettings,
    /// One of blur, brightness, saturation, opacity (lists/background-filter.ts).
    BackgroundFilter(usize),
    CustomFontName,
}

impl RunInput {
    /// The input mode's key in `CommandLineState`.
    pub fn key(self) -> String {
        match self {
            RunInput::SearchProfile => "@searchProfile".into(),
            RunInput::ImportSettings => "@importSettings".into(),
            RunInput::ExportSettings => "@exportSettings".into(),
            RunInput::BackgroundFilter(i) => format!("@backgroundFilter{i}"),
            RunInput::CustomFontName => "@customFontName".into(),
        }
    }
}

/// What `available()` of the commands reads.
pub struct Availability {
    pub test_finished: bool,
    pub signed_in: bool,
    pub can_bail_out: bool,
    /// `getCurrentQuote()` is a favorite (`None`: no quote, or not quote mode).
    pub quote_favorite: Option<bool>,
    /// The current theme is a favorite (`None` with a custom theme).
    pub theme_favorite: Option<bool>,
    pub has_event_log: bool,
    /// `FileStorage.hasFile("LocalBackgroundFile")`
    pub has_local_background: bool,
    /// `FileStorage.hasFile("LocalFontFamilyFile")`
    pub has_local_font: bool,
}

/// The upstream order of the root list (`lists.ts`): config keys, and `@`
/// for the lists that aren't settings.
const ORDER: &[&str] = &[
    "@result",
    "punctuation", "numbers", "mode", "time", "words", "quoteLength", "language",
    "@testScreen",
    "@account",
    "resultSaving", "difficulty", "quickRestart", "repeatQuotes", "blindMode", "alwaysShowWordsHistory", "singleListCommandLine",
    "minWpm", "minAcc", "minBurst", "britishEnglish", "funbox", "customLayoutfluid", "customPolyglot",
    "freedomMode", "strictSpace", "oppositeShiftMode", "stopOnError", "deleteOnError", "confidenceMode", "quickEnd", "indicateTypos",
    "compositionDisplay", "hideExtraLetters", "lazyMode", "layout", "codeUnindentOnBackspace",
    "soundVolume", "playSoundOnClick", "playSoundOnError", "playTimeWarning",
    "smoothCaret", "caretStyle", "paceCaret", "repeatedPace", "paceCaretStyle",
    "timerStyle", "liveSpeedStyle", "liveAccStyle", "liveBurstStyle", "timerColor", "timerOpacity", "highlightMode", "typedEffect",
    "tapeMode", "tapeMargin", "smoothLineScroll", "showAllLines", "typingSpeedUnit", "alwaysShowDecimalPlaces", "startGraphsAtZero",
    "maxLineWidth", "fontSize", "fontFamily", "keymapMode", "keymapStyle", "keymapLegendStyle", "keymapSize", "keymapLayout", "keymapKeys",
    "theme", "customTheme", "flipTestColors", "colorfulMode", "@themeFavorite", "@customBackground", "customBackgroundSize", "@backgroundFilter", "randomTheme",
    "showKeyTips", "showOutOfFocusWarning", "capsLockWarning", "showAverage", "showPb", "monkeyPowerLevel", "monkey",
    "@other",
    // lists the settings page opens, not in the root list
    "~autoSwitchTheme", "~themeLight", "~themeDark",
];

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

    let avail = availability();
    // a hidden key's root command, dropped once its loop body is done
    let mut truncate_to: Option<usize> = None;
    for item in ORDER {
        if let Some(n) = truncate_to.take() {
            root.truncate(n);
        }
        if let Some(list) = item.strip_prefix('@') {
            special_commands(list, &avail, config, &mut root, &mut groups);
            continue;
        }
        // in a list of its own only (the settings page's buttons)
        let hidden = item.starts_with('~');
        let key = &item.trim_start_matches('~').to_string();
        let root_len = root.len();
        if hidden {
            truncate_to = Some(root_len);
        }
        let Some(meta) = key_meta(key) else { continue };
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
        // lists/font-family.ts: "Custom font..." at the end of the fonts
        if key == "fontFamily" {
            let index = groups.len();
            groups.push(custom_font_group(&avail, config));
            list.push(Command {
                id: "customFont".into(),
                display: "Custom font...".into(),
                alias: Some("custom font options".into()),
                action: Action::Open(index),
                parent: Some(display.trim_end_matches("...").to_string()),
                fa: Some("fa-font".into()),
            });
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
        if hidden {
            truncate_to = Some(root_len);
        }
    }
    if let Some(n) = truncate_to {
        root.truncate(n);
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

/// lists/font-family.ts: the "Custom font..." subgroup.
fn custom_font_group(a: &Availability, config: &Config) -> Subgroup {
    let parent = "Custom font";
    let mut list = vec![Command {
        id: "customFontName".into(),
        display: "Custom name...".into(),
        alias: Some("custom font name".into()),
        action: Action::RunInput(RunInput::CustomFontName, "Custom name...".into(), config.font_family.replace('_', " ")),
        parent: Some(parent.into()),
        fa: Some("fa-font".into()),
    }];
    let run = |id: &str, display: &str, alias: &str, fa: &str, r: Run| Command {
        id: id.into(),
        display: display.into(),
        alias: Some(alias.into()),
        action: Action::Run(r),
        parent: Some(parent.into()),
        fa: Some(fa.into()),
    };
    if a.has_local_font {
        list.push(run("removeLocalFont", "Remove local font", "remove font", "fa-trash", Run::RemoveLocalFont));
    } else {
        list.push(run("customLocalFont", "Local font...", "upload font", "fa-file-import", Run::LocalFont));
    }
    Subgroup { title: "Custom font...".into(), config_key: None, list }
}

/// `FontNameSchema`: a known font, or up to 50 of `[a-zA-Z0-9_\-+.]`. The
/// command line checks the typed name, spaces and all.
pub fn font_name_error(input: &str) -> Option<String> {
    if FONTS.iter().any(|(name, _)| name == input) {
        return None;
    }
    if input.chars().count() > 50 {
        return Some("Too big: expected string to have <=50 characters".into());
    }
    let ok = !input.is_empty() && input.chars().all(|c| c.is_ascii_alphanumeric() || "_-+.".contains(c));
    (!ok).then(|| "Invalid string: must match pattern /^[a-zA-Z0-9_\\-+.]+$/".into())
}

/// `CustomBackgroundSchema`: the first failing check's message.
pub fn custom_background_error(input: &str) -> Option<String> {
    if input.is_empty() {
        return None;
    }
    let lower = input.to_ascii_lowercase();
    // `.url()`: an absolute url (http needs a host)
    let scheme_len = input.find(':').filter(|&i| {
        let scheme = &input[..i];
        scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    let is_url = match scheme_len {
        None => false,
        Some(i) if matches!(&lower[..i], "http" | "https") => {
            let rest = input[i + 1..].trim_start_matches('/');
            input[i + 1..].starts_with("//") && rest.split(['/', '?', '#']).next().is_some_and(|h| !h.is_empty())
        }
        Some(_) => true,
    };
    let msg = if !is_url || input.contains(char::is_whitespace) {
        "Needs to be an URI"
    } else if !(input.starts_with("https://") || input.starts_with("http://")) {
        "Unsupported protocol"
    } else if input.contains(['`', '\'', '"']) {
        "May not contain quotes"
    } else if ![".png", ".gif", ".jpeg", ".jpg", ".webp"].iter().any(|e| lower.get(1..).is_some_and(|l| l.contains(e))) {
        "Unsupported image format"
    } else if input.chars().count() > 2048 {
        "URL is too long"
    } else {
        return None;
    };
    Some(msg.into())
}

/// The command line's warning for a typed value (`validation`), if any.
pub fn input_warning(key: &str, input: &str, config: &Config) -> Option<String> {
    match key {
        "@customFontName" => font_name_error(input),
        "customBackground" => custom_background_error(input.trim()),
        k if k.starts_with('@') => None,
        _ => parse_input(key, input, config).err(),
    }
}

/// lists/background-filter.ts `exec`: the filter with one value replaced;
/// `None` leaves the config alone (an empty input, or not a number).
pub fn background_filter_with(config: &Config, index: usize, input: &str) -> Option<[f64; 4]> {
    if input.is_empty() || index > 3 {
        return None;
    }
    let value = engine::js::parse_float(input);
    if !value.is_finite() {
        return None;
    }
    let mut filter = config.custom_background_filter;
    filter[index] = value;
    Some(filter)
}

/// `available()` inputs, read from the app.
fn availability() -> Availability {
    use leptos::prelude::{GetUntracked, With, WithUntracked};
    let ui = crate::controller::ui();
    let config = ui.map(|u| u.config.get_untracked()).unwrap_or_default();
    let test_finished = ui.is_some_and(|u| u.page.get_untracked() == crate::view_model::Page::Result);
    let signed_in = crate::account::get().is_some_and(|a| a.user.with(Option::is_some));
    let quote_favorite = if signed_in && config.mode == engine::config::Mode::Quote {
        crate::controller::current_quote().map(|q| crate::quotes_ui::is_favorite(&q))
    } else {
        None
    };
    let theme_favorite = (!config.custom_theme).then(|| {
        let theme = crate::theme::current_random_theme().unwrap_or_else(|| config.theme.clone());
        config.fav_themes.contains(&theme)
    });
    Availability {
        test_finished,
        signed_in,
        can_bail_out: crate::controller::can_bail_out(),
        has_event_log: crate::controller::has_last_event_log(),
        has_local_background: ui.is_some_and(|u| u.local_background.with_untracked(Option::is_some)),
        has_local_font: ui.is_some_and(|u| u.local_font.with_untracked(Option::is_some)),
        quote_favorite,
        theme_favorite,
    }
}

/// The commands of the lists that aren't settings, at their place in `ORDER`.
fn special_commands(list: &str, a: &Availability, config: &Config, root: &mut Vec<Command>, groups: &mut Vec<Subgroup>) {
    let run = |id: &str, display: &str, alias: Option<&str>, fa: &str, r: Run| Command {
        id: id.into(),
        display: display.into(),
        alias: alias.map(String::from),
        action: Action::Run(r),
        parent: None,
        fa: (!fa.is_empty()).then(|| fa.to_string()),
    };
    let sub = |id: &str, display: &str, parent: &str, r: Run| Command {
        id: id.into(),
        display: display.into(),
        alias: None,
        action: Action::Run(r),
        parent: Some(parent.into()),
        fa: None,
    };
    match list {
        // lists/result-screen.ts
        "result" if a.test_finished => {
            root.push(run("nextTest", "Next test", Some("restart start begin type test typing"), "fa-chevron-right", Run::NextTest));
            root.push(run("repeatTest", "Repeat test", None, "fa-sync-alt", Run::RepeatTest));
            let index = groups.len();
            groups.push(Subgroup {
                title: "Practice words...".into(),
                config_key: None,
                list: vec![
                    sub("practiseWordsMissed", "missed", "Practice words", Run::PractiseMissed),
                    sub("practiseWordsSlow", "slow", "Practice words", Run::PractiseSlow),
                    sub("practiseWordsBoth", "both", "Practice words", Run::PractiseBoth),
                    sub("practiseWordsCustom", "custom...", "Practice words", Run::PractiseCustom),
                ],
            });
            root.push(Command {
                id: "practiseWords".into(),
                display: "Practice words...".into(),
                alias: None,
                action: Action::Open(index),
                parent: None,
                fa: Some("fa-exclamation-triangle".into()),
            });
            root.push(run("toggleWordHistory", "Toggle word history", None, "fa-align-left", Run::ToggleWordHistory));
            root.push(run("copyScreenshot", "Copy screenshot to clipboard", Some("copy image clipboard"), "fa-copy", Run::CopyScreenshot));
            root.push(run("downloadScreenshot", "Download screenshot", Some("save image download file"), "fa-download", Run::DownloadScreenshot));
            root.push(run("copyWordsToClipboard", "Copy words to clipboard", None, "fa-copy", Run::CopyWords));
        }
        "testScreen" => {
            root.push(run("changeCustomModeText", "Change custom text", None, "fa-align-left", Run::CustomText));
            root.push(run("viewQuoteSearchPopup", "Search for quotes", None, "fa-search", Run::QuoteSearch));
            // lists/quote-favorites.ts
            match a.quote_favorite {
                Some(false) => root.push(run("addQuoteToFavorite", "Add current quote to favorite", None, "fa-heart", Run::AddQuoteFavorite)),
                Some(true) => root.push(run("removeQuoteFromFavorite", "Remove current quote from favorite", None, "fa-heart-broken", Run::RemoveQuoteFavorite)),
                None => {}
            }
            // lists/bail-out.ts
            if a.can_bail_out {
                let index = groups.len();
                groups.push(Subgroup {
                    title: "Are you sure...".into(),
                    config_key: None,
                    list: vec![
                        sub("bailOutNo", "Nevermind", "Bail out", Run::BailOutNo),
                        sub("bailOutForSure", "Yes, I am sure", "Bail out", Run::BailOut),
                    ],
                });
                root.push(Command {
                    id: "bailOut".into(),
                    display: "Bail out...".into(),
                    alias: None,
                    action: Action::Open(index),
                    parent: None,
                    fa: Some("fa-running".into()),
                });
            }
            root.push(run("shareTestSettings", "Share test settings", None, "fa-share", Run::ShareTestSettings));
        }
        // lists/tags.ts and lists/presets.ts
        "account" => account_commands(root, groups),
        // lists/custom-background.ts
        "customBackground" => {
            let parent = "Custom background";
            let mut list = vec![Command {
                id: "setCustomBackgroundCustom".into(),
                display: "Custom background...".into(),
                alias: None,
                action: Action::Input { key: "customBackground".into(), display: "Custom background...".into() },
                parent: Some(parent.into()),
                fa: Some("fa-link".into()),
            }];
            if !a.has_local_background {
                list.push(Command {
                    alias: Some("upload background".into()),
                    fa: Some("fa-file-import".into()),
                    ..sub("customLocalBackground", "Local background...", parent, Run::LocalBackground)
                });
            }
            if a.has_local_background || !config.custom_background.is_empty() {
                list.push(Command {
                    fa: Some("fa-trash".into()),
                    ..sub("removeCustomBackground", "Remove custom background", parent, Run::RemoveCustomBackground)
                });
            }
            let index = groups.len();
            groups.push(Subgroup { title: "Custom background...".into(), config_key: None, list });
            root.push(Command {
                id: "customBackground".into(),
                display: "Custom background...".into(),
                alias: None,
                action: Action::Open(index),
                parent: None,
                fa: Some("fa-image".into()),
            });
        }
        // lists/background-filter.ts
        "backgroundFilter" => {
            let list = ["blur", "brightness", "saturation", "opacity"]
                .iter()
                .enumerate()
                .map(|(i, name)| Command {
                    id: format!("setCustomBackground{}", capitalize(name)),
                    display: format!("{name}..."),
                    alias: None,
                    action: Action::RunInput(
                        RunInput::BackgroundFilter(i),
                        format!("{name}..."),
                        engine::format::js_number_to_string(config.custom_background_filter[i]),
                    ),
                    parent: Some("Custom background filter".into()),
                    fa: Some("fa-image".into()),
                })
                .collect();
            let index = groups.len();
            groups.push(Subgroup { title: "Custom background filter...".into(), config_key: Some("customBackgroundFilter".into()), list });
            root.push(Command {
                id: "setCustomBackgroundFilter".into(),
                display: "Custom background filter...".into(),
                alias: None,
                action: Action::Open(index),
                parent: None,
                fa: Some("fa-image".into()),
            });
        }
        // lists/add-or-remove-theme-to-favorites.ts
        "themeFavorite" => match a.theme_favorite {
            Some(false) => root.push(run("addThemeToFavorite", "Add current theme to favorite", None, "fa-star", Run::AddThemeFavorite)),
            Some(true) => root.push(run("removeThemeFromFavorite", "Remove current theme from favorite", None, "far fa-star", Run::RemoveThemeFavorite)),
            None => {}
        },
        "other" => {
            // lists/load-challenge.ts
            let challenges = crate::challenges::names();
            if !challenges.is_empty() {
                let list = challenges
                    .iter()
                    .enumerate()
                    .map(|(i, (name, display))| Command {
                        id: format!("loadChallenge{}", capitalize(name)),
                        display: display.clone(),
                        alias: None,
                        action: Action::Run(Run::LoadChallenge(i)),
                        parent: Some("Load challenge".into()),
                        fa: Some("fa-award".into()),
                    })
                    .collect();
                let index = groups.len();
                groups.push(Subgroup { title: "Load challenge...".into(), config_key: Some("loadChallenge".into()), list });
                root.push(Command {
                    id: "loadChallenge".into(),
                    display: "Load challenge...".into(),
                    alias: None,
                    action: Action::Open(index),
                    parent: None,
                    fa: Some("fa-award".into()),
                });
            }
            // lists/navigation.ts
            root.push(run("viewTypingPage", "View Typing Page", Some("navigate go to start begin type test"), "fa-keyboard", Run::ViewTypingPage));
            root.push(run("viewLeaderboards", "View Leaderboards", Some("navigate go to"), "fa-crown", Run::ViewLeaderboards));
            root.push(run("viewAbout", "View About Page", Some("navigate go to"), "fa-info", Run::ViewAbout));
            root.push(run("viewSettings", "View Settings Page", Some("navigate go to"), "fa-cog", Run::ViewSettings));
            root.push(run("viewAccount", "View Account Page", Some("navigate go to stats"), "fa-user", Run::ViewAccount));
            root.push(Command {
                id: "searchProfile".into(),
                display: "Search for a profile".into(),
                alias: Some("profile user search find lookup".into()),
                action: Action::RunInput(RunInput::SearchProfile, "Search for a profile".into(), String::new()),
                parent: None,
                fa: Some("fa-search".into()),
            });
            root.push(run("toggleFullscreen", "Toggle Fullscreen", None, "fa-expand", Run::ToggleFullscreen));
            root.push(Command {
                id: "importSettingsJSON".into(),
                display: "Import settings JSON".into(),
                alias: Some("import config".into()),
                action: Action::RunInput(RunInput::ImportSettings, "Import settings JSON".into(), String::new()),
                parent: None,
                fa: Some("fa-cog".into()),
            });
            root.push(Command {
                id: "exportSettingsJSON".into(),
                display: "Export settings JSON".into(),
                alias: Some("export config".into()),
                action: Action::RunInput(RunInput::ExportSettings, "Export settings JSON".into(), serde_json::to_string(config).unwrap_or_default()),
                parent: None,
                fa: Some("fa-cog".into()),
            });
            root.push(run("clearNotifications", "Clear all notifications", Some("dismiss"), "fa-trash-alt", Run::ClearNotifications));
            root.push(run("clearSwCache", "Clear SW cache", None, "fa-cog", Run::ClearSwCache));
            root.push(run("getSwCache", "Get SW cache", None, "fa-cog", Run::GetSwCache));
            if a.has_event_log {
                root.push(run("copyResultStats", "Copy last event log (result data)", Some("stats events"), "fa-cog", Run::CopyResultStats));
            }
            let index = groups.len();
            groups.push(Subgroup {
                title: "FPS counter...".into(),
                config_key: None,
                list: vec![
                    Command { fa: Some("fa-cog".into()), ..sub("startFpsCounter", "show", "FPS counter", Run::ShowFpsCounter) },
                    Command { fa: Some("fa-cog".into()), ..sub("stopFpsCounter", "hide", "FPS counter", Run::HideFpsCounter) },
                ],
            });
            root.push(Command {
                id: "fpsCounter".into(),
                display: "FPS counter...".into(),
                alias: None,
                action: Action::Open(index),
                parent: None,
                fa: Some("fa-cog".into()),
            });
            root.push(run("fixSkillIssue", "Fix skill issue", None, "fa-wrench", Run::FixSkillIssue));
            root.push(run("joinDiscord", "Join the Discord server", None, "fa-users", Run::JoinDiscord));
            if a.signed_in {
                root.push(run("signOut", "Sign out", None, "fa-sign-out-alt", Run::SignOut));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avail(local_bg: bool, local_font: bool) -> Availability {
        Availability {
            test_finished: false,
            signed_in: false,
            can_bail_out: false,
            quote_favorite: None,
            theme_favorite: None,
            has_event_log: false,
            has_local_background: local_bg,
            has_local_font: local_font,
        }
    }

    fn group<'a>(root: &[Command], groups: &'a [Subgroup], id: &str) -> &'a Subgroup {
        let cmd = root.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no {id}"));
        let Action::Open(i) = cmd.action else { panic!("{id} opens nothing") };
        &groups[i]
    }

    fn ids(g: &Subgroup) -> Vec<&str> {
        g.list.iter().map(|c| c.id.as_str()).collect()
    }

    #[test]
    fn custom_background_list_follows_what_is_set() {
        let config = Config::default();
        let (mut root, mut groups) = (Vec::new(), Vec::new());
        special_commands("customBackground", &avail(false, false), &config, &mut root, &mut groups);
        assert_eq!(ids(group(&root, &groups, "customBackground")), ["setCustomBackgroundCustom", "customLocalBackground"]);

        let config = Config { custom_background: "https://example.com/a.png".into(), ..Config::default() };
        let (mut root, mut groups) = (Vec::new(), Vec::new());
        special_commands("customBackground", &avail(true, false), &config, &mut root, &mut groups);
        assert_eq!(ids(group(&root, &groups, "customBackground")), ["setCustomBackgroundCustom", "removeCustomBackground"]);
    }

    #[test]
    fn background_filter_inputs() {
        let config = Config::default();
        let (mut root, mut groups) = (Vec::new(), Vec::new());
        special_commands("backgroundFilter", &avail(false, false), &config, &mut root, &mut groups);
        let g = group(&root, &groups, "setCustomBackgroundFilter");
        let defaults: Vec<_> = g
            .list
            .iter()
            .map(|c| match &c.action {
                Action::RunInput(_, display, init) => format!("{display}={init}"),
                _ => String::new(),
            })
            .collect();
        assert_eq!(defaults, ["blur...=0", "brightness...=1", "saturation...=1", "opacity...=1"]);
        assert_eq!(background_filter_with(&config, 0, "2.5px"), Some([2.5, 1.0, 1.0, 1.0]));
        assert_eq!(background_filter_with(&config, 3, "0.4"), Some([0.0, 1.0, 1.0, 0.4]));
        assert_eq!(background_filter_with(&config, 1, ""), None);
        assert_eq!(background_filter_with(&config, 1, "dim"), None);
    }

    #[test]
    fn custom_font_subgroup() {
        let config = Config::default();
        let g = custom_font_group(&avail(false, false), &config);
        assert_eq!(ids(&g), ["customFontName", "customLocalFont"]);
        assert!(matches!(&g.list[0].action, Action::RunInput(RunInput::CustomFontName, _, init) if init == "Roboto Mono"));
        assert_eq!(ids(&custom_font_group(&avail(false, true), &config)), ["customFontName", "removeLocalFont"]);
    }

    #[test]
    fn font_family_list_ends_with_custom_font() {
        let (root, groups) = build(&Config::default());
        let fonts = group(&root, &groups, "changeFontFamily");
        let last = fonts.list.last().unwrap();
        assert_eq!(last.id, "customFont");
        let Action::Open(i) = last.action else { panic!() };
        assert_eq!(groups[i].title, "Custom font...");
        // the background lists sit around customBackgroundSize
        let pos = |id: &str| root.iter().position(|c| c.id == id).unwrap_or_else(|| panic!("no {id}"));
        assert!(pos("customBackground") + 1 == pos("changeCustomBackgroundSize"));
        assert!(pos("changeCustomBackgroundSize") + 1 == pos("setCustomBackgroundFilter"));
    }

    #[test]
    fn font_names_like_the_schema() {
        assert_eq!(font_name_error("Roboto_Mono"), None);
        assert_eq!(font_name_error("My-Font+2.0"), None);
        // the typed name is checked before spaces become underscores
        assert!(font_name_error("Comic Sans").is_some());
        assert!(font_name_error("").is_some());
        assert!(font_name_error(&"a".repeat(51)).is_some());
    }

    #[test]
    fn background_urls_like_the_schema() {
        assert_eq!(custom_background_error(""), None);
        assert_eq!(custom_background_error("https://example.com/bg.JPG"), None);
        assert_eq!(custom_background_error("not a url").as_deref(), Some("Needs to be an URI"));
        assert_eq!(custom_background_error("https://").as_deref(), Some("Needs to be an URI"));
        assert_eq!(custom_background_error("ftp://example.com/a.png").as_deref(), Some("Unsupported protocol"));
        assert_eq!(custom_background_error("https://e.com/a'.png").as_deref(), Some("May not contain quotes"));
        assert_eq!(custom_background_error("https://example.com/a.svg").as_deref(), Some("Unsupported image format"));
        let long = format!("https://example.com/{}.png", "a".repeat(2048));
        assert_eq!(custom_background_error(&long).as_deref(), Some("URL is too long"));
    }
}
