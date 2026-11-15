//! Port of upstream `frontend/__tests__/input/`:
//! - `helpers/util.spec.ts` (`getCommitCharacterType`)
//! - `helpers/validation.spec.ts` (`isCharCorrect`, `shouldGoToNextWord`)
//! - `helpers/fail-or-finish.spec.ts` (`checkIfFailedDueToMinBurst`,
//!   `checkIfFailedDueToDifficulty`, `checkIfFinished`)
//! - `handlers/insert-text.spec.ts` (`onInsertText` delete on error)
//!
//! The helpers are private methods of `TestSession`, so each case drives the
//! public input API instead: the session gets the spec's target words, the
//! spec's `inputValue` is typed as a prefix (under a neutral config that can
//! neither commit nor finish), then the spec's config/funbox is applied and the
//! spec's `data` is typed through `on_input` (upstream's `onInsertText`; the
//! element already contains the data, exactly like the upstream `type` helper).
//! The helper's result is then read from observable state:
//! - `isCharCorrect`         -> `correct` of the logged insert event
//! - `shouldGoToNextWord`    -> `commitsWord` of the logged insert event
//! - `getCommitCharacterType`-> `commitsWord` (with default config every
//!   commit character goes to the next word, a non-commit never does)
//! - `checkIfFailedDueTo*`   -> `fail_reason` + `finish_pending()`
//! - `checkIfFinished`       -> `finish_pending()`

use std::collections::HashSet;

use engine::{
    config::{Config, DeleteOnError, Difficulty, LiveStyle, MinBurst, Mode, OppositeShiftMode, StopOnError},
    events::{
        helpers::{find_input_value_mismatches, get_events_for_word},
        types::{DeleteInputType, InputEventData, InputOp},
    },
    random::Seeded,
    session::*,
    words::{generator::FunboxHooks, test_words::DirectionContext},
};

// ---------------------------------------------------------------------------
// harness
// ---------------------------------------------------------------------------

/// `isWordRendered` mock: words that scrolled off are not rendered.
#[derive(Default)]
struct Ui {
    scrolled_off: HashSet<usize>,
}
impl UiHooks for Ui {
    fn is_word_rendered(&self, index: usize) -> bool {
        !self.scrolled_off.contains(&index)
    }
}

/// `isFunboxActiveWithProperty("nospace")` mocked true.
struct Nospace;
impl FunboxHooks for Nospace {
    fn has_nospace(&self) -> bool {
        true
    }
}

struct H {
    s: TestSession,
    el: StringInput,
    ui: Ui,
}

/// Prefix typing config: words mode with `words: 0` never has all words
/// generated, so typing the prefix can never finish the test.
fn neutral() -> Config {
    Config { mode: Mode::Words, words: 0, ..Config::default() }
}

impl H {
    /// A session whose word list is exactly `words` (pushed like
    /// `TestWords.words.push`).
    fn new(config: Config, words: &[&str]) -> Self {
        let mut s = TestSession::new(config, Box::new(Seeded::new(1)));
        s.words.reset();
        for (i, w) in words.iter().enumerate() {
            s.words.push(w, i, DirectionContext::default());
        }
        H { s, el: StringInput(" ".into()), ui: Ui::default() }
    }

    /// `words` followed by 101 filler words: the target is never the last
    /// word (so nothing finishes) and `addWord` stays under its 100-word
    /// lookahead bound (so committing a word never asks the generator, which
    /// has no wordset here).
    fn with_fillers(config: Config, words: &[&str]) -> Self {
        let mut all: Vec<&str> = words.to_vec();
        all.extend(std::iter::repeat_n("filler ", 101));
        Self::new(config, &all)
    }

    /// Upstream's `type(data, now)`: append to the element, then `onInsertText`.
    fn ty_at(&mut self, data: &str, now: f64) {
        let v = self.el.value();
        self.el.set_value(format!("{v}{data}"));
        self.s.on_input(InputKind::InsertText(data.to_string()), now, &mut self.el, &self.ui);
    }

    fn ty(&mut self, data: &str) {
        self.ty_at(data, 1000.0);
    }

    fn type_str(&mut self, text: &str) {
        for ch in text.chars() {
            self.ty(&ch.to_string());
        }
    }

    /// `getInputElementValue().inputValue`.
    fn get_input(&self) -> String {
        let mut c = self.el.0.chars();
        c.next();
        c.as_str().to_string()
    }

    /// The most recently logged insert event.
    fn last_insert(&self) -> InputEventData {
        self.s
            .recorder
            .get_all_test_events()
            .iter()
            .filter_map(|e| e.input())
            .filter(|d| matches!(d.op, InputOp::Insert { .. }))
            .last()
            .cloned()
            .expect("an insert event was logged")
    }

    fn last_commits_word(&self) -> bool {
        match self.last_insert().op {
            InputOp::Insert { commits_word, .. } => commits_word,
            _ => unreachable!(),
        }
    }

    fn input_events_for_word(&self, word_index: usize) -> Vec<InputEventData> {
        let all = self.s.recorder.get_all_test_events();
        get_events_for_word(&all, word_index).into_iter().filter_map(|e| e.input().cloned()).collect()
    }

    /// The deletion events only, as `[inputType, charIndex, inputValue]` triples.
    fn deletes_for_word(&self, word_index: usize) -> Vec<(DeleteInputType, usize, String)> {
        self.input_events_for_word(word_index)
            .into_iter()
            .filter_map(|e| match e.op {
                InputOp::Delete { input_type, .. } => Some((input_type, e.char_index, e.input_value)),
                _ => None,
            })
            .collect()
    }
}

/// Target `words` (+ fillers), type `input` under the neutral config, then
/// apply `config` (and the nospace funbox if asked) and type `data`.
fn drive(words: &[&str], input: &str, config: Config, nospace: bool, data: &str) -> H {
    let mut h = H::with_fillers(neutral(), words);
    h.type_str(input);
    h.s.config = config;
    if nospace {
        h.s.funbox = Box::new(Nospace);
    }
    h.ty(data);
    h
}

// ===========================================================================
// helpers/util.spec.ts — getCommitCharacterType
// ===========================================================================
//
// Upstream asserts the exact return value ("separator" / "nospace" / false).
// With default config (stopOnError/deleteOnError off) a commit character always
// goes to the next word when the input is non-empty, so the observable is the
// insert event's `commitsWord` flag: true <=> a commit type, false <=> `false`.
// "separator" vs "nospace" behave identically for these inputs (non-empty
// input), so the exact variant is not observable; the commit/non-commit split is.

mod get_commit_character_type {
    use super::*;

    /// `isFunboxActiveWithProperty` returns `nospace`; config is upstream's
    /// (un-replaced) default.
    fn commits(data: &str, input: &str, target: &str, nospace: bool) -> bool {
        let h = drive(&[target], input, Config::default(), nospace, data);
        h.last_commits_word()
    }

    #[test]
    fn returns_separator_for_a_regular_space() {
        assert!(commits(" ", "tes", "test", false));
    }

    #[test]
    fn returns_separator_for_ideographic_space() {
        assert!(commits("\u{3000}", "tes", "test", false));
    }

    #[test]
    fn returns_separator_for_non_breaking_space() {
        assert!(commits("\u{00a0}", "tes", "test", false));
    }

    #[test]
    fn returns_separator_for_em_space() {
        assert!(commits("\u{2003}", "tes", "test", false));
    }

    #[test]
    fn returns_separator_for_zero_width_space() {
        assert!(commits("\u{200b}", "tes", "test", false));
    }

    #[test]
    fn returns_separator_for_a_newline() {
        assert!(commits("\n", "tes", "test", false));
    }

    // The `expect(isFunboxActiveWithProperty).toHaveBeenCalledWith("nospace")`
    // spy assertion is not observable through the public API; the return-value
    // assertion is ported.
    #[test]
    fn returns_false_for_a_regular_letter_when_nospace_is_inactive() {
        assert!(!commits("t", "tes", "test", false));
    }

    mod nospace_funbox {
        use super::*;

        #[test]
        fn returns_nospace_when_the_char_completes_the_target_word() {
            assert!(commits("t", "tes", "test", true));
        }

        #[test]
        fn returns_false_when_the_word_is_not_yet_complete() {
            assert!(!commits("s", "te", "test", true));
        }

        #[test]
        fn returns_false_when_input_already_exceeds_the_target_length() {
            assert!(!commits("x", "test", "test", true));
        }

        #[test]
        fn still_returns_separator_for_a_space() {
            assert!(commits(" ", "tes", "test", true));
        }
    }
}

// ===========================================================================
// helpers/validation.spec.ts — isCharCorrect
// ===========================================================================

mod is_char_correct {
    use super::*;

    fn base() -> Config {
        Config {
            mode: Mode::Words,
            language: "english".into(),
            stop_on_error: StopOnError::Off,
            difficulty: Difficulty::Normal,
            strict_space: false,
            ..Config::default()
        }
    }

    /// `isCharCorrect({data, inputValue, targetWord, correctShiftUsed})`.
    /// `correctShiftUsed` is passed exactly by turning opposite shift mode on
    /// (otherwise the session passes `null`) and setting the shift state.
    fn check(config: Config, data: &str, input: &str, word: &str, correct_shift_used: bool) -> bool {
        let config = Config { opposite_shift_mode: OppositeShiftMode::On, ..config };
        let mut h = H::with_fillers(neutral(), &[word]);
        h.type_str(input);
        h.s.config = config;
        h.s.correct_shift_used = correct_shift_used;
        h.ty(data);
        h.last_insert().correct().expect("insert event")
    }

    mod zen_mode {
        use super::*;

        #[test]
        fn always_returns_true() {
            let config = Config { mode: Mode::Zen, ..base() };
            assert!(check(config, "a", "test", "word", true));
        }
    }

    mod shift_key {
        use super::*;

        #[test]
        fn returns_false_if_correct_shift_was_not_used() {
            assert!(!check(base(), "A", "test", "testA", false));
        }
    }

    mod space_handling {
        use super::*;

        #[test]
        fn returns_false_in_the_middle_of_a_word() {
            assert!(!check(base(), " ", "wor", "word", true));
        }

        #[test]
        fn returns_false_at_the_start_of_a_word() {
            assert!(!check(base(), " ", "", "word", true));
        }

        #[test]
        fn returns_false_when_longer_than_a_word() {
            assert!(!check(base(), " ", "wordwordword", "word", true));
        }
    }

    mod separator_at_the_end_of_a_word {
        use super::*;

        #[test]
        fn space_separator_at_the_correct_position() {
            assert!(check(base(), " ", "word", "word ", true));
        }

        #[test]
        fn space_separator_is_correct_even_after_a_wrong_letter() {
            assert!(check(base(), " ", "worx", "word ", true));
        }

        #[test]
        fn newline_separator_at_the_correct_position() {
            assert!(check(base(), "\n", "word", "word\n", true));
        }

        #[test]
        fn newline_separator_is_correct_even_after_a_wrong_letter() {
            assert!(check(base(), "\n", "xord", "word\n", true));
        }
    }

    mod standard_matching {
        use super::*;

        #[test]
        fn char_a_for_input_te_current_word_tea_true() {
            assert!(check(base(), "a", "te", "tea", true));
        }

        #[test]
        fn char_b_for_input_te_current_word_tea_false() {
            assert!(!check(base(), "b", "te", "tea", true));
        }

        #[test]
        fn char_x_for_input_tea_current_word_tea_false() {
            assert!(!check(base(), "x", "tea", "tea", true));
        }
    }
}

// ===========================================================================
// helpers/validation.spec.ts — shouldGoToNextWord
// ===========================================================================

mod should_go_to_next_word {
    use super::*;

    fn base() -> Config {
        Config {
            mode: Mode::Time,
            stop_on_error: StopOnError::Off,
            delete_on_error: DeleteOnError::Off,
            strict_space: false,
            difficulty: Difficulty::Normal,
            ..Config::default()
        }
    }

    /// `shouldGoToNextWord`. The commit character type is derived by the
    /// session from `data` (a separator for " " / "\n", nospace with the
    /// nospace funbox), matching the `commitCharacterType` each case passes.
    fn check(config: Config, data: &str, input: &str, target: &str, nospace: bool) -> bool {
        drive(&[target], input, config, nospace, data).last_commits_word()
    }

    #[test]
    fn returns_false_when_the_input_is_not_a_commit_character() {
        assert!(!check(base(), "a", "test", "test ", false));
    }

    #[test]
    fn returns_true_in_zen_mode() {
        assert!(check(Config { mode: Mode::Zen, ..base() }, " ", "test", "test ", false));
    }

    #[test]
    fn returns_true_when_committing_a_word_with_a_newline() {
        assert!(check(base(), "\n", "word", "word\n", false));
    }

    #[test]
    fn commits_a_nospace_1_letter_word_on_empty_input_strict_space_on() {
        let config = Config { strict_space: true, difficulty: Difficulty::Normal, ..base() };
        assert!(check(config, "a", "", "a", true));
    }

    #[test]
    fn commits_a_nospace_1_letter_word_on_empty_input_difficulty_expert() {
        let config = Config { strict_space: false, difficulty: Difficulty::Expert, ..base() };
        assert!(check(config, "a", "", "a", true));
    }

    mod logic_checks {
        use super::*;

        fn logic(input: &str, target: &str, config: Config) -> bool {
            check(config, " ", input, target, false)
        }

        fn cfg(stop: StopOnError, delete: DeleteOnError, strict: bool, difficulty: Difficulty) -> Config {
            Config { stop_on_error: stop, delete_on_error: delete, strict_space: strict, difficulty, ..base() }
        }

        #[test]
        fn go_to_next_word_on_correct_word() {
            let c = cfg(StopOnError::Off, DeleteOnError::Off, false, Difficulty::Normal);
            assert!(logic("hello", "hello ", c));
        }

        #[test]
        fn go_to_next_word_on_incorrect_word_stop_on_error_off() {
            let c = cfg(StopOnError::Off, DeleteOnError::Off, false, Difficulty::Normal);
            assert!(logic("hel", "hello ", c));
        }

        #[test]
        fn stay_on_incorrect_word_stop_on_error_letter() {
            let c = cfg(StopOnError::Letter, DeleteOnError::Off, false, Difficulty::Normal);
            assert!(!logic("hel", "hello ", c));
        }

        #[test]
        fn stay_on_incorrect_word_stop_on_error_word() {
            let c = cfg(StopOnError::Word, DeleteOnError::Off, false, Difficulty::Normal);
            assert!(!logic("hel", "hello ", c));
        }

        #[test]
        fn go_to_next_word_on_correct_word_stop_on_error_letter() {
            let c = cfg(StopOnError::Letter, DeleteOnError::Off, false, Difficulty::Normal);
            assert!(logic("hello", "hello ", c));
        }

        #[test]
        fn stay_on_empty_input_strict_space_on() {
            let c = cfg(StopOnError::Off, DeleteOnError::Off, true, Difficulty::Normal);
            assert!(!logic("", "hello ", c));
        }

        #[test]
        fn stay_on_empty_input_difficulty_not_normal_expert_or_master() {
            let c = cfg(StopOnError::Off, DeleteOnError::Off, false, Difficulty::Expert);
            assert!(!logic("", "hello ", c));
        }

        #[test]
        fn go_to_next_word_on_non_empty_input_strict_space_on() {
            let c = cfg(StopOnError::Off, DeleteOnError::Off, true, Difficulty::Normal);
            assert!(logic("h", "hello ", c));
        }

        #[test]
        fn stay_on_incorrect_word_delete_on_error_letter() {
            let c = cfg(StopOnError::Off, DeleteOnError::Letter, false, Difficulty::Normal);
            assert!(!logic("hel", "hello ", c));
        }

        #[test]
        fn stay_on_incorrect_word_delete_on_error_word() {
            let c = cfg(StopOnError::Off, DeleteOnError::Word, false, Difficulty::Normal);
            assert!(!logic("hel", "hello ", c));
        }

        #[test]
        fn go_to_next_word_on_correct_word_delete_on_error_letter() {
            let c = cfg(StopOnError::Off, DeleteOnError::Letter, false, Difficulty::Normal);
            assert!(logic("hello", "hello ", c));
        }
    }
}

// ===========================================================================
// helpers/fail-or-finish.spec.ts — checkIfFailedDueToMinBurst
// ===========================================================================
//
// `lastBurst` is the burst the session measures for the committed word. With
// `testInputWithData: "test"` / `currentWord: "test"` the word is committed by
// its last letter (nospace funbox), so the burst is over 4 letters + the
// trigger char: burst = round(60 / seconds from first to last letter). The
// last letter's timing is chosen to produce the spec's `lastBurst`.

mod check_if_failed_due_to_min_burst {
    use super::*;

    fn base() -> Config {
        Config { min_burst: MinBurst::Off, mode: Mode::Time, min_burst_custom_speed: 100.0, ..Config::default() }
    }

    /// Type "tes", then the final "t" `ms_for_word` after the first letter.
    fn failed(config: Config, ms_for_word: f64) -> bool {
        let mut h = H::with_fillers(neutral(), &["test"]);
        h.ty_at("t", 1000.0);
        h.ty_at("e", 1100.0);
        h.ty_at("s", 1200.0);
        h.s.config = config;
        h.s.funbox = Box::new(Nospace);
        h.ty_at("t", 1000.0 + ms_for_word);
        assert_eq!(h.s.active_word_index, 1, "the nospace commit increased the word index");
        h.s.finish_pending() && h.s.fail_reason == "min burst"
    }

    // lastBurst: 50 -> 1200ms. With minBurst off the session only measures the
    // burst when live burst is shown, so live burst is turned on to make
    // lastBurst actually 50 rather than null.
    #[test]
    fn returns_false_if_min_burst_is_off() {
        let config = Config { min_burst: MinBurst::Off, live_burst_style: LiveStyle::Text, ..base() };
        assert!(!failed(config, 1200.0));
    }

    // SKIPPED: returns false if lastBurst is null — with minBurst "fixed" the
    // session always measures the burst on a word commit (goToNextWord computes
    // it whenever minBurst != "off"), so lastBurst cannot be null through the
    // public API; upstream reaches this only by passing null directly.

    // lastBurst: 99 -> 606ms (round(60 / 0.606) = 99)
    #[test]
    fn returns_true_if_fixed_burst_is_too_slow() {
        let config = Config { min_burst: MinBurst::Fixed, min_burst_custom_speed: 100.0, ..base() };
        assert!(failed(config, 606.0));
    }

    // lastBurst: 100 -> 600ms
    #[test]
    fn returns_false_if_fixed_burst_is_fast_enough() {
        let config = Config { min_burst: MinBurst::Fixed, min_burst_custom_speed: 100.0, ..base() };
        assert!(!failed(config, 600.0));
    }

    // SKIPPED: returns true if flex burst is too slow — depends on `whorf`
    // being mocked to return 50; Rust calls the real `whorf(100, 4)` = 94 and
    // it cannot be mocked from an integration test.
    // SKIPPED: returns false if flex burst is fast enough — same: needs the
    // `whorf` mock (50); the real threshold for a 4-letter word is 94.
    // SKIPPED: uses correct length for whorf calculation in zen mode — asserts
    // the arguments of a `whorf` spy (`toHaveBeenCalledWith(100, 8)`); the
    // call is not observable (lastBurst 50 fails for both length 8 and 7).
    // SKIPPED: uses correct length for whorf calculation in normal mode —
    // same: a spy assertion (`toHaveBeenCalledWith(100, 6)`), not observable.
}

// ===========================================================================
// helpers/fail-or-finish.spec.ts — checkIfFailedDueToDifficulty
// ===========================================================================
//
// `correct` is computed by the session from data/testInput/targetWord rather
// than passed in. Every ported row's `correct` agrees with what the session
// computes, or (zen, expert) the row's outcome does not depend on it.

mod check_if_failed_due_to_difficulty {
    use super::*;

    fn failed(mode: Mode, difficulty: Difficulty, data: &str, test_input: &str, target: &str, nospace: bool) -> bool {
        let config = Config { mode, difficulty, ..Config::default() };
        let h = drive(&[target], test_input, config, nospace, data);
        h.s.finish_pending() && h.s.fail_reason == "difficulty"
    }

    use Difficulty::*;
    use Mode::{Time, Zen};

    #[test]
    fn zen_mode_master_never_fails() {
        assert!(!failed(Zen, Master, " ", "hello", "hello ", false));
    }

    #[test]
    fn zen_mode_never_fails() {
        assert!(!failed(Zen, Normal, " ", "hello", "hello ", false));
    }

    #[test]
    fn normal_typing_incorrect_never_fails() {
        assert!(!failed(Time, Normal, "h", "hell", "hello", false));
    }

    #[test]
    fn normal_typing_space_incorrect_never_fails() {
        assert!(!failed(Time, Normal, " ", "hell", "hello ", false));
    }

    #[test]
    fn normal_typing_correct_never_fails() {
        assert!(!failed(Time, Normal, "o", "hell", "hello", false));
    }

    #[test]
    fn normal_typing_space_correct_never_fails() {
        assert!(!failed(Time, Normal, " ", "hello", "hello ", false));
    }

    #[test]
    fn expert_fail_if_incorrect_space() {
        assert!(failed(Time, Expert, " ", "he", "hello ", false));
    }

    #[test]
    fn expert_dont_fail_if_space_is_the_first_character() {
        assert!(!failed(Time, Expert, " ", "", "hello ", false));
    }

    #[test]
    fn expert_dont_fail_if_just_typing_incorrect() {
        assert!(!failed(Time, Expert, "h", "hell", "hello", false));
    }

    #[test]
    fn expert_dont_fail_if_just_typing_correct() {
        assert!(!failed(Time, Expert, "o", "hell", "hello", false));
    }

    #[test]
    fn expert_fail_on_incorrect_nospace_1_letter_word_on_empty_input() {
        assert!(failed(Time, Expert, "b", "", "a", true));
    }

    #[test]
    fn expert_dont_fail_on_correct_nospace_1_letter_word_on_empty_input() {
        assert!(!failed(Time, Expert, "a", "", "a", true));
    }

    // upstream passes correct: false although "o" matches "hello"[4]; expert
    // ignores `correct`, so the row is still exact.
    #[test]
    fn expert_fail_on_incorrect_nospace_multi_letter_word_commit() {
        assert!(failed(Time, Expert, "o", "helx", "hello", true));
    }

    #[test]
    fn master_fail_if_incorrect_char() {
        assert!(failed(Time, Master, "h", "hell", "hello", false));
    }

    // SKIPPED: "master - fail if incorrect first space" — the row passes
    // `correct: true` for data " " on empty input against "hello ", but the
    // session derives `correct` itself (" " vs target char "h" is incorrect),
    // so `correct: true` with these inputs cannot be produced through the
    // public API, and master's outcome depends only on `correct`.

    #[test]
    fn master_dont_fail_if_correct_char() {
        assert!(!failed(Time, Master, "a", "te", "tea", false));
    }

    #[test]
    fn master_dont_fail_if_correct_space() {
        assert!(!failed(Time, Master, " ", "hello", "hello ", false));
    }
}

// ===========================================================================
// helpers/fail-or-finish.spec.ts — checkIfFinished
// ===========================================================================
//
// `allWordsTyped` <=> the target is the last word; `allWordsGenerated` <=> in
// words mode `config.words` equals the word count (one more makes it false).
// `goingToNextWord` is derived from the typed data (the "wo " row commits with
// its space). The prefix is typed under the neutral config, which never
// finishes, so only the spec's final call is checked.

mod check_if_finished {
    use super::*;

    struct Case {
        all_words_typed: bool,
        all_words_generated: bool,
        test_input_with_data: &'static str,
        current_word: &'static str,
        quick_end: bool,
        stop_on_error: StopOnError,
        delete_on_error: DeleteOnError,
    }

    fn case(all_words_typed: bool, test_input_with_data: &'static str, current_word: &'static str) -> Case {
        Case {
            all_words_typed,
            all_words_generated: true,
            test_input_with_data,
            current_word,
            quick_end: false,
            stop_on_error: StopOnError::Off,
            delete_on_error: DeleteOnError::Off,
        }
    }

    fn finished(c: Case) -> bool {
        let mut words = vec![c.current_word];
        if !c.all_words_typed {
            words.push("next");
        }
        let n = words.len() as u32;
        let mut h = H::new(neutral(), &words);
        let units: Vec<char> = c.test_input_with_data.chars().collect();
        let (prefix, data) = units.split_at(units.len() - 1);
        h.type_str(&prefix.iter().collect::<String>());
        assert!(!h.s.finish_pending());
        h.s.config = Config {
            mode: Mode::Words,
            words: if c.all_words_generated { n } else { n + 1 },
            quick_end: c.quick_end,
            stop_on_error: c.stop_on_error,
            delete_on_error: c.delete_on_error,
            ..Config::default()
        };
        h.ty(&data[0].to_string());
        h.s.finish_pending()
    }

    #[test]
    fn false_if_not_all_words_typed() {
        assert!(!finished(case(false, "word", "word")));
    }

    #[test]
    fn false_if_not_all_words_generated_but_on_the_last_word() {
        assert!(!finished(Case { all_words_generated: false, ..case(true, "word", "word") }));
    }

    #[test]
    fn true_if_last_word_is_correct() {
        assert!(finished(case(true, "word", "word")));
    }

    #[test]
    fn true_if_quick_end_enabled_and_lengths_match() {
        assert!(finished(Case { quick_end: true, ..case(true, "asdf", "word") }));
    }

    #[test]
    fn false_if_quick_end_disabled_and_lengths_match() {
        assert!(!finished(Case { quick_end: false, ..case(true, "asdf", "word") }));
    }

    #[test]
    fn false_if_quick_end_enabled_lengths_match_but_stop_on_error_is_on() {
        assert!(!finished(Case { quick_end: true, stop_on_error: StopOnError::Letter, ..case(true, "asdf", "word") }));
    }

    #[test]
    fn false_if_quick_end_enabled_lengths_match_but_delete_on_error_is_on() {
        assert!(!finished(Case {
            quick_end: true,
            delete_on_error: DeleteOnError::Letter,
            ..case(true, "asdf", "word")
        }));
    }

    #[test]
    fn true_if_quick_end_enabled_lengths_match_and_delete_on_error_is_off() {
        assert!(finished(Case { quick_end: true, delete_on_error: DeleteOnError::Off, ..case(true, "asdf", "word") }));
    }

    #[test]
    fn true_if_space_on_the_last_word() {
        assert!(finished(case(true, "wo ", "word")));
    }

    #[test]
    fn false_if_still_typing_quickend_disabled() {
        assert!(!finished(case(true, "wordwordword", "word")));
    }
}

// ===========================================================================
// handlers/insert-text.spec.ts — onInsertText - delete on error
// ===========================================================================
//
// `goToNextWord` / `goToPreviousWord` are real here; "was called" is observed
// through the `BeforeWordChange(Forward/Back)` effects they emit.
// `areAllWordsGenerated` (mocked true) is `config.words` = 2 for the two words.

mod on_insert_text_delete_on_error {
    use super::*;
    use DeleteInputType::{DeleteContentBackward as DCB, DeleteWordBackward as DWB};

    fn base() -> Config {
        Config {
            mode: Mode::Words,
            words: 2,
            language: "english".into(),
            delete_on_error: DeleteOnError::Letter,
            stop_on_error: StopOnError::Off,
            difficulty: Difficulty::Normal,
            strict_space: false,
            opposite_shift_mode: OppositeShiftMode::Off,
            keymap_mode: engine::config::KeymapMode::Off,
            blind_mode: false,
            ..Config::default()
        }
    }

    /// `pushWords("hello", "world")`.
    fn setup(config: Config) -> H {
        H::new(config, &["hello ", "world"])
    }

    fn d(t: DeleteInputType, i: usize, v: &str) -> (DeleteInputType, usize, String) {
        (t, i, v.to_string())
    }

    fn went_back(effects: &[Effect]) -> bool {
        effects.contains(&Effect::BeforeWordChange(WordChangeDirection::Back))
    }

    fn went_forward(effects: &[Effect]) -> bool {
        effects.contains(&Effect::BeforeWordChange(WordChangeDirection::Forward))
    }

    fn no_mismatches(h: &H, word_index: usize) {
        assert_eq!(find_input_value_mismatches(&h.input_events_for_word(word_index)), vec![]);
    }

    mod letter_mode {
        use super::*;

        #[test]
        fn deletes_the_incorrect_char_and_the_one_before_it() {
            let mut h = setup(base());
            h.ty("h");
            h.ty("e");
            h.ty("x");

            assert_eq!(h.deletes_for_word(0), vec![d(DCB, 3, "he"), d(DCB, 2, "h")]);
            assert_eq!(h.get_input(), "h");
            no_mismatches(&h, 0);
        }

        #[test]
        fn deletes_only_the_incorrect_char_at_the_start_of_a_word() {
            let mut h = setup(base());
            h.ty("x");

            assert_eq!(h.deletes_for_word(0), vec![d(DCB, 1, "")]);
            assert_eq!(h.get_input(), "");
            no_mismatches(&h, 0);
        }

        #[test]
        fn does_not_go_back_a_word_without_a_hard_variant() {
            let mut h = setup(base());
            h.type_str("hello ");
            assert_eq!(h.s.active_word_index, 1);

            h.ty("x");

            assert!(!went_back(&h.s.drain_effects()));
            assert_eq!(h.s.active_word_index, 1);
        }

        #[test]
        fn deletes_an_incorrect_separator_instead_of_committing_the_word() {
            let mut h = setup(base());
            h.ty("h");
            h.ty("e");
            h.ty(" ");

            assert!(!went_forward(&h.s.drain_effects()));
            assert_eq!(h.s.active_word_index, 0);
            assert_eq!(h.deletes_for_word(0), vec![d(DCB, 3, "he"), d(DCB, 2, "h")]);
            no_mismatches(&h, 0);
        }
    }

    mod word_mode {
        use super::*;

        #[test]
        fn clears_the_whole_word_in_one_event() {
            let mut h = setup(Config { delete_on_error: DeleteOnError::Word, stop_on_error: StopOnError::Off, ..base() });
            h.ty("h");
            h.ty("e");
            h.ty("x");

            assert_eq!(h.deletes_for_word(0), vec![d(DWB, 3, "")]);
            assert_eq!(h.get_input(), "");
            no_mismatches(&h, 0);
        }
    }

    mod hard_variants {
        use super::*;

        fn hard(mode: DeleteOnError) -> Config {
            Config { delete_on_error: mode, stop_on_error: StopOnError::Off, ..base() }
        }

        // `toHaveBeenCalledWith("deleteContentBackward")`: the Back effect shows
        // goToPreviousWord ran; the input type it ran with is the type of the
        // regression event it logs on word 0 (asserted via deletesForWord(0)).
        #[test]
        fn letter_hard_regresses_on_a_first_char_mistake() {
            let mut h = setup(hard(DeleteOnError::LetterHard));
            h.type_str("hello ");
            assert_eq!(h.s.active_word_index, 1);
            h.s.drain_effects();

            h.ty("x");

            assert!(went_back(&h.s.drain_effects()));
            assert_eq!(h.s.active_word_index, 0);
            // the incorrect char is deleted from the word it was typed in...
            assert_eq!(h.deletes_for_word(1), vec![d(DCB, 1, "")]);
            // ...then the regression lands on the previous word, separator removed
            assert_eq!(h.deletes_for_word(0), vec![d(DCB, 5, "hello")]);
            assert_eq!(h.get_input(), "hello");
            no_mismatches(&h, 0);
            no_mismatches(&h, 1);
        }

        #[test]
        fn word_hard_clears_the_word_it_regresses_into() {
            let mut h = setup(hard(DeleteOnError::WordHard));
            h.type_str("hello ");
            h.s.drain_effects();

            h.ty("x");

            assert!(went_back(&h.s.drain_effects()));
            assert_eq!(h.deletes_for_word(1), vec![d(DWB, 1, "")]);
            // the whole previous word goes too, so the post-navigation length is 0
            assert_eq!(h.deletes_for_word(0), vec![d(DWB, 0, "")]);
            assert_eq!(h.get_input(), "");
        }

        #[test]
        fn does_not_regress_past_the_first_word() {
            let mut h = setup(hard(DeleteOnError::LetterHard));

            h.ty("x");

            assert!(!went_back(&h.s.drain_effects()));
            assert_eq!(h.s.active_word_index, 0);
            assert_eq!(h.deletes_for_word(0), vec![d(DCB, 1, "")]);
        }

        #[test]
        fn does_not_regress_into_a_word_that_scrolled_off_the_screen() {
            let mut h = setup(hard(DeleteOnError::LetterHard));
            h.type_str("hello ");
            h.ui.scrolled_off.insert(0);
            h.s.drain_effects();

            h.ty("x");

            assert!(!went_back(&h.s.drain_effects()));
            assert_eq!(h.s.active_word_index, 1);
            assert_eq!(h.deletes_for_word(1), vec![d(DCB, 1, "")]);
            assert_eq!(h.get_input(), "");
        }

        #[test]
        fn does_not_regress_on_a_mistake_later_in_the_word() {
            let mut h = setup(hard(DeleteOnError::LetterHard));
            h.type_str("hello ");
            h.ty("w");
            h.s.drain_effects();

            h.ty("x");

            assert!(!went_back(&h.s.drain_effects()));
            assert_eq!(h.s.active_word_index, 1);
            assert_eq!(h.get_input(), "");
        }
    }

    mod when_it_must_not_fire {
        use super::*;

        #[test]
        fn stays_quiet_on_a_correct_character() {
            let mut h = setup(base());
            h.ty("h");

            assert_eq!(h.deletes_for_word(0), vec![]);
            assert_eq!(h.get_input(), "h");
        }

        #[test]
        fn stays_quiet_when_the_config_is_off() {
            let mut h = setup(Config { delete_on_error: DeleteOnError::Off, stop_on_error: StopOnError::Off, ..base() });
            h.ty("x");

            assert_eq!(h.deletes_for_word(0), vec![]);
            assert_eq!(h.get_input(), "x");
        }

        #[test]
        fn stays_quiet_when_opposite_shift_already_took_the_char_back() {
            let mut h = setup(Config {
                delete_on_error: DeleteOnError::Letter,
                stop_on_error: StopOnError::Off,
                opposite_shift_mode: OppositeShiftMode::On,
                ..base()
            });
            h.s.correct_shift_used = false;
            h.ty("h");

            // the char was removed by the shift check, so there is nothing to delete
            assert_eq!(h.deletes_for_word(0), vec![]);
            assert_eq!(h.get_input(), "");
        }
    }

    #[test]
    fn marks_its_deletions_automatic_and_still_counts_the_mistake() {
        let mut h = setup(base());
        h.ty("h");
        h.ty("x");

        let events = h.input_events_for_word(0);
        // upstream: [undefined (h), undefined (x - the user typed it), true, true]
        assert_eq!(events.iter().map(|e| e.automatic).collect::<Vec<_>>(), vec![false, false, true, true]);
        // the mistake is still on the record even though the input is gone
        let incorrect = events.iter().filter(|e| e.correct() == Some(false)).count();
        assert_eq!(incorrect, 1);
    }
}
