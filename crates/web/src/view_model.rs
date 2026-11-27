//! What the page renders, derived from the engine.

use engine::{
    config::{Config, Mode},
    format::Formatting,
    session::FinishOutcome,
};
use leptos::prelude::*;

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
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartVm {
    pub labels: Vec<String>,
    pub wpm: Vec<f64>,
    pub burst: Vec<f64>,
    pub err: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResultVm {
    pub unit: String,
    pub wpm: String,
    pub acc: String,
    pub raw: String,
    pub consistency: String,
    pub characters: String,
    pub time: String,
    pub test_type: Vec<String>,
    pub other: Vec<String>,
    pub chart: ChartVm,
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
    pub fn from_outcome(o: &FinishOutcome, config: &Config, fmt: Formatting) -> Self {
        let r = &o.result;
        let speed = |w: f64| if w >= 1000.0 { "Infinite".to_string() } else { fmt.typing_speed(Some(w), None) };

        let mut test_type = vec![match r.mode {
            Mode::Time => format!("time {}", r.mode2),
            Mode::Words => format!("words {}", r.mode2),
            Mode::Quote => "quote".to_string(),
            Mode::Zen => "zen".to_string(),
            Mode::Custom => "custom".to_string(),
        }];
        test_type.push(r.language.replace('_', " "));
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
        if r.difficulty != "normal" {
            test_type.push(r.difficulty.clone());
        }
        for f in &r.funbox {
            test_type.push(f.replace('_', " "));
        }

        let mut other = Vec::new();
        if let Some(inv) = &o.invalid {
            other.push(match inv {
                engine::result::Invalid::DifficultyFailed => format!("failed ({})", o.fail_reason),
                engine::result::Invalid::Afk => "afk detected".into(),
                engine::result::Invalid::TooShort => "too short".into(),
                engine::result::Invalid::Repeated => "repeated".into(),
                _ => "invalid".into(),
            });
        }

        let labels = engine::events::stats::get_timer_boundary_labels(&o.event_log, true);
        Self {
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
            chart: ChartVm {
                labels,
                wpm: r.chart_data.wpm.clone(),
                burst: r.chart_data.burst.clone(),
                err: r.chart_data.err.clone(),
            },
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
    pub live: RwSignal<Option<LiveVm>>,
    pub test_active: RwSignal<bool>,
    pub focused: RwSignal<bool>,
    pub result: RwSignal<Option<ResultVm>>,
    pub config: RwSignal<Config>,
    /// `(id, message, is_error)`
    /// `(id, message, level)`: level 0 notice, 1 success, 2 error.
    pub notifications: RwSignal<Vec<(u32, String, u8)>>,
    pub next_notification: RwSignal<u32>,
    /// `getNotificationHistory()`: (title, message, level), oldest first,
    /// the last 25.
    pub notification_history: RwSignal<Vec<(String, String, u8)>>,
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
    /// `resultState.crown`.
    pub crown: RwSignal<Option<crate::account::Crown>>,
    /// `resultState.canRetrySaving`.
    pub can_retry_saving: RwSignal<bool>,
}

impl Ui {
    pub fn new() -> Self {
        Self {
            page: RwSignal::new(Page::Test),
            words: RwSignal::new(Vec::new()),
            caret: RwSignal::new(None),
            pace_caret: RwSignal::new(None),
            wrapper_height: RwSignal::new(None),
            tape_margin: RwSignal::new(None),
            live: RwSignal::new(None),
            test_active: RwSignal::new(false),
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
            crown: RwSignal::new(None),
            can_retry_saving: RwSignal::new(false),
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
        let title = match level {
            1 => "Success",
            2 => "Error",
            _ => "Notice",
        };
        self.notification_history.update(|h| {
            h.push((title.to_string(), message.clone(), level));
            if h.len() > 25 {
                let extra = h.len() - 25;
                h.drain(..extra);
            }
        });
        let id = self.next_notification.get_untracked();
        self.next_notification.set(id + 1);
        self.notifications.update(|n| n.insert(0, (id, message, level)));
        if level == 2 {
            return;
        }
        let notifications = self.notifications;
        let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
            notifications.update(|n| n.retain(|(i, _, _)| *i != id));
        });
        if let Some(w) = web_sys::window() {
            use wasm_bindgen::JsCast;
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 3000 + 250);
        }
    }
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
