//! Focused tests for the pace caret state machine (no upstream spec exists).

use engine::config::{Config, Mode, PaceCaret as PaceCaretMode};
use engine::pace_caret::{PaceCaret, PaceSources, UpdateContext};
use engine::words::test_words::{DirectionContext, Words};

fn words(list: &[&str]) -> Words {
    let mut w = Words::new();
    for (i, s) in list.iter().enumerate() {
        let with = if i + 1 == list.len() { s.to_string() } else { format!("{s} ") };
        w.push(&with, 0, DirectionContext::default());
    }
    w
}

fn config(mode: PaceCaretMode, custom: f64) -> Config {
    Config { pace_caret: mode, pace_caret_custom_speed: custom, ..Config::default() }
}

fn ctx(words: &Words, now: f64) -> UpdateContext<'_> {
    UpdateContext { words, is_test_active: true, is_test_finished: false, blind_mode: false, now }
}

#[test]
fn init_picks_wpm_per_mode() {
    let src = PaceSources { pb_wpm: Some(80.0), tag_pb_wpm: 70.0, average10_wpm: 59.5, daily_best_wpm: 90.49 };
    let mut pc = PaceCaret::new();
    assert_eq!(pc.init(&config(PaceCaretMode::Pb, 0.0), false, &src), Some(80.0));
    assert_eq!(pc.init(&config(PaceCaretMode::TagPb, 0.0), false, &src), Some(70.0));
    assert_eq!(pc.init(&config(PaceCaretMode::Average, 0.0), false, &src), Some(60.0));
    assert_eq!(pc.init(&config(PaceCaretMode::Daily, 0.0), false, &src), Some(90.0));
    assert_eq!(pc.init(&config(PaceCaretMode::Custom, 123.0), false, &src), Some(123.0));

    // no pb → 0 → disabled
    let none = PaceSources { pb_wpm: None, ..src };
    assert_eq!(pc.init(&config(PaceCaretMode::Pb, 0.0), false, &none), None);
    assert!(pc.settings().is_none());
}

#[test]
fn init_last_and_pace_repeat() {
    let src = PaceSources::default();
    let mut pc = PaceCaret::new();
    assert_eq!(pc.init(&config(PaceCaretMode::Last, 0.0), false, &src), None);
    pc.set_last_test_wpm(75.0, false);
    assert_eq!(pc.init(&config(PaceCaretMode::Last, 0.0), false, &src), Some(75.0));
    // off + pace repeat uses last wpm
    assert_eq!(pc.init(&config(PaceCaretMode::Off, 0.0), true, &src), Some(75.0));
    // off without repeat → none
    assert_eq!(pc.init(&config(PaceCaretMode::Off, 0.0), false, &src), None);
    // pb mode does not fall back to last even when repeating
    assert_eq!(pc.init(&config(PaceCaretMode::Pb, 0.0), true, &src), None);
}

#[test]
fn set_last_test_wpm_only_increases_on_repeat() {
    let mut pc = PaceCaret::new();
    pc.set_last_test_wpm(80.0, false);
    pc.set_last_test_wpm(70.0, true);
    assert_eq!(pc.last_test_wpm(), 80.0);
    pc.set_last_test_wpm(90.0, true);
    assert_eq!(pc.last_test_wpm(), 90.0);
    pc.set_last_test_wpm(10.0, false);
    assert_eq!(pc.last_test_wpm(), 10.0);
}

#[test]
fn init_rejects_below_one_and_nan() {
    let mut pc = PaceCaret::new();
    let src = PaceSources::default();
    assert_eq!(pc.init(&config(PaceCaretMode::Custom, 0.5), false, &src), None);
    assert_eq!(pc.init(&config(PaceCaretMode::Custom, f64::NAN), false, &src), None);
    assert_eq!(pc.init(&config(PaceCaretMode::Custom, 1.0), false, &src), Some(1.0));
}

#[test]
fn settings_speeds() {
    let mut pc = PaceCaret::new();
    pc.init(&config(PaceCaretMode::Custom, 60.0), false, &PaceSources::default());
    let s = pc.settings().unwrap();
    assert_eq!(s.cps, 5.0);
    assert_eq!(s.spc, 0.2);
    assert_eq!((s.current_word_index, s.current_letter_index, s.correction), (0, 0, 0));
}

#[test]
fn timing_advances_one_letter_per_step_and_wraps_words() {
    // 60 wpm → 200ms per char
    let w = words(&["ab", "cd"]);
    let mut pc = PaceCaret::new();
    pc.init(&config(PaceCaretMode::Custom, 60.0), false, &PaceSources::default());

    let s = pc.start(true, &ctx(&w, 1000.0)).unwrap();
    assert!(s.show);
    assert!(!s.hide);
    assert_eq!((s.word_index, s.letter_index), (0, 1));
    assert_eq!(s.duration, 200.0);
    assert_eq!(s.timeout_ms, 200.0);
    assert_eq!(s.next_expected_step_end, 400.0);
    assert_eq!(pc.start_timestamp(), 1000.0);

    // fires 10ms late → duration shrinks to keep absolute pace
    let s = pc.on_timeout(s.generation, s.next_expected_step_end, false, &ctx(&w, 1210.0)).unwrap();
    assert!(!s.show);
    assert_eq!((s.word_index, s.letter_index), (0, 2));
    assert_eq!(s.duration, 190.0);
    assert_eq!(s.next_expected_step_end, 600.0);

    // letter index == word length → next word, letter 0
    let s = pc.on_timeout(s.generation, s.next_expected_step_end, false, &ctx(&w, 1400.0)).unwrap();
    assert_eq!((s.word_index, s.letter_index), (1, 0));

    let s = pc.on_timeout(s.generation, s.next_expected_step_end, false, &ctx(&w, 1600.0)).unwrap();
    assert_eq!((s.word_index, s.letter_index), (1, 1));
    // very late: negative duration, timeout clamps to 0
    let s = pc.on_timeout(s.generation, s.next_expected_step_end, false, &ctx(&w, 2200.0)).unwrap();
    assert_eq!((s.word_index, s.letter_index), (1, 2));
    assert_eq!(s.duration, -200.0);
    assert_eq!(s.timeout_ms, 0.0);

    // past the last word: moves to (2, 0) without checking it exists
    let s = pc.on_timeout(s.generation, s.next_expected_step_end, false, &ctx(&w, 2200.0)).unwrap();
    assert!(!s.hide);
    assert_eq!((s.word_index, s.letter_index), (2, 0));
    assert!(pc.settings().is_some());

    // out of words: hidden, settings dropped, goTo still issued with the indices
    let s = pc.on_timeout(s.generation, s.next_expected_step_end, false, &ctx(&w, 2400.0)).unwrap();
    assert!(s.hide);
    assert_eq!((s.word_index, s.letter_index), (2, 0));
    assert!(pc.settings().is_none());
    // the scheduled callback is now stale
    assert_eq!(pc.on_timeout(s.generation, s.next_expected_step_end, false, &ctx(&w, 2200.0)), None);
}

#[test]
fn update_noop_when_inactive_or_finished_or_unset() {
    let w = words(&["ab"]);
    let mut pc = PaceCaret::new();
    assert_eq!(pc.start(true, &ctx(&w, 0.0)), None);
    pc.init(&config(PaceCaretMode::Custom, 60.0), false, &PaceSources::default());
    let mut c = ctx(&w, 0.0);
    c.is_test_active = false;
    assert_eq!(pc.update(200.0, true, &c), None);
    let mut c = ctx(&w, 0.0);
    c.is_test_finished = true;
    assert_eq!(pc.update(200.0, true, &c), None);
}

#[test]
fn reset_invalidates_pending_timeout() {
    let w = words(&["abc"]);
    let mut pc = PaceCaret::new();
    pc.init(&config(PaceCaretMode::Custom, 60.0), false, &PaceSources::default());
    let s = pc.start(true, &ctx(&w, 500.0)).unwrap();
    pc.reset();
    assert_eq!(pc.start_timestamp(), 0.0);
    assert!(pc.settings().is_none());
    pc.init(&config(PaceCaretMode::Custom, 60.0), false, &PaceSources::default());
    assert_eq!(pc.on_timeout(s.generation, s.next_expected_step_end, false, &ctx(&w, 700.0)), None);
}

#[test]
fn handle_space_incorrect_then_correct_moves_caret() {
    // word 0 "abc " (textWithCommit length 4)
    let w = words(&["abc", "de", "fgh"]);
    let mut pc = PaceCaret::new();
    pc.init(&config(PaceCaretMode::Custom, 60.0), false, &PaceSources::default());

    pc.handle_space(false, "abc ", 0, false);
    assert_eq!(pc.settings().unwrap().correction, 4);
    // second incorrect space on the same word is ignored
    pc.handle_space(false, "abc ", 0, false);
    assert_eq!(pc.settings().unwrap().correction, 4);

    // step: letter 0→1, then +4 with wrap at len+1 (=4): 2,3, wrap→(1,0), 1
    let s = pc.start(true, &ctx(&w, 0.0)).unwrap();
    assert_eq!((s.word_index, s.letter_index), (1, 1));
    assert_eq!(pc.settings().unwrap().correction, 0);

    // correct space on word 0 now removes the status and corrects back
    pc.handle_space(true, "abc ", 0, false);
    assert_eq!(pc.settings().unwrap().correction, -4);
    assert!(pc.settings().unwrap().words_status.is_empty());
    // correct again → no change
    pc.handle_space(true, "abc ", 0, false);
    assert_eq!(pc.settings().unwrap().correction, -4);

    // step: (1,1)→(1,2), then -4: 1, 0, -1 → (0,3), 2
    let s = pc.on_timeout(s.generation, s.next_expected_step_end, false, &ctx(&w, 200.0)).unwrap();
    assert_eq!((s.word_index, s.letter_index), (0, 2));
}

#[test]
fn handle_space_ignored_in_blind_mode_and_without_settings() {
    let w = words(&["abc", "de"]);
    let mut pc = PaceCaret::new();
    pc.handle_space(false, "abc ", 0, false);
    assert!(pc.settings().is_none());

    pc.init(&config(PaceCaretMode::Custom, 60.0), false, &PaceSources::default());
    pc.handle_space(false, "abc ", 0, true);
    assert_eq!(pc.settings().unwrap().correction, 0);

    // blind mode also skips applying corrections in incrementLetterIndex
    pc.handle_space(false, "abc ", 0, false);
    let mut c = ctx(&w, 0.0);
    c.blind_mode = true;
    let s = pc.start(true, &c).unwrap();
    assert_eq!((s.word_index, s.letter_index), (0, 1));
    assert_eq!(pc.settings().unwrap().correction, 4);
}

#[test]
fn handle_space_uses_utf16_length() {
    let mut pc = PaceCaret::new();
    pc.init(&config(PaceCaretMode::Custom, 60.0), false, &PaceSources::default());
    pc.handle_space(false, "😀a ", 0, false);
    assert_eq!(pc.settings().unwrap().correction, 4);
}

#[test]
fn negative_correction_past_first_word_runs_out() {
    let w = words(&["ab", "cd"]);
    let mut pc = PaceCaret::new();
    pc.init(&config(PaceCaretMode::Custom, 60.0), false, &PaceSources::default());
    pc.handle_space(false, "ab ", 0, false);
    let s = pc.start(true, &ctx(&w, 0.0)).unwrap();
    assert_eq!((s.word_index, s.letter_index), (1, 1));
    // a longer word than was added: -8
    pc.handle_space(true, "abcdefgh", 0, false);
    // (1,2) then back: 1, 0, -1→(0,2), 1, 0, -1→ word -1 does not exist
    let s = pc.on_timeout(s.generation, s.next_expected_step_end, false, &ctx(&w, 200.0)).unwrap();
    assert!(s.hide);
    // partial mutation kept, as upstream's thrown loop leaves it
    assert_eq!((s.word_index, s.letter_index), (0, -1));
    assert!(pc.settings().is_none());
}

#[test]
fn reset_caret_position_rules() {
    let mut c = config(PaceCaretMode::Off, 0.0);
    assert!(!PaceCaret::reset_caret_position(&c, false));
    assert!(PaceCaret::reset_caret_position(&c, true));
    c.pace_caret = PaceCaretMode::Pb;
    assert!(PaceCaret::reset_caret_position(&c, false));
    c.mode = Mode::Zen;
    assert!(!PaceCaret::reset_caret_position(&c, false));
}
