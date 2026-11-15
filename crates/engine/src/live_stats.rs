//! Port of `frontend/src/ts/states/live-stats.ts` (what the live timer and
//! live speed/acc/burst displays show) and `secondsToString` from
//! `utils/date-and-time.ts`.

use crate::{
    config::{Config, Mode, TimerStyle},
    events::types::CustomTextLimitMode,
    format::{js_number_to_string, Formatting},
    js::round_to2,
    words::data::CustomTextSettings,
};

/// `currentLiveStats`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CurrentLiveStats {
    pub wpm: Option<f64>,
    pub acc: Option<f64>,
    pub raw: Option<f64>,
    pub burst: Option<f64>,
    pub seconds: Option<f64>,
}

/// Inputs the live stats read besides the config.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveContext<'a> {
    pub config: &'a Config,
    pub custom_text: &'a CustomTextSettings,
    pub active_word_index: usize,
    /// `TestWords.words.get(activeWordIndex)?.sectionIndex`.
    pub active_section_index: Option<usize>,
    pub words_len: usize,
    /// `getCurrentQuote()?.textSplit.length`.
    pub quote_len: Option<usize>,
    pub stats: CurrentLiveStats,
    pub result_calculating: bool,
    pub bailed_out: bool,
}

impl LiveContext<'_> {
    /// `isTimeLimitedTest`.
    pub fn is_time_limited(&self) -> bool {
        self.config.mode == Mode::Time
            || (self.config.mode == Mode::Custom && self.custom_text.limit_mode == CustomTextLimitMode::Time)
    }

    /// `getTestTimeLimit`.
    pub fn time_limit(&self) -> f64 {
        if self.config.mode == Mode::Custom { self.custom_text.limit_value as f64 } else { self.config.time as f64 }
    }

    /// `getCurrentWordCount`.
    pub fn word_count(&self) -> f64 {
        if self.config.mode == Mode::Custom && self.custom_text.limit_mode == CustomTextLimitMode::Section {
            return match self.active_section_index {
                None => 0.0,
                Some(s) => s as f64 - 1.0,
            };
        }
        self.active_word_index as f64
    }

    /// `getWordsTotal`.
    pub fn words_total(&self) -> f64 {
        match self.config.mode {
            Mode::Words => self.config.words as f64,
            Mode::Custom => self.custom_text.limit_value as f64,
            Mode::Quote => self.quote_len.unwrap_or(1) as f64,
            _ => self.words_len as f64,
        }
    }

    /// `getTimerText`.
    pub fn timer_text(&self) -> String {
        if self.is_time_limited() {
            let limit = self.time_limit();
            let seconds = self.stats.seconds.unwrap_or(0.0);
            return seconds_to_string(if limit == 0.0 { seconds } else { limit - seconds }, false, false, Delimiter::Colon, true, false);
        }
        let count = self.word_count();
        let total = self.words_total();
        if self.config.mode == Mode::Zen || total == 0.0 {
            return self.active_word_index.to_string();
        }
        format!("{}/{}", js_number_to_string(count), js_number_to_string(total))
    }

    /// `isTimerFlashHidden`.
    pub fn is_timer_flash_hidden(&self) -> bool {
        let flash = matches!(self.config.timer_style, TimerStyle::FlashMini | TimerStyle::FlashText);
        if !flash || !self.is_time_limited() {
            return false;
        }
        (self.time_limit() - self.stats.seconds.unwrap_or(0.0)) % 15.0 != 0.0
    }

    fn fmt(&self) -> Formatting {
        Formatting {
            typing_speed_unit: self.config.typing_speed_unit,
            always_show_decimal_places: self.config.always_show_decimal_places,
        }
    }

    /// `getLiveSpeedText`.
    pub fn speed_text(&self) -> String {
        let v = if self.config.blind_mode { self.stats.raw } else { self.stats.wpm };
        self.fmt().typing_speed(Some(v.unwrap_or(0.0)), Some(false))
    }

    /// `getLiveAccText`.
    pub fn acc_text(&self) -> String {
        if self.config.blind_mode {
            return "100%".into();
        }
        format!("{}%", js_number_to_string(self.stats.acc.unwrap_or(100.0).floor()))
    }

    /// `getLiveBurstText`.
    pub fn burst_text(&self) -> String {
        self.fmt().typing_speed(Some(self.stats.burst.unwrap_or(0.0)), Some(false))
    }

    /// `getBarTarget`: `(width in vw, duration ms, linear easing)`.
    pub fn bar_target(&self) -> (f64, u32, bool) {
        if self.is_time_limited() {
            let limit = self.time_limit();
            return match self.stats.seconds {
                Some(s) if limit != 0.0 => (100.0 - ((s + 1.0) / limit) * 100.0, 1000, true),
                _ => (100.0, 0, false),
            };
        }
        let total = self.words_total();
        if self.stats.seconds.is_none() || total == 0.0 {
            return (0.0, 0, false);
        }
        if self.result_calculating && !self.bailed_out {
            return (100.0, 125, false);
        }
        (((self.word_count() / total) * 100.0).floor(), 250, false)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delimiter {
    Colon,
    Text,
}

/// `secondsToString(sec, alwaysShowMinutes, alwaysShowHours, delimiter, showSeconds, showDays)`.
pub fn seconds_to_string(
    sec: f64,
    always_show_minutes: bool,
    always_show_hours: bool,
    delimiter: Delimiter,
    show_seconds: bool,
    show_days: bool,
) -> String {
    let sec = sec.abs();
    let text = delimiter == Delimiter::Text;
    let (days, hours) = if show_days {
        ((sec / 86400.0).floor(), ((sec % 86400.0) / 3600.0).floor())
    } else {
        (0.0, (sec / 3600.0).floor())
    };
    let minutes = ((sec % 3600.0) / 60.0).floor();
    let seconds = round_to2((sec % 3600.0) % 60.0);
    let n = js_number_to_string;

    let pad = |v: f64| if v < 10.0 && !text { format!("0{}", n(v)) } else { n(v) };
    let days_string = pad(days);
    let hours_string = pad(hours);
    let minutes_string = pad(minutes);
    let seconds_string = if seconds < 10.0 && (minutes > 0.0 || hours > 0.0 || always_show_minutes) && !text {
        format!("0{}", n(seconds))
    } else {
        n(seconds)
    };
    let sep = ":";

    let mut ret = String::new();
    if days > 0.0 && show_days {
        ret += &days_string;
        if text {
            ret += if days == 1.0 { " day " } else { " days " };
        } else {
            ret += sep;
        }
    }
    if hours > 0.0 || always_show_hours {
        ret += &hours_string;
        if text {
            ret += if hours == 1.0 { " hour " } else { " hours " };
        } else {
            ret += sep;
        }
    }
    if minutes > 0.0 || hours > 0.0 || always_show_minutes {
        ret += &minutes_string;
        if text {
            ret += if minutes == 1.0 { " minute " } else { " minutes " };
        } else if show_seconds {
            ret += sep;
        }
    }
    if show_seconds {
        ret += &seconds_string;
        if text {
            ret += if seconds == 1.0 { " second" } else { " seconds" };
        }
    }
    if hours == 0.0 && minutes == 0.0 && !show_seconds && text {
        ret = "less than 1 minute".into();
    }
    ret
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(sec: f64) -> String {
        seconds_to_string(sec, false, false, Delimiter::Colon, true, false)
    }

    #[test]
    fn seconds_to_string_matches_js() {
        assert_eq!(s(15.0), "15");
        assert_eq!(s(5.0), "5");
        assert_eq!(s(65.0), "01:05");
        assert_eq!(s(600.0), "10:00");
        assert_eq!(s(3725.0), "01:02:05");
        assert_eq!(s(-30.0), "30");
        assert_eq!(seconds_to_string(61.0, false, false, Delimiter::Text, true, false), "1 minute 1 second");
        assert_eq!(seconds_to_string(30.0, false, false, Delimiter::Text, false, false), "less than 1 minute");
    }

    #[test]
    fn timer_text_and_flash() {
        let config = Config { mode: Mode::Time, time: 60, timer_style: TimerStyle::FlashMini, ..Config::default() };
        let ct = CustomTextSettings::default();
        let mut ctx = LiveContext {
            config: &config,
            custom_text: &ct,
            active_word_index: 3,
            active_section_index: None,
            words_len: 100,
            quote_len: None,
            stats: CurrentLiveStats { seconds: Some(15.0), ..Default::default() },
            result_calculating: false,
            bailed_out: false,
        };
        assert_eq!(ctx.timer_text(), "45");
        assert!(!ctx.is_timer_flash_hidden());
        ctx.stats.seconds = Some(16.0);
        assert!(ctx.is_timer_flash_hidden());
        let words = Config { mode: Mode::Words, words: 25, ..Config::default() };
        ctx.config = &words;
        assert_eq!(ctx.timer_text(), "3/25");
        assert_eq!(ctx.bar_target(), (12.0, 250, false));
    }
}
