//! Levels (`frontend/src/ts/utils/levels.ts`), the server's XP calculation
//! (`calculateXp` in `backend/src/api/controllers/result.ts`) and the day
//! helpers they use (`packages/util/src/date-and-time.ts`).

use crate::config::Mode;
use crate::js::{is_safe_number, math_round, to_fixed};

pub const MILLISECONDS_IN_DAY: f64 = 86_400_000.0;
pub const MILLISECONDS_IN_HOUR: f64 = 3_600_000.0;

/// `getLevelFromTotalXp`.
pub fn level_from_total_xp(total_xp: f64) -> f64 {
    (((392.0 * total_xp + 22801.0).sqrt() - 53.0) / 98.0).floor()
}

fn level_max_xp(level: f64) -> f64 {
    49.0 * (level - 1.0) + 100.0
}

fn total_xp_to_reach_level(level: f64) -> f64 {
    (49.0 * level.powi(2) + 53.0 * level - 102.0) / 2.0
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XpDetails {
    pub level: f64,
    pub level_float: f64,
    pub level_current_xp: f64,
    pub level_max_xp: f64,
    pub level_progress_percent: f64,
}

/// `getXpDetails`.
pub fn xp_details(total_xp: f64) -> XpDetails {
    let level = level_from_total_xp(total_xp);
    let current = total_xp - total_xp_to_reach_level(level);
    let max = level_max_xp(level);
    let progress = if max > 0.0 { current / max } else { 0.0 };
    XpDetails {
        level,
        level_float: level + progress,
        level_current_xp: current,
        level_max_xp: max,
        level_progress_percent: progress.min(1.0) * 100.0,
    }
}

/// `getStartOfDayTimestamp`.
pub fn start_of_day(timestamp: f64, offset_ms: f64) -> f64 {
    timestamp - ((timestamp - offset_ms) % MILLISECONDS_IN_DAY)
}

/// `isYesterday(timestamp, hourOffset)` against `now`.
pub fn is_yesterday(timestamp: f64, hour_offset: f64, now: f64) -> bool {
    let off = hour_offset * MILLISECONDS_IN_HOUR;
    start_of_day(now - MILLISECONDS_IN_DAY, off) == start_of_day(timestamp, off)
}

/// `isToday(timestamp, hourOffset)` against `now`.
pub fn is_today(timestamp: f64, hour_offset: f64, now: f64) -> bool {
    let off = hour_offset * MILLISECONDS_IN_HOUR;
    start_of_day(now, off) == start_of_day(timestamp, off)
}

/// `mapRange(value, inMin, inMax, outMin, outMax, clamp)`.
pub fn map_range(value: f64, in_min: f64, in_max: f64, out_min: f64, out_max: f64, clamp: bool) -> f64 {
    if in_min == in_max {
        return out_min;
    }
    let r = ((value - in_min) * (out_max - out_min)) / (in_max - in_min) + out_min;
    if !clamp {
        r
    } else if out_min < out_max {
        r.max(out_min).min(out_max)
    } else {
        r.min(out_min).max(out_max)
    }
}

/// `configuration.users.xp`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct XpConfig {
    pub enabled: bool,
    pub funbox_bonus: f64,
    pub gain_multiplier: f64,
    pub max_daily_bonus: f64,
    pub min_daily_bonus: f64,
    pub streak_enabled: bool,
    pub max_streak_days: f64,
    pub max_streak_multiplier: f64,
}

impl Default for XpConfig {
    /// monkeytype.com's live values.
    fn default() -> Self {
        Self {
            enabled: true,
            funbox_bonus: 0.1,
            gain_multiplier: 1.0,
            max_daily_bonus: 1000.0,
            min_daily_bonus: 100.0,
            streak_enabled: true,
            max_streak_days: 100.0,
            max_streak_multiplier: 2.0,
        }
    }
}

/// The parts of a result `calculateXp` reads.
#[derive(Debug, Clone, PartialEq)]
pub struct XpInput {
    pub mode: Mode,
    pub acc: f64,
    pub test_duration: f64,
    pub incomplete_test_seconds: f64,
    /// `(acc, seconds)`.
    pub incomplete_tests: Vec<(f64, f64)>,
    pub afk_duration: f64,
    pub char_stats: [f64; 4],
    pub punctuation: bool,
    pub numbers: bool,
    pub funbox: Vec<String>,
}

/// `XpBreakdown`: only the set fields are sent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct XpBreakdown {
    pub base: Option<f64>,
    pub full_accuracy: Option<f64>,
    pub quote: Option<f64>,
    pub corrected: Option<f64>,
    pub punctuation: Option<f64>,
    pub numbers: Option<f64>,
    pub funbox: Option<f64>,
    pub streak: Option<f64>,
    pub incomplete: Option<f64>,
    pub daily: Option<f64>,
    pub acc_penalty: Option<f64>,
    pub config_multiplier: Option<f64>,
}

impl XpBreakdown {
    pub fn to_json(&self) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        for (k, v) in [
            ("base", self.base),
            ("fullAccuracy", self.full_accuracy),
            ("quote", self.quote),
            ("corrected", self.corrected),
            ("punctuation", self.punctuation),
            ("numbers", self.numbers),
            ("funbox", self.funbox),
            ("streak", self.streak),
            ("incomplete", self.incomplete),
            ("daily", self.daily),
            ("accPenalty", self.acc_penalty),
            ("configMultiplier", self.config_multiplier),
        ] {
            if let Some(v) = v {
                m.insert(k.into(), crate::js::json_number(v));
            }
        }
        serde_json::Value::Object(m)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct XpResult {
    pub xp: f64,
    pub daily_bonus: bool,
    pub breakdown: XpBreakdown,
}

/// `calculateXp`. `now` is `Date.now()`.
pub fn calculate_xp(r: &XpInput, cfg: &XpConfig, last_result_timestamp: Option<f64>, current_total_xp: f64, streak: f64, now: f64) -> XpResult {
    if r.mode == Mode::Zen || !cfg.enabled {
        return XpResult { xp: 0.0, daily_bonus: false, breakdown: XpBreakdown::default() };
    }
    let mut b = XpBreakdown::default();
    let base = math_round((r.test_duration - r.afk_duration) * 2.0);
    b.base = Some(base);
    let mut modifier = 1.0;

    let corrected_everything = r.char_stats[1..].iter().all(|&c| c == 0.0);
    if r.acc == 100.0 {
        modifier += 0.5;
        b.full_accuracy = Some(math_round(base * 0.5));
    } else if corrected_everything {
        modifier += 0.25;
        b.corrected = Some(math_round(base * 0.25));
    }

    if r.mode == Mode::Quote {
        modifier += 0.5;
        b.quote = Some(math_round(base * 0.5));
    } else {
        if r.punctuation {
            modifier += 0.4;
            b.punctuation = Some(math_round(base * 0.4));
        }
        if r.numbers {
            modifier += 0.1;
            b.numbers = Some(math_round(base * 0.1));
        }
    }

    if cfg.funbox_bonus > 0.0 && !r.funbox.is_empty() {
        let funbox_modifier: f64 = r
            .funbox
            .iter()
            .map(|name| {
                let level = crate::funbox::list::get_funbox(name).map(|f| f.difficulty_level as f64).unwrap_or(0.0);
                (level * cfg.funbox_bonus).max(0.0)
            })
            .sum();
        if funbox_modifier > 0.0 {
            modifier += funbox_modifier;
            b.funbox = Some(math_round(base * funbox_modifier));
        }
    }

    if cfg.streak_enabled {
        let m = map_range(streak, 0.0, cfg.max_streak_days, 0.0, cfg.max_streak_multiplier, true);
        let streak_modifier: f64 = to_fixed(m, 1).parse().unwrap_or(0.0);
        if streak_modifier > 0.0 {
            modifier += streak_modifier;
            b.streak = Some(math_round(base * streak_modifier));
        }
    }

    let mut incomplete_xp = 0.0;
    if !r.incomplete_tests.is_empty() {
        for &(acc, seconds) in &r.incomplete_tests {
            let m = ((acc - 50.0) / 50.0).max(0.0);
            incomplete_xp += math_round(seconds * m);
        }
        b.incomplete = Some(incomplete_xp);
    } else if r.incomplete_test_seconds > 0.0 {
        incomplete_xp = math_round(r.incomplete_test_seconds);
        b.incomplete = Some(incomplete_xp);
    }

    let accuracy_modifier = (r.acc - 50.0) / 50.0;

    let mut daily_bonus = 0.0;
    if let Some(last) = last_result_timestamp.filter(|t| is_safe_number(*t))
        && start_of_day(last, 0.0) != start_of_day(now, 0.0)
    {
        let proportional = math_round(current_total_xp * 0.05);
        daily_bonus = proportional.min(cfg.max_daily_bonus).max(cfg.min_daily_bonus);
        b.daily = Some(daily_bonus);
    }

    let with_modifiers = math_round(base * modifier);
    let after_accuracy = math_round(with_modifiers * accuracy_modifier);
    b.acc_penalty = Some(with_modifiers - after_accuracy);

    let total = math_round((after_accuracy + incomplete_xp) * cfg.gain_multiplier) + daily_bonus;
    if cfg.gain_multiplier != 1.0 {
        b.config_multiplier = Some(cfg.gain_multiplier);
    }
    XpResult { xp: total, daily_bonus: daily_bonus > 0.0, breakdown: b }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels() {
        assert_eq!(level_from_total_xp(0.0), 1.0);
        assert_eq!(level_from_total_xp(99.0), 1.0);
        assert_eq!(level_from_total_xp(100.0), 2.0);
        // level 2 needs 149 more
        assert_eq!(level_from_total_xp(249.0), 3.0);
        let d = xp_details(150.0);
        assert_eq!((d.level, d.level_current_xp, d.level_max_xp), (2.0, 50.0, 149.0));
    }

    #[test]
    fn xp_for_a_plain_test() {
        let input = XpInput {
            mode: Mode::Time,
            acc: 95.0,
            test_duration: 30.0,
            incomplete_test_seconds: 0.0,
            incomplete_tests: vec![],
            afk_duration: 0.0,
            char_stats: [100.0, 3.0, 0.0, 0.0],
            punctuation: true,
            numbers: false,
            funbox: vec![],
        };
        let r = calculate_xp(&input, &XpConfig::default(), None, 0.0, 1.0, 0.0);
        // base 60, punctuation +0.4, streak 1 day -> 0.02 -> "0.0"
        assert_eq!(r.breakdown.base, Some(60.0));
        assert_eq!(r.breakdown.punctuation, Some(24.0));
        assert_eq!(r.breakdown.streak, None);
        // round(60 * 1.4) = 84, * 0.9 = 75.6 -> 76
        assert_eq!(r.xp, 76.0);
        assert!(!r.daily_bonus);
    }
}
