//! Port of `frontend/src/ts/utils/format.ts` (`Formatting`) and
//! `utils/typing-speed-units.ts`.

use crate::{
    config::TypingSpeedUnit,
    js::{math_round, round_to2, to_fixed},
};

/// `getTypingSpeedUnit(unit).convertFactor`.
pub fn convert_factor(unit: TypingSpeedUnit) -> f64 {
    match unit {
        TypingSpeedUnit::Wpm => 1.0,
        TypingSpeedUnit::Cpm => 5.0,
        TypingSpeedUnit::Wps => 1.0 / 60.0,
        TypingSpeedUnit::Cps => 5.0 / 60.0,
        TypingSpeedUnit::Wph => 60.0,
    }
}

/// `fullUnitString`.
pub fn full_unit_string(unit: TypingSpeedUnit) -> &'static str {
    match unit {
        TypingSpeedUnit::Wpm => "Words per Minute",
        TypingSpeedUnit::Cpm => "Characters per Minute",
        TypingSpeedUnit::Wps => "Words per Second",
        TypingSpeedUnit::Cps => "Characters per Second",
        TypingSpeedUnit::Wph => "Words per Hour",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    Round,
    Floor,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Formatting {
    pub typing_speed_unit: TypingSpeedUnit,
    pub always_show_decimal_places: bool,
}

impl Formatting {
    fn number(&self, value: Option<f64>, suffix: &str, show_decimals: Option<bool>, rounding: Rounding) -> String {
        let Some(v) = value else { return "-".into() };
        if show_decimals.unwrap_or(self.always_show_decimal_places) {
            return format!("{}{suffix}", to_fixed(round_to2(v), 2));
        }
        let r = match rounding {
            Rounding::Round => math_round(v),
            Rounding::Floor => v.floor(),
        };
        format!("{}{suffix}", js_number_to_string(r))
    }

    /// `typingSpeed(wpm)`.
    pub fn typing_speed(&self, wpm: Option<f64>, show_decimals: Option<bool>) -> String {
        let converted = wpm.map(|w| w * convert_factor(self.typing_speed_unit));
        self.number(converted, "", show_decimals, Rounding::Round)
    }

    /// `percentage(p)`.
    pub fn percentage(&self, p: Option<f64>, show_decimals: Option<bool>) -> String {
        self.number(p, "%", show_decimals, Rounding::Round)
    }

    /// `accuracy(a)`: like percentage but floored.
    pub fn accuracy(&self, a: Option<f64>, show_decimals: Option<bool>) -> String {
        self.number(a, "%", show_decimals, Rounding::Floor)
    }

    /// `decimals(v)`.
    pub fn decimals(&self, v: Option<f64>, show_decimals: Option<bool>) -> String {
        self.number(v, "", show_decimals, Rounding::Round)
    }
}

/// `Number.prototype.toString()` for ordinary magnitudes: integers print
/// without ".0", -0 prints "0", and other values use the shortest
/// round-trip form (which JS also uses below 1e21).
pub fn js_number_to_string(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if v.fract() == 0.0 && v.abs() < 1e21 {
        return format!("{}", v as i64);
    }
    if v.abs() < 1e-6 || v.abs() >= 1e21 {
        // JS switches to exponent form here and always signs the exponent
        let e = format!("{v:e}");
        return match e.split_once('e') {
            Some((m, exp)) if !exp.starts_with('-') => format!("{m}e+{exp}"),
            _ => e,
        };
    }
    format!("{v}")
}

/// `format().rank`: an ordinal ("1st", "12th", "22nd"), or `fallback`.
pub fn rank(position: Option<i64>, fallback: &str) -> String {
    let Some(n) = position else { return fallback.to_string() };
    let suffix = match (n % 10, n % 100) {
        (1, 11) | (2, 12) | (3, 13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(unit: TypingSpeedUnit, decimals: bool) -> Formatting {
        Formatting { typing_speed_unit: unit, always_show_decimal_places: decimals }
    }

    #[test]
    fn formats_like_upstream() {
        let w = f(TypingSpeedUnit::Wpm, false);
        assert_eq!(w.typing_speed(Some(84.5), None), "85");
        assert_eq!(w.typing_speed(None, None), "-");
        assert_eq!(w.accuracy(Some(96.99), None), "96%");
        assert_eq!(w.percentage(Some(96.5), None), "97%");
        assert_eq!(f(TypingSpeedUnit::Cpm, false).typing_speed(Some(100.0), None), "500");
        assert_eq!(f(TypingSpeedUnit::Wpm, true).typing_speed(Some(84.456), None), "84.46");
        assert_eq!(w.accuracy(Some(-0.2), None), "-1%");
        assert_eq!(w.typing_speed(Some(-0.2), None), "0");
    }

    #[test]
    fn ranks_are_ordinals() {
        let cases = [(1, "1st"), (2, "2nd"), (3, "3rd"), (4, "4th"), (11, "11th"), (12, "12th"), (13, "13th"), (21, "21st"), (22, "22nd"), (111, "111th"), (101, "101st")];
        for (n, s) in cases {
            assert_eq!(rank(Some(n), "-"), s);
        }
        assert_eq!(rank(None, "-"), "-");
        assert_eq!(rank(None, ""), "");
    }
}
