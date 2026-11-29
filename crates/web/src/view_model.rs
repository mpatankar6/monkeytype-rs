//! What the page renders, derived from the engine.

use engine::{
    config::{Config, Mode},
    format::Formatting,
    session::FinishOutcome,
};
use leptos::prelude::*;

/// `states/test.ts` signals for the modes notice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TestNoticeState {
    /// `getPaceCaretWpm()`.
    pub pace_wpm: Option<f64>,
    pub repeated: bool,
    pub pace_repeat: bool,
    pub words_have_tab: bool,
    pub words_have_newline: bool,
    /// `getMode2(Config, getCurrentQuote())`.
    pub mode2: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Test,
    Result,
    Settings,
    About,
    Login,
    Account,
    Leaderboards,
    /// `/profile/:uidOrName` (the name is in `profile.rs`).
    Profile,
    /// `/profile`: the lookup.
    ProfileSearch,
    /// `/account-settings?tab=`.
    AccountSettings,
    Friends,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WordVm {
    pub index: usize,
    /// The word's `<letter>` elements.
    pub html: String,
    pub typed: bool,
    pub active: bool,
    pub error: bool,
    /// The word's resolved direction (`dir`), "ltr" or "rtl".
    pub dir: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartVm {
    pub labels: Vec<String>,
    pub wpm: Vec<f64>,
    /// `getRawHistory(eventLog)`; empty on the account page's chart.
    pub raw: Vec<f64>,
    pub burst: Vec<f64>,
    pub err: Vec<u32>,
}

/// The result stats' hover texts.
#[derive(Debug, Clone, PartialEq)]
pub struct Balloons {
    pub wpm: Option<String>,
    pub acc: String,
    pub raw: Option<String>,
    pub consistency: String,
    pub time: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResultVm {
    pub balloons: Balloons,
    pub unit: String,
    pub wpm: String,
    pub acc: String,
    pub raw: String,
    pub consistency: String,
    pub characters: String,
    pub time: String,
    pub test_type: Vec<String>,
    pub other: Vec<String>,
    /// See [`ResultVm::daily_leaderboard_search`].
    pub daily_lb_search: String,
    pub chart: ChartVm,
    /// The quote typed, in quote mode.
    pub quote: Option<engine::words::data::Quote>,
    /// The words history, one HTML string per word.
    pub history: Vec<String>,
    /// Each history word's burst (`getWordBurstHistory`), aligned with `history`.
    pub history_bursts: Vec<Option<f64>>,
    pub show_history: bool,
    /// `"N% afk"`, or empty.
    pub time_afk: String,
    /// `TodayTracker.getString()`.
    pub time_today: String,
}

impl ResultVm {
    /// The daily leaderboard link's search: `type=daily`, the result's
    /// language and mode2, and `goToUserPage`.
    pub fn daily_leaderboard_search(language: &str, mode2: &str) -> String {
        let enc = engine::strings::encode_uri_component;
        format!("type=daily&language={}&mode2={}&goToUserPage=true", enc(language), enc(mode2))
    }

    pub fn from_outcome(o: &FinishOutcome, config: &Config, fmt: Formatting) -> Self {
        let r = &o.result;
        let speed = |w: f64| if w >= 1000.0 { "Infinite".to_string() } else { fmt.typing_speed(Some(w), None) };

        // getTestType
        let mut test_type = vec![match r.mode {
            Mode::Time => format!("time {}", r.mode2),
            Mode::Words => format!("words {}", r.mode2),
            Mode::Quote => "quote".to_string(),
            Mode::Zen => "zen".to_string(),
            Mode::Custom => "custom".to_string(),
        }];
        let ignores_language = engine::funbox::get_funboxes(&r.funbox)
            .is_ok_and(|f| f.iter().any(|f| f.has_property(engine::funbox::types::FunboxProperty::IgnoresLanguage)));
        if r.mode != Mode::Custom && !ignores_language {
            test_type.push(r.language.replace('_', " "));
        }
        if r.punctuation {
            test_type.push("punctuation".into());
        }
        if r.numbers {
            test_type.push("numbers".into());
        }
        if r.blind_mode {
            test_type.push("blind".into());
        }
        if r.lazy_mode {
            test_type.push("lazy".into());
        }
        if !r.funbox.is_empty() {
            test_type.push(r.funbox.iter().map(|f| f.replace('_', " ")).collect::<Vec<_>>().join(", "));
        }
        if r.difficulty == "expert" || r.difficulty == "master" {
            test_type.push(r.difficulty.clone());
        }
        if config.stop_on_error != engine::config::StopOnError::Off {
            test_type.push(format!("stop on {}", config.stop_on_error.as_str()));
        }
        if config.delete_on_error != engine::config::DeleteOnError::Off {
            test_type.push(format!("delete on {}", config.delete_on_error.as_str().replace('_', " ")));
        }

        // getOther
        let mut other = Vec::new();
        if o.difficulty_failed {
            other.push(format!("failed ({})", o.fail_reason));
        }
        if o.afk_detected {
            other.push("afk detected".into());
        }
        let invalid = o.invalid.as_ref().is_some_and(|i| *i != engine::result::Invalid::DifficultyFailed);
        if invalid {
            let words10 = r.mode == Mode::Words && r.mode2 == "10";
            let out_of_range = |w: f64| w < 0.0 || (w > 350.0 && r.mode != Mode::Words && r.mode2 != "10") || (w > 420.0 && words10);
            let mut extra = Vec::new();
            if out_of_range(r.wpm) {
                extra.push("wpm");
            }
            if out_of_range(r.raw_wpm) {
                extra.push("raw");
            }
            if r.acc < 75.0 || r.acc > 100.0 {
                extra.push("accuracy");
            }
            other.push(if extra.is_empty() { "invalid".into() } else { format!("invalid ({})", extra.join(",")) });
        }
        if o.is_repeated {
            other.push("repeated".into());
        }
        if r.bailed_out {
            other.push("bailed out".into());
        }
        if o.too_short {
            other.push("too short".into());
        }

        // the stats' balloons
        let decimals = config.always_show_decimal_places;
        let unit = config.typing_speed_unit.as_str();
        let n = engine::format::js_number_to_string;
        let speed_balloon = |w: f64| -> Option<String> {
            if decimals {
                return (unit != "wpm").then(|| format!("{} wpm", engine::js::to_fixed(w, 2)));
            }
            let mut t = format!("{} {unit}", fmt.typing_speed(Some(w), Some(true)));
            if unit != "wpm" {
                t.push_str(&format!(" ({} wpm)", engine::js::to_fixed(w, 2)));
            }
            Some(t)
        };
        let counts = engine::events::stats::get_accuracy(&o.event_log, None);
        let counts_text = format!("{} correct\n{} incorrect", counts.correct, counts.incorrect);
        let acc_balloon = if decimals {
            counts_text
        } else {
            let acc = if r.acc == 100.0 { "100%".to_string() } else { fmt.percentage(Some(r.acc), Some(true)) };
            format!("{acc}\n{counts_text}")
        };
        let consistency_balloon = if decimals {
            format!("{} key", fmt.percentage(Some(r.key_consistency), Some(true)))
        } else {
            format!("{}% ({}% key)", n(r.consistency), n(r.key_consistency))
        };
        let afk_percent = {
            let p = engine::js::round_to2(r.afk_duration as f64 / r.test_duration * 100.0);
            if p.is_finite() { p } else { 0.0 }
        };
        let afk = format!("{}s afk {}%", r.afk_duration, n(afk_percent));
        let time_balloon = if decimals { afk } else { format!("{}s ({afk})", n(engine::js::round_to2(r.test_duration))) };
        let balloons = Balloons {
            wpm: speed_balloon(r.wpm),
            acc: acc_balloon,
            raw: speed_balloon(r.raw_wpm),
            consistency: consistency_balloon,
            time: time_balloon,
        };

        let labels = engine::events::stats::get_timer_boundary_labels(&o.event_log, true);
        Self {
            balloons,
            unit: config.typing_speed_unit.as_str().to_string(),
            wpm: speed(r.wpm),
            acc: if r.acc == 100.0 { "100%".into() } else { fmt.accuracy(Some(r.acc), None) },
            raw: speed(r.raw_wpm),
            consistency: fmt.percentage(Some(r.consistency), None),
            characters: format!("{}/{}/{}/{}", r.char_stats[0], r.char_stats[1], r.char_stats[2], r.char_stats[3]),
            time: {
                // ResultSecondaryStats timeText
                let d = r.test_duration;
                let decimals = config.always_show_decimal_places;
                let rounded = if decimals { engine::js::round_to2(d) } else { engine::js::math_round(d) };
                if d > 61.0 {
                    engine::live_stats::seconds_to_string(rounded, false, false, engine::live_stats::Delimiter::Colon, true, false)
                } else if decimals {
                    format!("{}s", engine::js::to_fixed(rounded, 2))
                } else {
                    format!("{}s", engine::format::js_number_to_string(rounded))
                }
            },
            time_afk: {
                let p = engine::js::round_to2((r.afk_duration as f64 / r.test_duration) * 100.0);
                let p = if p.is_finite() { p } else { 0.0 };
                if p > 0.0 { format!("{}% afk", engine::format::js_number_to_string(p)) } else { String::new() }
            },
            time_today: String::new(),
            test_type,
            other,
            daily_lb_search: Self::daily_leaderboard_search(&r.language, &r.mode2),
            chart: ChartVm {
                labels,
                wpm: r.chart_data.wpm.clone(),
                raw: engine::events::stats::get_raw_history(&o.event_log),
                burst: r.chart_data.burst.clone(),
                err: r.chart_data.err.clone(),
            },
            quote: None,
            history: Vec::new(),
            history_bursts: Vec::new(),
            show_history: config.always_show_words_history,
        }
    }
}

/// The replay panel (`replayState`).
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayVm {
    /// "start", "playing" or "paused".
    pub play_state: &'static str,
    pub words: Vec<engine::replay::ReplayWord>,
    pub stats: String,
}

/// The live timer and stats (`LiveStatsMini`, `LiveStatsText*`, `BarTimerProgress`).
#[derive(Debug, Clone, PartialEq)]
pub struct LiveVm {
    pub timer: String,
    pub flash_hidden: bool,
    pub speed: String,
    pub acc: String,
    pub burst: String,
    /// `(width vw, duration ms, linear)`.
    pub bar: (f64, u32, bool),
    /// `currentLiveStats.wpm` and `.raw`.
    pub wpm: f64,
    pub raw: f64,
    /// `currentLiveStats.seconds`.
    pub seconds: f64,
}

/// Where the caret goes (`Caret.goTo`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaretPos {
    pub left: f64,
    pub top: f64,
    /// Full-width styles take the letter's width.
    pub width: Option<f64>,
    /// `smoothCaret` duration in ms.
    pub duration: u32,
}

/// Signals shared by the page.
#[derive(Clone, Copy)]
pub struct Ui {
    pub page: RwSignal<Page>,
    pub words: RwSignal<Vec<WordVm>>,
    pub caret: RwSignal<Option<CaretPos>>,
    pub pace_caret: RwSignal<Option<CaretPos>>,
    pub wrapper_height: RwSignal<Option<f64>>,
    /// Tape mode: `#words`' left margin and its scroll duration in ms.
    pub tape_margin: RwSignal<Option<(f64, u32)>>,
    /// `isLanguageRightToLeft()`.
    pub language_rtl: RwSignal<bool>,
    /// `isJoiningScript()`.
    pub joining_script: RwSignal<bool>,
    pub live: RwSignal<Option<LiveVm>>,
    pub test_active: RwSignal<bool>,
    /// `isFocusMode()`: everything but the test hidden while typing, until the
    /// mouse moves (`FocusModeExit`).
    pub focus_mode: RwSignal<bool>,
    /// `isCapsLockOn()`.
    pub caps_lock: RwSignal<bool>,
    /// `getMemoryTimerDuration()`: seconds left to memorise, `None` when off.
    pub memory_timer: RwSignal<Option<i64>>,
    /// The layoutfluid timer's text and whether it shows.
    pub layoutfluid_timer: RwSignal<(String, bool)>,
    /// `isWordsHidden()` (memory, once the test starts).
    pub words_hidden: RwSignal<bool>,
    /// `isWordsWrapperHidden()` (memory, once the time to memorise is up).
    pub words_wrapper_hidden: RwSignal<bool>,
    /// Bumped by the "Toggle word history" command.
    pub history_toggle: RwSignal<u32>,
    /// `isTestInitFailed()`, with `getTestInitError()`.
    pub test_init_failed: RwSignal<Option<String>>,
    pub focused: RwSignal<bool>,
    pub result: RwSignal<Option<ResultVm>>,
    pub config: RwSignal<Config>,
    /// `(id, message, level, customTitle)`: level 0 notice, 1 success, 2 error.
    pub notifications: RwSignal<Vec<(u32, String, u8, Option<String>)>>,
    pub next_notification: RwSignal<u32>,
    /// `getNotificationHistory()`: oldest first, the last 25.
    pub notification_history: RwSignal<Vec<HistoryEntry>>,
    /// `FileStorage` "LocalFontFamilyFile" (a data URL)
    pub local_font: RwSignal<Option<String>>,
    /// the current language's `preferredFont`
    pub preferred_font: RwSignal<Option<String>>,
    /// `FileStorage` "LocalBackgroundFile" (a data URL)
    pub local_background: RwSignal<Option<String>>,
    /// `isCustomBackgroundLoaded()`
    pub custom_background_loaded: RwSignal<bool>,
    /// `keymapLayoutObject()`
    pub keymap_layout: RwSignal<Option<crate::keymap::LayoutObject>>,
    /// `getKeymapHighlightKey()`
    pub keymap_highlight: RwSignal<Option<String>>,
    /// `getKeymapFlashState`: key -> (tick, correct)
    pub keymap_flash: RwSignal<std::collections::HashMap<String, (u32, bool)>>,
    /// `wordsHaveNumbers()`
    pub words_have_numbers: RwSignal<bool>,
    /// `replayState`: None while closed.
    pub replay: RwSignal<Option<ReplayVm>>,
    /// `getIsScreenshotting()`.
    pub screenshotting: RwSignal<bool>,
    /// `getCustomTextIndicator()`: the loaded saved text's name and whether it is long.
    pub custom_text_indicator: RwSignal<Option<(String, bool)>>,
    /// The test state the modes notice reads, set when a test is prepared.
    pub test_notice: RwSignal<TestNoticeState>,
    /// `resultState.crown`.
    pub crown: RwSignal<Option<crate::account::Crown>>,
    /// `resultState.canRetrySaving`.
    pub can_retry_saving: RwSignal<bool>,
    /// `resultState.dailyLeaderboardRank`: where the saved result landed today.
    pub daily_lb_rank: RwSignal<Option<i64>>,
}

impl Ui {
    /// `setFocusMode`.
    pub fn set_focus_mode(&self, value: bool) {
        if self.focus_mode.get_untracked() != value {
            self.focus_mode.set(value);
        }
    }

    pub fn new() -> Self {
        Self {
            page: RwSignal::new(Page::Test),
            words: RwSignal::new(Vec::new()),
            caret: RwSignal::new(None),
            pace_caret: RwSignal::new(None),
            wrapper_height: RwSignal::new(None),
            tape_margin: RwSignal::new(None),
            language_rtl: RwSignal::new(false),
            joining_script: RwSignal::new(false),
            live: RwSignal::new(None),
            test_active: RwSignal::new(false),
            focus_mode: RwSignal::new(false),
            caps_lock: RwSignal::new(false),
            memory_timer: RwSignal::new(None),
            layoutfluid_timer: RwSignal::new((String::new(), false)),
            words_hidden: RwSignal::new(false),
            words_wrapper_hidden: RwSignal::new(false),
            history_toggle: RwSignal::new(0),
            test_init_failed: RwSignal::new(None),
            focused: RwSignal::new(true),
            result: RwSignal::new(None),
            config: RwSignal::new(Config::default()),
            notifications: RwSignal::new(Vec::new()),
            next_notification: RwSignal::new(0),
            notification_history: RwSignal::new(Vec::new()),
            local_font: RwSignal::new(crate::controller::file_load(crate::controller::LOCAL_FONT_KEY)),
            local_background: RwSignal::new(crate::controller::file_load(crate::controller::LOCAL_BACKGROUND_KEY)),
            custom_background_loaded: RwSignal::new(false),
            keymap_layout: RwSignal::new(None),
            keymap_highlight: RwSignal::new(None),
            keymap_flash: RwSignal::new(Default::default()),
            words_have_numbers: RwSignal::new(false),
            replay: RwSignal::new(None),
            screenshotting: RwSignal::new(false),
            custom_text_indicator: RwSignal::new(None),
            test_notice: RwSignal::new(TestNoticeState::default()),
            crown: RwSignal::new(None),
            can_retry_saving: RwSignal::new(false),
            daily_lb_rank: RwSignal::new(None),
            preferred_font: RwSignal::new(None),
        }
    }

    /// `showNoticeNotification(message)`: gone after 3s.
    pub fn notify(&self, message: String) {
        self.push_notification(message, 0);
    }

    /// `showSuccessNotification(message)`.
    pub fn notify_success(&self, message: String) {
        self.push_notification(message, 1);
    }

    /// `showErrorNotification(message)`: stays until clicked.
    pub fn notify_error(&self, message: String) {
        self.push_notification(message, 2);
    }

    fn push_notification(&self, message: String, level: u8) {
        self.notify_with(message, level, None, 3000);
    }

    /// `showErrorNotification(prefix, { response })`: "<prefix>: <message>",
    /// with the status kept for "copy details".
    pub fn notify_response_error(&self, prefix: &str, status: u16, body: &serde_json::Value) {
        let message = format!("{prefix}: {}", body["message"].as_str().unwrap_or("Unknown error"));
        self.notify_full(message.clone(), engine::search::escape_html(&message), 2, None, 0, Some(response_details(status, body)));
    }

    /// A notification with `customTitle` and `durationMs` (0: stays until
    /// clicked, like errors).
    pub fn notify_with(&self, message: String, level: u8, custom_title: Option<&str>, duration_ms: i32) {
        let html = engine::search::escape_html(&message);
        self.notify_html(message, html, level, custom_title, duration_ms);
    }

    /// A notification whose message is html (`useInnerHtml`); `text` is
    /// what the history keeps.
    pub fn notify_html(&self, text: String, message: String, level: u8, custom_title: Option<&str>, duration_ms: i32) {
        self.notify_full(text, message, level, custom_title, duration_ms, None);
    }

    fn notify_full(&self, text: String, message: String, level: u8, custom_title: Option<&str>, duration_ms: i32, details: Option<serde_json::Value>) {
        let title = custom_title.unwrap_or(match level {
            1 => "Success",
            2 => "Error",
            _ => "Notice",
        });
        self.notification_history.update(|h| {
            h.push(HistoryEntry { title: title.to_string(), message: text, level, details });
            if h.len() > 25 {
                let extra = h.len() - 25;
                h.drain(..extra);
            }
        });
        let id = self.next_notification.get_untracked();
        self.next_notification.set(id + 1);
        self.notifications.update(|n| n.insert(0, (id, message, level, custom_title.map(String::from))));
        if level == 2 || duration_ms == 0 {
            return;
        }
        let notifications = self.notifications;
        let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
            notifications.update(|n| n.retain(|(i, _, _, _)| *i != id));
        });
        if let Some(w) = web_sys::window() {
            use wasm_bindgen::JsCast;
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), duration_ms + 250);
        }
    }
}

/// A `NotificationHistoryEntry`.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub title: String,
    pub message: String,
    pub level: u8,
    pub details: Option<serde_json::Value>,
}

impl HistoryEntry {
    /// `copyDetails`: the title, message and details as 2-space json.
    pub fn details_json(&self) -> String {
        let data = serde_json::json!({ "title": self.title, "message": self.message, "details": self.details });
        serde_json::to_string_pretty(&data).unwrap_or_default()
    }
}

/// The details a response adds: its status, and the validation errors of
/// a 422 (`additionalDetails` is undefined, so json leaves it out).
pub fn response_details(status: u16, body: &serde_json::Value) -> serde_json::Value {
    let mut details = serde_json::json!({ "status": status });
    if status == 422 && !body["validationErrors"].is_null() {
        details["validationErrors"] = body["validationErrors"].clone();
    }
    details
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}

/// One words-history word as HTML (`ResultWordsHistory.tsx`, `result-words.ts`).
pub fn history_word_html(w: &engine::words_history::HistoryWord, fmt: Formatting) -> String {
    use engine::words_history::HistoryLetterState as S;
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let mut letters = String::new();
    for l in &w.letters {
        let mut class = match l.state {
            Some(S::Correct) => "correct",
            Some(S::Corrected) => "corrected",
            Some(S::Incorrect) if l.extra => "incorrect extra",
            Some(S::Incorrect) => "incorrect",
            None => "",
        }
        .to_string();
        if l.extra_corrected {
            class.push_str(" extraCorrected");
        }
        letters.push_str(&format!("<letter class=\"{class}\">{}</letter>", esc(&l.ch)));
    }
    let burst = w
        .burst
        .map(|b| if b.is_finite() { fmt.typing_speed(Some(b), Some(false)) } else { "Infinite".into() })
        .unwrap_or_default();
    format!(
        "<div class=\"word{}\" title=\"{} {}\">{letters}</div>",
        if w.error { " error" } else { "" },
        esc(&w.input),
        burst
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn notification_details_copy_like_upstream() {
        use super::{HistoryEntry, response_details};
        let body = serde_json::json!({ "message": "Invalid request", "validationErrors": ["\"name\" Required"] });
        assert_eq!(response_details(500, &body), serde_json::json!({ "status": 500 }));
        let entry = HistoryEntry { title: "Error".into(), message: "Failed: Invalid request".into(), level: 2, details: Some(response_details(422, &body)) };
        assert_eq!(
            entry.details_json(),
            "{\n  \"title\": \"Error\",\n  \"message\": \"Failed: Invalid request\",\n  \"details\": {\n    \"status\": 422,\n    \"validationErrors\": [\n      \"\\\"name\\\" Required\"\n    ]\n  }\n}"
        );
    }

    use super::*;

    #[test]
    fn daily_leaderboard_link_goes_to_the_user() {
        assert_eq!(ResultVm::daily_leaderboard_search("english", "15"), "type=daily&language=english&mode2=15&goToUserPage=true");
        assert_eq!(ResultVm::daily_leaderboard_search("english 1k", "60"), "type=daily&language=english%201k&mode2=60&goToUserPage=true");
    }
}
