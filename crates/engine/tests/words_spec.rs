//! Ports of upstream Monkeytype unit tests for word generation:
//! - `frontend/__tests__/test/words-generator.spec.ts`: `getTestWordFacts`
//! - `frontend/__tests__/test/lazy-mode.spec.ts`: `replaceAccents`
//! - `frontend/__tests__/test/british-english.spec.ts`: `replace`
//! - `frontend/__tests__/test/test-words.spec.ts`: `words` (`Words`)
//! - `frontend/__tests__/utils/generate.spec.ts`: no applicable cases. It only
//!   tests `getHexadecimal` and `getSpecials`, which have no Rust counterpart
//!   (there are no `getNumbers` cases upstream).
//! - `frontend/__tests__/controllers/quotes-controller.spec.ts`: skipped, see below.
//! - `frontend/__tests__/test/custom-text.spec.ts`: skipped, see below.

use engine::direction::Direction;
use engine::words::british_english::replace;
use engine::words::generator::{get_test_word_facts, TestWordFacts};
use engine::words::lazy_mode::{replace_accents, Accents};
use engine::words::test_words::{CommitChar, DirectionContext, Words};

// ---------------------------------------------------------------------------
// words-generator.spec.ts — describe("words-generator") > describe("getTestWordFacts")
// ---------------------------------------------------------------------------
mod words_generator {
    mod get_test_word_facts {
        use super::super::*;

        const NONE: TestWordFacts =
            TestWordFacts { has_tab: false, has_newline: false, has_numbers: false, has_korean: false };

        fn s(v: &[&str]) -> Vec<String> {
            v.iter().map(|x| x.to_string()).collect()
        }

        fn facts_of_word(word: &str) -> TestWordFacts {
            let list = s(&[word]);
            get_test_word_facts(&[&list])
        }

        #[test]
        fn finds_nothing_in_plain_words() {
            let a = s(&["the ", "cat"]);
            let b = s(&["sat"]);
            assert_eq!(get_test_word_facts(&[&a, &b]), NONE);
        }

        #[test]
        fn finds_a_tab() {
            assert_eq!(facts_of_word("a\tb"), TestWordFacts { has_tab: true, ..NONE });
        }

        #[test]
        fn finds_a_newline() {
            assert_eq!(facts_of_word("end\n"), TestWordFacts { has_newline: true, ..NONE });
        }

        #[test]
        fn finds_a_digit() {
            assert_eq!(facts_of_word("abc1"), TestWordFacts { has_numbers: true, ..NONE });
        }

        #[test]
        fn finds_an_arabic_indic_digit() {
            assert_eq!(facts_of_word("٣"), TestWordFacts { has_numbers: true, ..NONE });
        }

        #[test]
        fn finds_a_devanagari_digit() {
            assert_eq!(facts_of_word("३"), TestWordFacts { has_numbers: true, ..NONE });
        }

        #[test]
        fn finds_a_hangul_syllable() {
            assert_eq!(facts_of_word("안녕"), TestWordFacts { has_korean: true, ..NONE });
        }

        #[test]
        fn finds_decomposed_hangul() {
            // "안녕".normalize("NFD"), written out (no normalization crate available)
            let nfd = "\u{110B}\u{1161}\u{11AB}\u{1102}\u{1167}\u{11BC}";
            assert_eq!(facts_of_word(nfd), TestWordFacts { has_korean: true, ..NONE });
        }

        #[test]
        fn finds_compatibility_jamo() {
            assert_eq!(facts_of_word("ㅎ"), TestWordFacts { has_korean: true, ..NONE });
        }

        #[test]
        fn finds_a_fact_only_in_the_wordset_not_the_generated_words() {
            let generated = s(&["the ", "cat "]);
            let wordset = s(&["the", "cat", "a1", "안녕"]);
            assert_eq!(
                get_test_word_facts(&[&generated, &wordset]),
                TestWordFacts { has_numbers: true, has_korean: true, ..NONE }
            );
        }
    }
}

// ---------------------------------------------------------------------------
// lazy-mode.spec.ts — describe("lazy-mode") > describe("replaceAccents")
// ---------------------------------------------------------------------------
mod lazy_mode {
    mod replace_accents {
        use super::super::*;

        fn accents(v: &[(&str, &str)]) -> Accents {
            v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
        }

        #[test]
        fn should_replace_common_accents() {
            assert_eq!(replace_accents("Héllö", None), "Hello");
        }

        #[test]
        fn should_extend_common_accents_with_additional_accents() {
            assert_eq!(replace_accents("Héllö", Some(&accents(&[("ö", "oe")]))), "Helloe");
        }

        #[test]
        fn should_remove_accent_if_empty() {
            assert_eq!(replace_accents("خصوصًا", Some(&accents(&[("ٌ", "")]))), "خصوصا");
        }

        #[test]
        fn should_ignore_empty_word() {
            assert_eq!(replace_accents("", None), "");
        }

        #[test]
        fn should_correctly_use_additional_accents() {
            let additional = accents(&[("abc", "1"), ("def", "22"), ("gh", "333")]);
            let tests = [
                ("abc", "111"),
                ("abcdef", "111222222"),
                ("gh", "333333"),
                ("abcdefgh", "111222222333333"),
                ("zzdzz", "zz22zz"),
            ];
            for (input, expected) in tests {
                assert_eq!(replace_accents(input, Some(&additional)), expected, "input {input:?}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// british-english.spec.ts — describe("british-english") > describe("replace")
// beforeEach sets Config.mode = "time", i.e. is_quote_mode = false.
// Upstream passes previousWord "" which is `Some("")` here.
// ---------------------------------------------------------------------------
mod british_english {
    mod replace {
        use super::super::*;

        fn r(word: &str, previous: &str) -> String {
            replace(word, Some(previous), false)
        }

        #[test]
        fn should_not_replace_words_with_no_rule() {
            assert_eq!(r("test", ""), "test");
            assert_eq!(r("Test", ""), "Test");
        }

        #[test]
        fn should_replace_words() {
            assert_eq!(r("math", ""), "maths");
            assert_eq!(r("Math", ""), "Maths");
        }

        #[test]
        fn should_replace_words_with_non_word_characters_around() {
            assert_eq!(r(" :math-. ", ""), " :maths-. ");
            assert_eq!(r(" :Math-. ", ""), " :Maths-. ");
        }

        #[test]
        fn should_not_replace_in_quote_mode_if_previous_word_matches_excepted_words() {
            // Config.mode = "quote"
            assert_eq!(replace("tire", Some("will"), true), "tire");
            assert_eq!(replace("tire", Some(""), true), "tyre");
        }

        #[test]
        fn should_replace_hyphenated_words() {
            assert_eq!(r("cream-colored", ""), "cream-coloured");
            assert_eq!(r("armor-flavoring", ""), "armour-flavouring");
        }

        #[test]
        fn should_convert_double_quotes_to_single_quotes() {
            assert_eq!(r("\"hello\"", ""), "'hello'");
            assert_eq!(r("\"test\"", ""), "'test'");
            assert_eq!(r("\"Hello World\"", ""), "'Hello World'");
        }

        #[test]
        fn should_convert_double_quotes_and_replace_words() {
            assert_eq!(r("\"color\"", ""), "'colour'");
            assert_eq!(r("\"math\"", ""), "'maths'");
            assert_eq!(r("\"Color\"", ""), "'Colour'");
        }

        #[test]
        fn should_handle_multiple_double_quotes_in_a_word() {
            assert_eq!(r("He said \"hello\" and \"goodbye\"", ""), "He said 'hello' and 'goodbye'");
        }

        #[test]
        fn should_not_affect_words_without_double_quotes() {
            assert_eq!(r("'hello'", ""), "'hello'");
            assert_eq!(r("test", ""), "test");
        }

        #[test]
        fn ignores_prototype_related_property_names_e_g_constructor_proto() {
            assert_eq!(r("constructor", ""), "constructor");
            assert_eq!(r("__proto__", ""), "__proto__");
        }
    }
}

// ---------------------------------------------------------------------------
// test-words.spec.ts — describe("test-words")
// The mocked `isLanguageRightToLeft` / `isDirectionReversed` (default false)
// are the `DirectionContext` passed to `push`; `words.reset()` in beforeEach is
// a fresh `Words::new()` per test.
// ---------------------------------------------------------------------------
mod test_words {
    use super::*;

    const LTR_CTX: DirectionContext = DirectionContext { language_rtl: false, reversed: false };

    fn texts(w: &Words) -> Vec<String> {
        w.all().iter().map(|x| x.text.clone()).collect()
    }

    fn with_commit(w: &Words) -> Vec<String> {
        w.all().iter().map(|x| x.text_with_commit.clone()).collect()
    }

    mod push {
        use super::*;

        #[test]
        fn splits_the_trailing_separator_into_the_commit_char() {
            let mut words = Words::new();
            words.push("the ", 0, LTR_CTX);
            words.push("cat ", 0, LTR_CTX);
            words.push("sat", 0, LTR_CTX);
            assert_eq!(texts(&words), ["the", "cat", "sat"]);
            assert_eq!(
                words.all().iter().map(|w| w.commit.as_str()).collect::<Vec<_>>(),
                [" ", " ", ""]
            );
            assert_eq!(with_commit(&words), ["the ", "cat ", "sat"]);
            // CommitChar is the Rust representation of the commit string
            assert_eq!(words.all()[2].commit, CommitChar::None);
        }

        #[test]
        fn tracks_length_and_section_indexes() {
            let mut words = Words::new();
            words.push("a ", 3, LTR_CTX);
            words.push("b", 5, LTR_CTX);
            assert_eq!(words.len(), 2);
            assert_eq!(words.all().iter().map(|w| w.section_index).collect::<Vec<_>>(), [3, 5]);
        }
    }

    mod direction {
        use super::*;

        fn pushed(words: &mut Words, word: &str, language_rtl: bool, reversed: bool) -> Direction {
            words.push(word, 0, DirectionContext { language_rtl, reversed }).direction
        }

        #[test]
        fn comes_from_the_word_s_own_characters() {
            let mut words = Words::new();
            assert_eq!(pushed(&mut words, "hello ", true, false), Direction::Ltr);
            assert_eq!(pushed(&mut words, "שלום ", false, false), Direction::Rtl);
        }

        #[test]
        fn falls_back_to_the_language_without_directional_characters() {
            let mut words = Words::new();
            assert_eq!(pushed(&mut words, "!!! ", false, false), Direction::Ltr);
            assert_eq!(pushed(&mut words, "!!! ", true, false), Direction::Rtl);
        }

        #[test]
        fn is_reversed_including_the_fallback() {
            let mut words = Words::new();
            assert_eq!(pushed(&mut words, "hello ", false, true), Direction::Rtl);
            assert_eq!(pushed(&mut words, "שלום ", false, true), Direction::Ltr);
            assert_eq!(pushed(&mut words, "!!! ", false, true), Direction::Rtl);
        }

        #[test]
        fn is_resolved_again_when_a_repeated_test_pushes_the_same_word() {
            let mut words = Words::new();
            assert_eq!(pushed(&mut words, "hello ", false, false), Direction::Ltr);
            words.reset();
            assert_eq!(pushed(&mut words, "hello ", false, true), Direction::Rtl);
        }

        #[test]
        fn is_kept_by_raw_words() {
            let mut words = Words::new();
            words.push("שלום ", 0, LTR_CTX);
            assert_eq!(words.get_raw(0).map(|w| w.direction), Some(Direction::Rtl));
        }
    }

    mod remove_commit_character_from_last_word {
        use super::*;

        #[test]
        fn strips_a_trailing_space_from_the_last_word() {
            let mut words = Words::new();
            words.push("the ", 0, LTR_CTX);
            words.push("end ", 0, LTR_CTX);
            words.remove_commit_character_from_last_word();
            assert_eq!(with_commit(&words), ["the ", "end"]);
        }

        #[test]
        fn strips_a_trailing_newline_from_the_last_word() {
            let mut words = Words::new();
            words.push("line\n", 0, LTR_CTX);
            words.remove_commit_character_from_last_word();
            assert_eq!(with_commit(&words), ["line"]);
        }

        #[test]
        fn leaves_a_bare_last_word_unchanged() {
            let mut words = Words::new();
            words.push("the ", 0, LTR_CTX);
            words.push("end", 0, LTR_CTX);
            words.remove_commit_character_from_last_word();
            assert_eq!(with_commit(&words), ["the ", "end"]);
        }

        #[test]
        fn does_nothing_on_an_empty_list() {
            let mut words = Words::new();
            // a panic would fail the test, mirroring `.not.toThrow()`
            words.remove_commit_character_from_last_word();
            assert!(words.all().is_empty());
        }

        #[test]
        fn does_not_empty_the_last_word_when_it_s_only_a_newline() {
            let mut words = Words::new();
            words.push("word\n", 0, LTR_CTX);
            words.push("\n", 0, LTR_CTX);
            words.remove_commit_character_from_last_word();
            assert_eq!(with_commit(&words), ["word\n", "\n"]);
        }
    }
}

// ---------------------------------------------------------------------------
// utils/generate.spec.ts
// SKIPPED: describe("hexadecimal") > "should generate a random hexadecimal
//   string" — `getHexadecimal` has no Rust counterpart.
// SKIPPED: describe("specials") > "should generate valid special character
//   strings" — `getSpecials` (and `__testing.specials`) have no Rust counterpart.
// The spec has no `getNumbers` cases.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// controllers/quotes-controller.spec.ts
// SKIPPED: describe("quotes controller config effects") > "updates the queue on
//   quote length changes" — it tests the reactive config-store subscription
//   (`setConfigStore("quoteLength", ...)` triggering `updateQuoteQueue`). The
//   Rust `QuotesController` has no config store or subscription; callers invoke
//   `update_quote_queue` directly, and the queue is private, so there is no
//   observable "last called with" to assert on.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// test/custom-text.spec.ts
// The spec contains no cases for the settings behaviour that exists in Rust
// (`CustomTextSettings::default`, `set_text`, `set_mode`). Every case tests the
// named saved-text store (`setCustomText` / `getCustomText` /
// `getCustomTextNames` / `deleteCustomText` / long-text progress /
// pipe-delimited saved texts / localStorage schema migration), which is backed
// by localStorage and not ported. All 23 cases are skipped for that reason:
// SKIPPED: setCustomText / getCustomText (6):
//   should store and retrieve short custom text; should join string arrays into
//   a single text; should store short custom text with the unified object
//   structure; should store long custom text with initial progress 0; should
//   store short and long custom texts separately; should throw when getting a
//   custom text that does not exist
// SKIPPED: long custom text progress (4):
//   should default progress to 0; should update and persist progress; should
//   read progress back from localStorage; should throw when the custom text
//   does not exist
// SKIPPED: deleteCustomText / getCustomTextNames (3):
//   should delete short custom text; should delete long custom text; should
//   only delete from the matching store
// SKIPPED: pipe delimiter (5):
//   should keep pipes in stored text and read it back as sections; should join
//   word arrays with pipes when saving with the flag; should keep pipes in
//   stored long text and track progress per section; should default
//   isPipeDelimiter to false for legacy entries; should keep the flag when
//   migrating mixed legacy entries
// SKIPPED: migration to the unified schema (5):
//   should migrate old short custom text (string values) to objects; should
//   keep progress when migrating old long custom text; should ignore invalid
//   entries during migration; should fall back to empty for non-object old
//   data; should round-trip migrated entries through setCustomText
// ---------------------------------------------------------------------------
