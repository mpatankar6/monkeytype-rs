//! Helpers that reproduce JavaScript semantics exactly, so ported code gives
//! bit-for-bit the same answers as upstream Monkeytype.
//!
//! JS strings are sequences of UTF-16 code units: `s.length`, `s[i]`,
//! `startsWith` and `===` all operate on those units. Where upstream relies on
//! that, the port goes through [`utf16`] rather than Rust `char`s.

/// `Math.round`: rounds half toward +infinity (so `Math.round(-2.5) == -2`),
/// unlike Rust's `f64::round` which rounds half away from zero.
pub fn math_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let floor = x.floor();
    if x - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// `roundTo1` from `@monkeytype/util/numbers`.
pub fn round_to1(num: f64) -> f64 {
    math_round((num + f64::EPSILON) * 10.0) / 10.0
}

/// `roundTo2` from `@monkeytype/util/numbers`.
pub fn round_to2(num: f64) -> f64 {
    math_round((num + f64::EPSILON) * 100.0) / 100.0
}

/// `isSafeNumber` from `@monkeytype/util/numbers` (for an already-numeric value).
pub fn is_safe_number(value: f64) -> bool {
    value.is_finite()
}

/// Characters matched by the JS regex class `\s` (and stripped by `trimEnd`).
/// This differs from Rust's `char::is_whitespace`: JS includes U+FEFF and
/// excludes U+0085.
pub fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{000B}'
            | '\u{000C}'
            | '\r'
            | ' '
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

/// `String.prototype.trimEnd`.
pub fn trim_end(s: &str) -> &str {
    s.trim_end_matches(is_js_whitespace)
}

/// `s.replace(/(?:\S+\s*|\s+)$/, "")`, used by `deleteWordBackward`.
///
/// The regex takes the leftmost match that reaches the end of the string:
/// trailing whitespace plus the run of non-whitespace before it, or, if the
/// string is only whitespace, all of it. An empty string has no match.
pub fn delete_word_backward(s: &str) -> &str {
    let trimmed = trim_end(s);
    if trimmed.is_empty() {
        return "";
    }
    trimmed.trim_end_matches(|c| !is_js_whitespace(c))
}

/// The UTF-16 code units of `s`, i.e. what JS indexes into.
pub fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// `s.length` in JS.
pub fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `s.slice(0, -1)` in JS, at code-point granularity.
///
/// JS removes one UTF-16 unit, which can leave half of a surrogate pair. A Rust
/// `String` cannot hold that, so for an astral character the whole code point
/// is removed. Browsers never produce a lone surrogate in an input's value, so
/// this only matters for synthetic logs.
pub fn slice_drop_last(s: &str) -> &str {
    match s.char_indices().next_back() {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// `Number.prototype.toFixed(digits)`.
///
/// JS picks the nearest decimal and, on an exact tie, the larger one; Rust's
/// `{:.N}` breaks exact ties to even. This rounds the exact decimal expansion
/// of `x` (which Rust prints losslessly at high precision) the JS way.
pub fn to_fixed(x: f64, digits: usize) -> String {
    if !x.is_finite() {
        return if x.is_nan() { "NaN".into() } else if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if x.abs() >= 1e21 {
        // JS falls back to ToString here; not reachable for timing values
        return format!("{x}");
    }
    let negative = x < 0.0;
    // 1100 fractional digits is enough to print any f64 exactly
    let exact = format!("{:.1100}", x.abs());
    let (int_part, frac_part) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits_vec: Vec<u8> = int_part.bytes().chain(frac_part.bytes().take(digits)).map(|b| b - b'0').collect();
    let rest = &frac_part.as_bytes()[digits.min(frac_part.len())..];
    // round half up: the first dropped digit decides, ties go up
    if rest.first().is_some_and(|&d| d >= b'5') {
        let mut i = digits_vec.len();
        loop {
            if i == 0 {
                digits_vec.insert(0, 1);
                break;
            }
            i -= 1;
            if digits_vec[i] == 9 {
                digits_vec[i] = 0;
            } else {
                digits_vec[i] += 1;
                break;
            }
        }
    }
    let int_len = digits_vec.len() - digits;
    let mut s = String::new();
    // JS: "If x < 0, then set s to "-"", even when the digits round to zero
    if negative {
        s.push('-');
    }
    for &d in &digits_vec[..int_len] {
        s.push((b'0' + d) as char);
    }
    if digits > 0 {
        s.push('.');
        for &d in &digits_vec[int_len..] {
            s.push((b'0' + d) as char);
        }
    }
    s
}

/// `parseFloat`: the longest leading decimal literal (after whitespace),
/// `Infinity`, or NaN.
pub fn parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(is_js_whitespace);
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    if t[i..].starts_with("Infinity") {
        return if b.first() == Some(&b'-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - int_start;
    if i < b.len() && b[i] == b'.' {
        let frac_start = i + 1;
        let mut j = frac_start;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        digits += j - frac_start;
        if digits > 0 {
            i = j;
        }
    }
    if digits == 0 {
        return f64::NAN;
    }
    // an exponent only counts with digits after it
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    t[..i].parse().unwrap_or(f64::NAN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_float_matches_js() {
        assert_eq!(parse_float("1.5"), 1.5);
        assert_eq!(parse_float("  -2.25px"), -2.25);
        assert_eq!(parse_float(".5"), 0.5);
        assert_eq!(parse_float("5."), 5.0);
        assert_eq!(parse_float("1e3x"), 1000.0);
        assert_eq!(parse_float("1e"), 1.0);
        assert_eq!(parse_float("+Infinity"), f64::INFINITY);
        assert!(parse_float("abc").is_nan());
        assert!(parse_float(".").is_nan());
        assert!(parse_float("").is_nan());
    }

    #[test]
    fn to_fixed_matches_js() {
        assert_eq!(to_fixed(0.0625, 3), "0.063"); // exact tie: JS rounds up
        assert_eq!(to_fixed(1.005, 2), "1.00"); // 1.005 is really 1.00499…
        assert_eq!(to_fixed(12.3456, 3), "12.346");
        assert_eq!(to_fixed(9.9996, 3), "10.000");
        assert_eq!(to_fixed(-1.5, 0), "-2");
        assert_eq!(to_fixed(-0.0001, 3), "-0.000");
        assert_eq!(to_fixed(-0.0, 3), "0.000");
        assert_eq!(to_fixed(80.0, 2), "80.00");
    }

    #[test]
    fn math_round_matches_js() {
        assert_eq!(math_round(2.5), 3.0);
        assert_eq!(math_round(-2.5), -2.0);
        assert_eq!(math_round(-2.51), -3.0);
        assert_eq!(math_round(0.49999999999999994), 0.0);
        assert_eq!(math_round(1.4), 1.0);
    }

    #[test]
    fn round_to2_matches_js() {
        assert_eq!(round_to2(1.005), 1.01);
        assert_eq!(round_to2(123.456), 123.46);
        assert_eq!(round_to2(0.0), 0.0);
    }

    #[test]
    fn delete_word_backward_matches_regex() {
        assert_eq!(delete_word_backward(""), "");
        assert_eq!(delete_word_backward("hello"), "");
        assert_eq!(delete_word_backward("hello "), "");
        assert_eq!(delete_word_backward("a b"), "a ");
        assert_eq!(delete_word_backward("a b  "), "a ");
        assert_eq!(delete_word_backward("   "), "");
    }

    #[test]
    fn trim_end_uses_js_whitespace() {
        assert_eq!(trim_end("a\u{FEFF}"), "a");
        assert_eq!(trim_end("a\u{0085}"), "a\u{0085}");
    }
}

/// A number as `JSON.stringify` writes it: integral values without ".0",
/// non-finite values as `null`.
pub fn json_number(x: f64) -> serde_json::Value {
    if !x.is_finite() {
        serde_json::Value::Null
    } else if x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 {
        serde_json::Value::from(x as i64)
    } else {
        serde_json::Value::from(x)
    }
}
