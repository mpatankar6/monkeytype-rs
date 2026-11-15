//! Ports of upstream Monkeytype unit tests for utility functions:
//! - `frontend/__tests__/utils/strings.spec.ts`: `isSpace`, `countChars`
//! - `frontend/__tests__/utils/numbers.spec.ts`: no applicable cases (it only
//!   tests `abbreviateNumber` and `parseIntOptional`, which are not ported)
//! - `packages/util/__test__/numbers.spec.ts`: `roundTo1`, `isSafeNumber`
//!   (`mapRange` and `safeNumber` are not ported)

use engine::numbers::{is_safe_number, round_to1};
use engine::strings::{count_chars, is_space, CharCounts};

// ---------------------------------------------------------------------------
// strings.spec.ts — describe("isSpace")
// it.each row: [char, expectedCodePoint, description, expected]
// ---------------------------------------------------------------------------

/// Mirrors the `it.each` body: when a code point is given and the string is one
/// UTF-16 unit long, check the code point, then check `isSpace`.
fn check_is_space(ch: &str, expected_code_point: Option<u32>, expected: bool) {
    if let Some(cp) = expected_code_point {
        if ch.encode_utf16().count() == 1 {
            assert_eq!(ch.chars().next().map(|c| c as u32), Some(cp));
        }
    }
    assert_eq!(is_space(ch), expected);
}

macro_rules! is_space_case {
    ($name:ident, $ch:expr, $cp:expr, $expected:expr) => {
        #[test]
        fn $name() {
            check_is_space($ch, $cp, $expected);
        }
    };
}

// Should return true for directly typable spaces
is_space_case!(is_space_regular_space, " ", Some(0x0020), true);
is_space_case!(is_space_en_space, "\u{2002}", Some(0x2002), true);
is_space_case!(is_space_em_space, "\u{2003}", Some(0x2003), true);
is_space_case!(is_space_thin_space, "\u{2009}", Some(0x2009), true);
is_space_case!(is_space_ideographic_space, "\u{3000}", Some(0x3000), true);
is_space_case!(is_space_non_breaking_space, "\u{00A0}", Some(0x00a0), true);
is_space_case!(is_space_figure_space, "\u{2007}", Some(0x2007), true);
is_space_case!(is_space_punctuation_space, "\u{2008}", Some(0x2008), true);
is_space_case!(is_space_hair_space, "\u{200A}", Some(0x200a), true);
is_space_case!(is_space_zero_width_space, "\u{200B}", Some(0x200b), true);

// Should return false for other characters
is_space_case!(is_space_tab, "\t", Some(0x0009), false);
is_space_case!(is_space_letter_a, "a", Some(0x0061), false);
is_space_case!(is_space_letter_capital_a, "A", Some(0x0041), false);
is_space_case!(is_space_digit_1, "1", Some(0x0031), false);
is_space_case!(is_space_exclamation_mark, "!", Some(0x0021), false);
is_space_case!(is_space_newline, "\n", Some(0x000a), false);
is_space_case!(is_space_carriage_return, "\r", Some(0x000d), false);

// Edge cases
is_space_case!(is_space_empty_string, "", None, false);
is_space_case!(is_space_two_spaces, "  ", None, false);
is_space_case!(is_space_two_letters, "ab", None, false);

// ---------------------------------------------------------------------------
// strings.spec.ts — describe("countChars") / "it should count characters correctly"
// ---------------------------------------------------------------------------

/// countChars: correct, partial, last, shouldnt count
#[test]
fn count_chars_correct_partial_last_shouldnt_count() {
    assert_eq!(
        count_chars("hel", "hello ", false),
        CharCounts { all_correct: 3, correct_word: 0, incorrect: 0, extra: 0, missed: 3 }
    );
}

/// countChars: correct, partial, last, should count
#[test]
fn count_chars_correct_partial_last_should_count() {
    assert_eq!(
        count_chars("hel", "hello ", true),
        CharCounts { all_correct: 3, correct_word: 3, incorrect: 0, extra: 0, missed: 0 }
    );
}

/// countChars: correct last
#[test]
fn count_chars_correct_last() {
    assert_eq!(
        count_chars("hello ", "hello ", true),
        CharCounts { all_correct: 6, correct_word: 6, incorrect: 0, extra: 0, missed: 0 }
    );
}

/// countChars: correct last no space
#[test]
fn count_chars_correct_last_no_space() {
    assert_eq!(
        count_chars("hello", "hello ", true),
        CharCounts { all_correct: 5, correct_word: 5, incorrect: 0, extra: 0, missed: 0 }
    );
}

/// countChars: incorrect, last word, quick end
#[test]
fn count_chars_incorrect_last_word_quick_end() {
    assert_eq!(
        count_chars("xello", "hello", false),
        CharCounts { all_correct: 4, correct_word: 0, incorrect: 1, extra: 0, missed: 0 }
    );
}

/// countChars: incorrect, last word, early literal space
#[test]
fn count_chars_incorrect_last_word_early_literal_space() {
    assert_eq!(
        count_chars("he ", "hello", false),
        CharCounts { all_correct: 2, correct_word: 0, incorrect: 1, extra: 0, missed: 2 }
    );
}

/// countChars: incorrect, last word, noquick end
#[test]
fn count_chars_incorrect_last_word_noquick_end() {
    assert_eq!(
        count_chars("xello ", "hello", false),
        CharCounts { all_correct: 4, correct_word: 0, incorrect: 1, extra: 1, missed: 0 }
    );
}

/// countChars: correct space, incorrect word (literal space)
#[test]
fn count_chars_correct_space_incorrect_word_literal_space() {
    assert_eq!(
        count_chars("helol ", "hello ", false),
        CharCounts { all_correct: 3, correct_word: 0, incorrect: 2, extra: 1, missed: 0 }
    );
}

/// countChars: single incorrect char (literal space — stopOnError=word)
#[test]
fn count_chars_single_incorrect_char_literal_space_stoponerror_word() {
    assert_eq!(
        count_chars("hxllo ", "hello ", false),
        CharCounts { all_correct: 4, correct_word: 0, incorrect: 1, extra: 1, missed: 0 }
    );
}

/// countChars: last partial match counts correctWord, no trailing space on target
#[test]
fn count_chars_last_partial_match_counts_correctword_no_trailing_space_on_target() {
    assert_eq!(
        count_chars("hel", "hello", true),
        CharCounts { all_correct: 3, correct_word: 3, incorrect: 0, extra: 0, missed: 0 }
    );
}

/// countChars: last incorrect partial word doesn't count missed
#[test]
fn count_chars_last_incorrect_partial_word_doesn_t_count_missed() {
    assert_eq!(
        count_chars("xxx", "hello", true),
        CharCounts { all_correct: 0, correct_word: 0, incorrect: 3, extra: 0, missed: 0 }
    );
}

/// countChars: last partial no count, no trailing space on target
#[test]
fn count_chars_last_partial_no_count_no_trailing_space_on_target() {
    assert_eq!(
        count_chars("hel", "hello", false),
        CharCounts { all_correct: 3, correct_word: 0, incorrect: 0, extra: 0, missed: 2 }
    );
}

/// countChars: partial correct, with space (literal)
#[test]
fn count_chars_partial_correct_with_space_literal() {
    assert_eq!(
        count_chars("helxx ", "hello ", false),
        CharCounts { all_correct: 3, correct_word: 0, incorrect: 2, extra: 1, missed: 0 }
    );
}

/// countChars: count extra chars as extra
#[test]
fn count_chars_count_extra_chars_as_extra() {
    assert_eq!(
        count_chars("abcx", "abc ", true),
        CharCounts { all_correct: 3, correct_word: 0, incorrect: 0, extra: 1, missed: 0 }
    );
}

/// countChars: count extra chars as extra (with space)
#[test]
fn count_chars_count_extra_chars_as_extra_with_space() {
    assert_eq!(
        count_chars("abcx ", "abc ", true),
        CharCounts { all_correct: 3, correct_word: 0, incorrect: 1, extra: 1, missed: 0 }
    );
}

/// countChars: incorrect last word, trailing literal space, timed (stopOnError=word)
#[test]
fn count_chars_incorrect_last_word_trailing_literal_space_timed_stoponerror_word() {
    assert_eq!(
        count_chars("jhow ", "how", true),
        CharCounts { all_correct: 0, correct_word: 0, incorrect: 3, extra: 2, missed: 0 }
    );
}

/// countChars: trailing literal space past target — counts as extra (stopOnError=word)
#[test]
fn count_chars_trailing_literal_space_past_target_counts_as_extra_stoponerror_word() {
    assert_eq!(
        count_chars("xow ", "how", true),
        CharCounts { all_correct: 2, correct_word: 0, incorrect: 1, extra: 1, missed: 0 }
    );
}

/// countChars: multiple literal trailing spaces on wrong word — all count as extra
#[test]
fn count_chars_multiple_literal_trailing_spaces_on_wrong_word_all_count_as_extra() {
    assert_eq!(
        count_chars("xonl  ", "only ", true),
        CharCounts { all_correct: 0, correct_word: 0, incorrect: 4, extra: 2, missed: 0 }
    );
}

/// countChars: early literal space at non-space slot with creditPartial — counts as incorrect
#[test]
fn count_chars_early_literal_space_at_non_space_slot_with_creditpartial_counts_as_incorrect() {
    assert_eq!(
        count_chars("x ", "get", true),
        CharCounts { all_correct: 0, correct_word: 0, incorrect: 2, extra: 0, missed: 0 }
    );
}

/// countChars: incorrect word with literal trailing space — uncommitted (stopOnError=word)
#[test]
fn count_chars_incorrect_word_with_literal_trailing_space_uncommitted_stoponerror_word() {
    assert_eq!(
        count_chars("xello ", "hello ", false),
        CharCounts { all_correct: 4, correct_word: 0, incorrect: 1, extra: 1, missed: 0 }
    );
}

/// countChars: empty input with creditPartial
#[test]
fn count_chars_empty_input_with_creditpartial() {
    assert_eq!(
        count_chars("", "hello", true),
        CharCounts { all_correct: 0, correct_word: 0, incorrect: 0, extra: 0, missed: 0 }
    );
}

/// countChars: correct last word, no trailing space anywhere
#[test]
fn count_chars_correct_last_word_no_trailing_space_anywhere() {
    assert_eq!(
        count_chars("hello", "hello", false),
        CharCounts { all_correct: 5, correct_word: 5, incorrect: 0, extra: 0, missed: 0 }
    );
}

/// countChars: mid-word literal space followed by more input
#[test]
fn count_chars_mid_word_literal_space_followed_by_more_input() {
    assert_eq!(
        count_chars("hel o", "hello ", false),
        CharCounts { all_correct: 4, correct_word: 0, incorrect: 1, extra: 0, missed: 1 }
    );
}

// ---------------------------------------------------------------------------
// packages/util numbers.spec.ts — describe("roundTo1")
// ---------------------------------------------------------------------------

#[test]
fn round_to1_should_correctly_round() {
    let tests: [(f64, f64); 6] = [
        (0.0, 0.0),
        (0.01, 0.0),
        (0.09, 0.1),
        (0.123, 0.1),
        (0.456, 0.5),
        (0.789, 0.8),
    ];
    for (input, out) in tests {
        assert_eq!(round_to1(input), out, "roundTo1({input})");
    }
}

// `it("mapRange")` (inside describe("roundTo1")) is skipped: `mapRange` has no
// Rust counterpart.

// ---------------------------------------------------------------------------
// packages/util numbers.spec.ts — describe("isSafeNumber") /
// "should correctly identify safe numbers" (it.for rows)
//
// Skipped rows: "string", null, undefined, true, false. The TS function takes
// `unknown` and returns false for non-numbers; the Rust `is_safe_number` takes
// `f64`, so those inputs cannot be expressed.
// ---------------------------------------------------------------------------

macro_rules! is_safe_number_case {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(is_safe_number($input), $expected);
        }
    };
}

// safe
is_safe_number_case!(is_safe_number_should_return_true_for_0, 0.0, true);
is_safe_number_case!(is_safe_number_should_return_true_for_1, 1.0, true);
is_safe_number_case!(is_safe_number_should_return_true_for_neg_1, -1.0, true);
is_safe_number_case!(is_safe_number_should_return_true_for_0_5, 0.5, true);
is_safe_number_case!(is_safe_number_should_return_true_for_neg_0_5, -0.5, true);
// not safe
is_safe_number_case!(is_safe_number_should_return_false_for_nan, f64::NAN, false);
is_safe_number_case!(is_safe_number_should_return_false_for_infinity, f64::INFINITY, false);
is_safe_number_case!(is_safe_number_should_return_false_for_neg_infinity, f64::NEG_INFINITY, false);
