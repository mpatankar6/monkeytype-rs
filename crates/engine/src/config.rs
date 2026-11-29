//! Port of `Config` (`packages/schemas/src/configs.ts`) with the defaults from
//! `frontend/src/ts/constants/default-config.ts`. Field names serialize to
//! upstream's camelCase keys and enum values to upstream's strings, so a
//! Monkeytype config export can be read as-is.

use serde::{Deserialize, Serialize};

pub use crate::events::types::Mode;

/// Defines a string-valued enum that (de)serializes to upstream's literals.
macro_rules! str_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident => $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $s)] $variant),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $s),+ }
            }

            pub fn parse(s: &str) -> Option<Self> {
                match s { $($s => Some($name::$variant),)+ _ => None }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

str_enum!(SmoothCaret { Off => "off", Slow => "slow", Medium => "medium", Fast => "fast" });
str_enum!(QuickRestart { Off => "off", Esc => "esc", Tab => "tab", Enter => "enter" });
str_enum!(CaretStyle {
    Off => "off", Default => "default", Block => "block", Outline => "outline",
    Underline => "underline", Carrot => "carrot", Banana => "banana", Monkey => "monkey",
});
str_enum!(ConfidenceMode { Off => "off", On => "on", Max => "max" });
str_enum!(IndicateTypos { Off => "off", Below => "below", Replace => "replace", Both => "both" });
str_enum!(CompositionDisplay { Off => "off", Below => "below", Replace => "replace" });
str_enum!(TimerStyle {
    Off => "off", Bar => "bar", Text => "text", Mini => "mini",
    FlashText => "flash_text", FlashMini => "flash_mini",
});
str_enum!(LiveStyle { Off => "off", Text => "text", Mini => "mini" });
str_enum!(RandomTheme {
    Off => "off", On => "on", Fav => "fav", Light => "light", Dark => "dark",
    Custom => "custom", Auto => "auto",
});
str_enum!(TimerColor { Black => "black", Sub => "sub", Text => "text", Main => "main" });
str_enum!(TimerOpacity { Quarter => "0.25", Half => "0.5", ThreeQuarters => "0.75", Full => "1" });
str_enum!(StopOnError { Off => "off", Word => "word", Letter => "letter" });
str_enum!(DeleteOnError {
    Off => "off", Letter => "letter", LetterHard => "letter_hard", Word => "word", WordHard => "word_hard",
});
str_enum!(KeymapMode { Off => "off", Static => "static", React => "react", Next => "next" });
str_enum!(KeymapStyle {
    Staggered => "staggered", Alice => "alice", Matrix => "matrix", Split => "split",
    SplitMatrix => "split_matrix", Steno => "steno", StenoMatrix => "steno_matrix",
});
str_enum!(KeymapLegendStyle { Lowercase => "lowercase", Uppercase => "uppercase", Blank => "blank", Dynamic => "dynamic" });
str_enum!(KeymapKeys { Minimal => "minimal", MinimalNumrow => "minimal_numrow", Full => "full" });
str_enum!(SingleListCommandLine { Manual => "manual", On => "on" });
str_enum!(PlaySoundOnError { Off => "off", S1 => "1", S2 => "2", S3 => "3", S4 => "4" });
str_enum!(PlaySoundOnClick {
    Off => "off", S1 => "1", S2 => "2", S3 => "3", S4 => "4", S5 => "5", S6 => "6", S7 => "7",
    S8 => "8", S9 => "9", S10 => "10", S11 => "11", S12 => "12", S13 => "13", S14 => "14",
    S15 => "15", S16 => "16", S17 => "17", S18 => "18", S19 => "19", S20 => "20", S21 => "21",
    S22 => "22", S23 => "23", S24 => "24", S25 => "25", S26 => "26",
});
str_enum!(PaceCaret {
    Off => "off", Average => "average", Pb => "pb", TagPb => "tagPb", Last => "last",
    Custom => "custom", Daily => "daily",
});
str_enum!(OnOff { On => "on", Off => "off" });
str_enum!(MinWpm { Off => "off", Custom => "custom" });
str_enum!(MinAcc { Off => "off", Custom => "custom" });
str_enum!(HighlightMode {
    Off => "off", Letter => "letter", Word => "word", NextWord => "next_word",
    NextTwoWords => "next_two_words", NextThreeWords => "next_three_words",
});
str_enum!(TypedEffect { Keep => "keep", Hide => "hide", Fade => "fade", Dots => "dots" });
str_enum!(TapeMode { Off => "off", Letter => "letter", Word => "word" });
str_enum!(TypingSpeedUnit { Wpm => "wpm", Cpm => "cpm", Wps => "wps", Cps => "cps", Wph => "wph" });
str_enum!(Ads { Off => "off", Result => "result", On => "on", Sellout => "sellout" });
str_enum!(RepeatQuotes { Off => "off", Typing => "typing" });
str_enum!(OppositeShiftMode { Off => "off", On => "on", Keymap => "keymap" });
str_enum!(CustomBackgroundSize { Cover => "cover", Contain => "contain", Max => "max" });
str_enum!(MonkeyPowerLevel { Off => "off", L1 => "1", L2 => "2", L3 => "3", L4 => "4" });
str_enum!(MinBurst { Off => "off", Fixed => "fixed", Flex => "flex" });
str_enum!(ShowAverage { Off => "off", Speed => "speed", Acc => "acc", Both => "both" });
str_enum!(PlayTimeWarning { Off => "off", S1 => "1", S3 => "3", S5 => "5", S10 => "10" });
str_enum!(Difficulty { Normal => "normal", Expert => "expert", Master => "master" });

impl DeleteOnError {
    /// `Config.deleteOnError.includes("hard")`.
    pub fn is_hard(self) -> bool {
        matches!(self, Self::LetterHard | Self::WordHard)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    // test
    pub punctuation: bool,
    pub numbers: bool,
    pub words: u32,
    pub time: u32,
    pub mode: Mode,
    pub quote_length: Vec<i32>,
    pub language: String,
    pub burst_heatmap: bool,

    // behavior
    pub difficulty: Difficulty,
    pub quick_restart: QuickRestart,
    pub repeat_quotes: RepeatQuotes,
    pub result_saving: bool,
    pub blind_mode: bool,
    pub always_show_words_history: bool,
    pub single_list_command_line: SingleListCommandLine,
    pub min_wpm: MinWpm,
    pub min_wpm_custom_speed: f64,
    pub min_acc: MinAcc,
    pub min_acc_custom: f64,
    pub min_burst: MinBurst,
    pub min_burst_custom_speed: f64,
    pub british_english: bool,
    pub funbox: Vec<String>,
    pub custom_layoutfluid: Vec<String>,
    pub custom_polyglot: Vec<String>,

    // input
    pub freedom_mode: bool,
    pub strict_space: bool,
    pub opposite_shift_mode: OppositeShiftMode,
    pub stop_on_error: StopOnError,
    pub delete_on_error: DeleteOnError,
    pub confidence_mode: ConfidenceMode,
    pub quick_end: bool,
    pub indicate_typos: IndicateTypos,
    pub composition_display: CompositionDisplay,
    pub hide_extra_letters: bool,
    pub lazy_mode: bool,
    pub layout: String,
    pub code_unindent_on_backspace: bool,

    // sound
    pub sound_volume: f64,
    pub play_sound_on_click: PlaySoundOnClick,
    pub play_sound_on_error: PlaySoundOnError,
    pub play_time_warning: PlayTimeWarning,

    // caret
    pub smooth_caret: SmoothCaret,
    pub caret_style: CaretStyle,
    pub pace_caret: PaceCaret,
    pub pace_caret_custom_speed: f64,
    pub pace_caret_style: CaretStyle,
    pub repeated_pace: bool,

    // appearance
    pub timer_style: TimerStyle,
    pub live_speed_style: LiveStyle,
    pub live_acc_style: LiveStyle,
    pub live_burst_style: LiveStyle,
    pub timer_color: TimerColor,
    pub timer_opacity: TimerOpacity,
    pub highlight_mode: HighlightMode,
    pub typed_effect: TypedEffect,
    pub tape_mode: TapeMode,
    pub tape_margin: f64,
    pub smooth_line_scroll: bool,
    pub show_all_lines: bool,
    pub always_show_decimal_places: bool,
    pub typing_speed_unit: TypingSpeedUnit,
    pub start_graphs_at_zero: bool,
    pub max_line_width: f64,
    pub font_size: f64,
    pub font_family: String,
    pub keymap_mode: KeymapMode,
    pub keymap_layout: String,
    pub keymap_style: KeymapStyle,
    pub keymap_legend_style: KeymapLegendStyle,
    pub keymap_keys: KeymapKeys,
    pub keymap_size: f64,

    // theme
    pub flip_test_colors: bool,
    pub colorful_mode: bool,
    pub custom_background: String,
    pub custom_background_size: CustomBackgroundSize,
    pub custom_background_filter: [f64; 4],
    pub auto_switch_theme: bool,
    pub theme_light: String,
    pub theme_dark: String,
    pub random_theme: RandomTheme,
    pub fav_themes: Vec<String>,
    pub theme: String,
    pub custom_theme: bool,
    pub custom_theme_colors: [String; 10],

    // hide elements
    pub show_key_tips: bool,
    pub show_out_of_focus_warning: bool,
    pub caps_lock_warning: bool,
    pub show_average: ShowAverage,
    pub show_pb: bool,

    // other (hidden)
    pub account_chart: [OnOff; 4],
    pub monkey: bool,
    pub monkey_power_level: MonkeyPowerLevel,

    // ads
    pub ads: Ads,
}

impl Default for Config {
    /// `getDefaultConfig()`.
    fn default() -> Self {
        Self {
            theme: "serika_dark".into(),
            theme_light: "serika".into(),
            theme_dark: "serika_dark".into(),
            auto_switch_theme: false,
            custom_theme: false,
            custom_theme_colors: [
                "#323437", "#e2b714", "#e2b714", "#646669", "#2c2e31", "#d1d0c5", "#ca4754", "#7e2a33", "#ca4754",
                "#7e2a33",
            ]
            .map(String::from),
            fav_themes: Vec::new(),
            show_key_tips: true,
            smooth_caret: SmoothCaret::Medium,
            code_unindent_on_backspace: false,
            quick_restart: QuickRestart::Off,
            punctuation: false,
            numbers: false,
            words: 50,
            time: 30,
            mode: Mode::Time,
            quote_length: vec![1],
            language: "english".into(),
            font_size: 2.0,
            freedom_mode: false,
            difficulty: Difficulty::Normal,
            blind_mode: false,
            quick_end: false,
            caret_style: CaretStyle::Default,
            pace_caret_style: CaretStyle::Default,
            flip_test_colors: false,
            layout: "default".into(),
            funbox: Vec::new(),
            confidence_mode: ConfidenceMode::Off,
            indicate_typos: IndicateTypos::Off,
            composition_display: CompositionDisplay::Replace,
            timer_style: TimerStyle::Mini,
            live_speed_style: LiveStyle::Off,
            live_acc_style: LiveStyle::Off,
            live_burst_style: LiveStyle::Off,
            colorful_mode: false,
            random_theme: RandomTheme::Off,
            timer_color: TimerColor::Main,
            timer_opacity: TimerOpacity::Full,
            stop_on_error: StopOnError::Off,
            delete_on_error: DeleteOnError::Off,
            show_all_lines: false,
            keymap_mode: KeymapMode::Off,
            keymap_style: KeymapStyle::Staggered,
            keymap_legend_style: KeymapLegendStyle::Lowercase,
            keymap_layout: "overrideSync".into(),
            keymap_keys: KeymapKeys::Minimal,
            keymap_size: 1.0,
            font_family: "Roboto_Mono".into(),
            smooth_line_scroll: false,
            always_show_decimal_places: false,
            always_show_words_history: false,
            single_list_command_line: SingleListCommandLine::On,
            caps_lock_warning: true,
            play_sound_on_error: PlaySoundOnError::Off,
            play_sound_on_click: PlaySoundOnClick::Off,
            sound_volume: 0.5,
            start_graphs_at_zero: true,
            show_out_of_focus_warning: true,
            pace_caret: PaceCaret::Off,
            pace_caret_custom_speed: 100.0,
            repeated_pace: true,
            account_chart: [OnOff::On; 4],
            min_wpm: MinWpm::Off,
            min_wpm_custom_speed: 100.0,
            highlight_mode: HighlightMode::Letter,
            typed_effect: TypedEffect::Keep,
            typing_speed_unit: TypingSpeedUnit::Wpm,
            ads: Ads::Result,
            hide_extra_letters: false,
            strict_space: false,
            min_acc: MinAcc::Off,
            min_acc_custom: 90.0,
            monkey: false,
            repeat_quotes: RepeatQuotes::Off,
            result_saving: true,
            opposite_shift_mode: OppositeShiftMode::Off,
            custom_background: String::new(),
            custom_background_size: CustomBackgroundSize::Cover,
            custom_background_filter: [0.0, 1.0, 1.0, 1.0],
            custom_layoutfluid: vec!["qwerty".into(), "dvorak".into(), "colemak".into()],
            custom_polyglot: vec!["english".into(), "spanish".into(), "french".into(), "german".into()],
            monkey_power_level: MonkeyPowerLevel::Off,
            min_burst: MinBurst::Off,
            min_burst_custom_speed: 100.0,
            burst_heatmap: false,
            british_english: false,
            lazy_mode: false,
            show_average: ShowAverage::Off,
            show_pb: false,
            tape_mode: TapeMode::Off,
            tape_margin: 50.0,
            max_line_width: 0.0,
            play_time_warning: PlayTimeWarning::Off,
        }
    }
}

impl Config {
    /// A stored (possibly partial or outdated) config: missing keys and
    /// invalid values take their defaults, unknown keys are dropped.
    pub fn from_partial_json(stored: &serde_json::Value) -> Config {
        let mut merged = serde_json::to_value(Config::default()).unwrap_or_default();
        if let (Some(m), Some(stored)) = (merged.as_object_mut(), stored.as_object()) {
            for (key, value) in stored {
                let Some(default) = m.get(key).cloned() else { continue };
                m.insert(key.clone(), value.clone());
                if serde_json::from_value::<Config>(serde_json::Value::Object(m.clone())).is_err() {
                    m.insert(key.clone(), default);
                }
            }
        }
        serde_json::from_value(merged).unwrap_or_default()
    }

    /// `getMode2(config, quote)`.
    pub fn mode2(&self, quote_id: Option<i64>) -> String {
        match self.mode {
            Mode::Time => self.time.to_string(),
            Mode::Words => self.words.to_string(),
            Mode::Custom => "custom".into(),
            Mode::Zen => "zen".into(),
            Mode::Quote => quote_id.unwrap_or(-1).to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_configs_keep_their_valid_keys() {
        let c = Config::from_partial_json(&serde_json::json!({
            "quickRestart": "tab",
            "punctuation": true,
            "time": "not a number",
            "mode": "nonsense",
            "removedKey": 1
        }));
        assert_eq!(c.quick_restart, QuickRestart::Tab);
        assert!(c.punctuation);
        assert_eq!(c.time, Config::default().time);
        assert_eq!(c.mode, Config::default().mode);
        assert_eq!(Config::from_partial_json(&serde_json::json!("junk")), Config::default());
    }

    #[test]
    fn default_roundtrips_through_upstream_json_shape() {
        let json = serde_json::to_value(Config::default()).unwrap();
        assert_eq!(json["mode"], "time");
        assert_eq!(json["deleteOnError"], "off");
        assert_eq!(json["quoteLength"], serde_json::json!([1]));
        assert_eq!(json["timerOpacity"], "1");
        assert_eq!(json["paceCaret"], "off");
        assert_eq!(json.as_object().unwrap().len(), 94); // upstream ConfigSchema has 94 keys
        let back: Config = serde_json::from_value(json).unwrap();
        assert_eq!(back, Config::default());
    }

    #[test]
    fn mode2() {
        let mut c = Config::default();
        assert_eq!(c.mode2(None), "30");
        c.mode = Mode::Quote;
        assert_eq!(c.mode2(None), "-1");
        assert_eq!(c.mode2(Some(42)), "42");
    }
}

/// A config key upstream's setters and command line address by name.
pub type ConfigKey = &'static str;

impl Config {
    /// The `overrideConfig` rules from `config/metadata.tsx`, applied after
    /// `key` was set: other settings that change along with it.
    pub fn apply_overrides(&mut self, key: &str, previous: &Config) {
        match key {
            "words" if previous.mode != Mode::Words => self.mode = Mode::Words,
            "time" if previous.mode != Mode::Time => self.mode = Mode::Time,
            "quoteLength" if previous.mode != Mode::Quote => self.mode = Mode::Quote,
            "mode" if matches!(self.mode, Mode::Custom | Mode::Quote | Mode::Zen) => {
                self.numbers = false;
                self.punctuation = false;
            }
            "minWpmCustomSpeed" if previous.min_wpm != MinWpm::Custom => self.min_wpm = MinWpm::Custom,
            "minAccCustom" if previous.min_acc != MinAcc::Custom => self.min_acc = MinAcc::Custom,
            "freedomMode" if self.freedom_mode => self.confidence_mode = ConfidenceMode::Off,
            "stopOnError" if self.stop_on_error != StopOnError::Off => {
                self.confidence_mode = ConfidenceMode::Off;
                self.delete_on_error = DeleteOnError::Off;
            }
            "deleteOnError" if self.delete_on_error != DeleteOnError::Off => {
                self.confidence_mode = ConfidenceMode::Off;
                self.stop_on_error = StopOnError::Off;
            }
            "confidenceMode" if self.confidence_mode != ConfidenceMode::Off => {
                self.freedom_mode = false;
                self.stop_on_error = StopOnError::Off;
                self.delete_on_error = DeleteOnError::Off;
            }
            "paceCaretCustomSpeed" if previous.pace_caret != PaceCaret::Custom => self.pace_caret = PaceCaret::Custom,
            "liveSpeedStyle" if self.live_speed_style == LiveStyle::Text => self.monkey = false,
            "liveAccStyle" if self.live_acc_style == LiveStyle::Text => self.monkey = false,
            "tapeMode" if self.tape_mode != TapeMode::Off => self.show_all_lines = false,
            "keymapLayout" | "keymapStyle" | "keymapLegendStyle" | "keymapKeys" | "keymapSize"
                if previous.keymap_mode == KeymapMode::Off =>
            {
                self.keymap_mode = KeymapMode::Static
            }
            "theme" if previous.custom_theme => self.custom_theme = false,
            "theme" | "customTheme" | "customThemeColors" => {
                // disableAutoSwitchTheme
                if key != "customTheme" || self.custom_theme != previous.custom_theme {
                    self.auto_switch_theme = false;
                }
            }
            _ => {}
        }
    }

    /// One key's value, as upstream's JSON.
    pub fn get_json(&self, key: &str) -> Option<serde_json::Value> {
        serde_json::to_value(self).ok()?.get(key).cloned()
    }

    /// `setConfig(key, value)`: one key from JSON, then the override rules.
    /// False when there is no such key or the value doesn't fit it.
    pub fn set_json(&mut self, key: &str, value: serde_json::Value) -> bool {
        let Ok(serde_json::Value::Object(mut map)) = serde_json::to_value(&*self) else { return false };
        if !map.contains_key(key) {
            return false;
        }
        map.insert(key.to_string(), value);
        match serde_json::from_value::<Config>(serde_json::Value::Object(map)) {
            Ok(next) => {
                let previous = std::mem::replace(self, next);
                self.apply_overrides(key, &previous);
                true
            }
            Err(_) => false,
        }
    }

    /// Set a key by applying `f`, then upstream's override rules for it.
    pub fn set_with_overrides(&mut self, key: &str, f: impl FnOnce(&mut Config)) {
        let previous = self.clone();
        f(self);
        self.apply_overrides(key, &previous);
    }
}

#[cfg(test)]
mod override_tests {
    use super::*;

    #[test]
    fn overrides_follow_upstream_metadata() {
        let mut c = Config { punctuation: true, numbers: true, ..Config::default() };
        c.set_with_overrides("mode", |c| c.mode = Mode::Zen);
        assert!(!c.punctuation && !c.numbers);

        let mut c = Config::default();
        c.set_with_overrides("words", |c| c.words = 25);
        assert_eq!(c.mode, Mode::Words);

        let mut c = Config { confidence_mode: ConfidenceMode::On, ..Config::default() };
        c.set_with_overrides("stopOnError", |c| c.stop_on_error = StopOnError::Letter);
        assert_eq!(c.confidence_mode, ConfidenceMode::Off);
        assert_eq!(c.delete_on_error, DeleteOnError::Off);

        let mut c = Config { freedom_mode: true, stop_on_error: StopOnError::Word, ..Config::default() };
        c.set_with_overrides("confidenceMode", |c| c.confidence_mode = ConfidenceMode::Max);
        assert!(!c.freedom_mode);
        assert_eq!(c.stop_on_error, StopOnError::Off);
    }
}
