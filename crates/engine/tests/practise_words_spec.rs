//! Focused tests for `practise-words.ts` (no upstream spec exists).

use engine::config::{Config, Mode};
use engine::events::data::EventRecorder;
use engine::events::types::*;
use engine::practise_words::{Before, CustomTextIndicator, Missed, PractiseInput, PractiseWords};
use engine::words::data::{CustomTextMode, CustomTextSettings};
use engine::words::test_words::{DirectionContext, Words};

/// Test words plus a recorded event log.
struct Fixture {
    words: Words,
    target_words: Vec<String>,
    rec: EventRecorder,
    now: f64,
}

impl Fixture {
    fn new(list: &[&str]) -> Self {
        let mut words = Words::new();
        let mut target_words = Vec::new();
        for (i, s) in list.iter().enumerate() {
            let with = if i + 1 == list.len() { s.to_string() } else { format!("{s} ") };
            words.push(&with, 0, DirectionContext::default());
            target_words.push(with);
        }
        let mut rec = EventRecorder::new();
        rec.reset_test_events();
        Fixture { words, target_words, rec, now: 1000.0 }
    }

    /// Types word `wi` one char per `ms_per_char`, mistyping the chars at
    /// the given indexes (each wrong press is a separate incorrect insert).
    fn type_word(&mut self, wi: usize, ms_per_char: f64, wrong: &[usize]) {
        let text = self.words.get(wi).unwrap().text.clone();
        let mut value = String::new();
        for (ci, ch) in text.chars().enumerate() {
            if wrong.contains(&ci) {
                self.insert(wi, ci, "x", &format!("{value}x"), false, ms_per_char);
                self.rec
                    .log_test_event(
                        self.now,
                        TestEventData::Input(InputEventData {
                            char_index: ci,
                            word_index: wi,
                            input_value: value.clone(),
                            automatic: false,
                            op: InputOp::Delete {
                                input_type: DeleteInputType::DeleteContentBackward,
                                cleared_next_word: false,
                            },
                        }),
                        false,
                    )
                    .unwrap();
            }
            value.push(ch);
            self.insert(wi, ci, &ch.to_string(), &value.clone(), true, ms_per_char);
        }
        self.now += 50.0;
    }

    fn insert(&mut self, wi: usize, ci: usize, data: &str, value: &str, correct: bool, step: f64) {
        self.now += step;
        self.rec
            .log_test_event(
                self.now,
                TestEventData::Input(InputEventData {
                    char_index: ci,
                    word_index: wi,
                    input_value: value.to_string(),
                    automatic: false,
                    op: InputOp::Insert {
                        input_type: InsertInputType::InsertText,
                        data: data.to_string(),
                        correct,
                        is_composition_ending: false,
                        input_stopped: false,
                        commits_word: false,
                        last_word: false,
                    },
                }),
                false,
            )
            .unwrap();
    }

    fn log(&self) -> EventLog {
        self.rec.build_event_log(EventLogContext {
            target_words: self.target_words.clone(),
            mode: Mode::Words,
            mode2: "10".into(),
            custom_text_limit_mode: None,
            custom_text_limit_value: None,
            is_funbox_with_nospace_property_active: None,
            bailed_out: false,
            has_korean: false,
        })
    }
}

fn words_config() -> Config {
    Config { mode: Mode::Words, punctuation: true, numbers: false, ..Config::default() }
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn no_event_log_or_zen_does_nothing() {
    let f = Fixture::new(&["a"]);
    let ct = CustomTextSettings::default();
    let config = words_config();
    let mut pw = PractiseWords::new();
    let out = pw.init(
        Missed::Words,
        false,
        &PractiseInput { event_log: None, config: &config, words: &f.words, custom_text: &ct, performance_now: 0.0 },
    );
    assert!(!out.started);
    assert!(out.notices.is_empty());
    assert!(out.apply.is_none());

    let log = f.log();
    let zen = Config { mode: Mode::Zen, ..Config::default() };
    let out = pw.init(
        Missed::Words,
        false,
        &PractiseInput { event_log: Some(&log), config: &zen, words: &f.words, custom_text: &ct, performance_now: 0.0 },
    );
    assert!(!out.started);
    assert!(out.notices.is_empty());
    assert_eq!(pw.before, Before::default());
}

#[test]
fn missed_words_sorted_by_count_and_repeated() {
    let mut f = Fixture::new(&["the", "quick", "brown", "fox"]);
    f.type_word(0, 100.0, &[1]);
    f.type_word(1, 100.0, &[0, 3]);
    f.type_word(2, 100.0, &[]);
    f.type_word(3, 100.0, &[0, 1, 2]);
    let log = f.log();
    let config = words_config();
    let ct = CustomTextSettings::default();
    let mut pw = PractiseWords::new();
    let out = pw.init(
        Missed::Words,
        false,
        &PractiseInput { event_log: Some(&log), config: &config, words: &f.words, custom_text: &ct, performance_now: 0.0 },
    );
    assert!(out.started);
    assert!(out.notices.is_empty());
    let apply = out.apply.unwrap();
    assert_eq!(apply.mode, Mode::Custom);
    assert!(apply.nosave);
    assert_eq!(apply.custom_text_indicator, CustomTextIndicator { name: "practice".into(), is_long: false });
    assert_eq!(
        apply.custom_text,
        CustomTextSettings {
            text: strings(&["fox", "fox", "fox", "quick", "quick", "the"]),
            mode: CustomTextMode::Shuffle,
            limit_mode: CustomTextLimitMode::Section,
            limit_value: 15,
            pipe_delimiter: true,
        }
    );
    assert_eq!(
        pw.before,
        Before { mode: Some(Mode::Words), punctuation: Some(true), numbers: Some(false), custom_text: None }
    );
}

#[test]
fn missed_words_limited_to_twenty() {
    let list: Vec<String> = (0..25).map(|i| format!("w{}", (b'a' + i as u8) as char)).collect();
    let refs: Vec<&str> = list.iter().map(String::as_str).collect();
    let mut f = Fixture::new(&refs);
    for i in 0..25 {
        f.type_word(i, 100.0, &[0]);
    }
    let log = f.log();
    let config = words_config();
    let ct = CustomTextSettings::default();
    let mut pw = PractiseWords::new();
    let out = pw.init(
        Missed::Words,
        false,
        &PractiseInput { event_log: Some(&log), config: &config, words: &f.words, custom_text: &ct, performance_now: 0.0 },
    );
    let ct = out.apply.unwrap().custom_text;
    // stable sort on equal counts keeps first-missed order
    assert_eq!(ct.text, list[..20].to_vec());
    assert_eq!(ct.limit_value, 100);
}

#[test]
fn nothing_missed_shows_notice() {
    let mut f = Fixture::new(&["a", "b"]);
    f.type_word(0, 100.0, &[]);
    f.type_word(1, 100.0, &[]);
    let log = f.log();
    let config = words_config();
    let ct = CustomTextSettings::default();
    let mut pw = PractiseWords::new();
    for missed in [Missed::Words, Missed::Biwords] {
        let out = pw.init(
            missed,
            false,
            &PractiseInput { event_log: Some(&log), config: &config, words: &f.words, custom_text: &ct, performance_now: 0.0 },
        );
        assert!(!out.started);
        assert_eq!(out.notices, strings(&["You haven't missed any words"]));
    }
    // missed off and not slow: nothing to build
    let out = pw.init(
        Missed::Off,
        false,
        &PractiseInput { event_log: Some(&log), config: &config, words: &f.words, custom_text: &ct, performance_now: 0.0 },
    );
    assert!(!out.started);
    assert_eq!(out.notices, strings(&["Could not start a new custom test"]));
}

#[test]
fn biwords_pair_with_previous_word() {
    let mut f = Fixture::new(&["the", "quick", "brown", "fox"]);
    f.type_word(0, 100.0, &[0]);
    f.type_word(1, 100.0, &[0]);
    f.type_word(2, 100.0, &[]);
    f.type_word(3, 100.0, &[0, 1]);
    let log = f.log();
    let config = words_config();
    let ct = CustomTextSettings::default();
    let mut pw = PractiseWords::new();
    let out = pw.init(
        Missed::Biwords,
        false,
        &PractiseInput { event_log: Some(&log), config: &config, words: &f.words, custom_text: &ct, performance_now: 0.0 },
    );
    let ct = out.apply.unwrap().custom_text;
    assert_eq!(ct.text, strings(&["brown fox", "brown fox", "the", "the quick"]));
    assert_eq!(ct.limit_value, 15);
}

#[test]
fn slow_words_take_slowest_fifth_weighted() {
    let list = ["a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "b0"];
    let mut f = Fixture::new(&list);
    let speeds = [100.0, 400.0, 100.0, 100.0, 300.0, 100.0, 200.0, 100.0, 100.0, 900.0];
    for (i, s) in speeds.iter().enumerate() {
        f.type_word(i, *s, &[]);
    }
    let log = f.log();
    let config = words_config();
    let ct = CustomTextSettings::default();
    let mut pw = PractiseWords::new();
    let out = pw.init(
        Missed::Off,
        true,
        &PractiseInput { event_log: Some(&log), config: &config, words: &f.words, custom_text: &ct, performance_now: f.now },
    );
    assert!(out.started);
    assert!(out.notices.is_empty());
    let ct = out.apply.unwrap().custom_text;
    // 10 words typed → first 9 considered; round(9 * 0.2) = 2 slowest
    // (the last, slowest word is excluded)
    assert_eq!(ct.text, strings(&["a2", "a2", "a5"]));
    assert_eq!(ct.limit_value, 10);
}

#[test]
fn slow_words_too_short() {
    let mut f = Fixture::new(&["a", "b", "c"]);
    for i in 0..3 {
        f.type_word(i, 100.0, &[]);
    }
    let log = f.log();
    let config = words_config();
    let ct = CustomTextSettings::default();
    let mut pw = PractiseWords::new();
    let out = pw.init(
        Missed::Off,
        true,
        &PractiseInput { event_log: Some(&log), config: &config, words: &f.words, custom_text: &ct, performance_now: f.now },
    );
    assert!(!out.started);
    assert_eq!(out.notices, strings(&["Test too short to classify slow words.", "Could not start a new custom test"]));
}

#[test]
fn missed_and_slow_combined_use_limit_ten() {
    let list: Vec<String> = (0..12).map(|i| format!("w{}", (b'a' + i as u8) as char)).collect();
    let refs: Vec<&str> = list.iter().map(String::as_str).collect();
    let mut f = Fixture::new(&refs);
    for i in 0..12 {
        f.type_word(i, 100.0 + i as f64, &[0]);
    }
    let log = f.log();
    let config = words_config();
    let ct = CustomTextSettings::default();
    let mut pw = PractiseWords::new();
    let out = pw.init(
        Missed::Words,
        true,
        &PractiseInput { event_log: Some(&log), config: &config, words: &f.words, custom_text: &ct, performance_now: f.now },
    );
    let ct = out.apply.unwrap().custom_text;
    // 10 missed words (limit 10), then round(11 * 0.2) = 2 slow words:
    // the slowest typed are wk (index 10) and wj (index 9)
    let mut expected = list[..10].to_vec();
    expected.extend(strings(&["wk", "wk", "wj"]));
    assert_eq!(ct.text, expected);
    assert_eq!(ct.limit_value, 60);
}

#[test]
fn before_is_kept_across_repeated_practice_and_reset() {
    let mut f = Fixture::new(&["ab", "cd"]);
    f.type_word(0, 100.0, &[0]);
    f.type_word(1, 100.0, &[]);
    let log = f.log();
    let ct = CustomTextSettings::default();
    let mut pw = PractiseWords::new();
    let config = words_config();
    pw.init(
        Missed::Words,
        false,
        &PractiseInput { event_log: Some(&log), config: &config, words: &f.words, custom_text: &ct, performance_now: 0.0 },
    );

    // now in custom mode (practising); practise again
    let practising = Config { mode: Mode::Custom, punctuation: false, numbers: true, ..Config::default() };
    let current = CustomTextSettings { text: strings(&["ab"]), pipe_delimiter: true, ..CustomTextSettings::default() };
    let out = pw.init(
        Missed::Words,
        false,
        &PractiseInput { event_log: Some(&log), config: &practising, words: &f.words, custom_text: &current, performance_now: 0.0 },
    );
    assert!(out.started);
    assert_eq!(
        pw.before,
        Before { mode: Some(Mode::Words), punctuation: Some(true), numbers: Some(false), custom_text: Some(current) }
    );

    pw.reset_before();
    assert_eq!(pw.before, Before::default());
}
