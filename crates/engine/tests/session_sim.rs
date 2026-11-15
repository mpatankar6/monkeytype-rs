//! End-to-end tests of `TestSession`, driven like a browser would: keydown,
//! beforeinput, the native value change, input, keyup, and timer callbacks.

use engine::{
    config::{Config, ConfidenceMode, Mode, StopOnError},
    events::types::DeleteInputType,
    random::Seeded,
    result::Invalid,
    session::*,
    words::data::LanguageObject,
};

fn language() -> LanguageObject {
    LanguageObject::from_json(
        r#"{"name":"english","noLazyMode":true,"orderedByFrequency":true,
            "words":["the","be","of","and","a","to","in","he","have","it","that","for","they","with","as","not","on","she","at","by"]}"#,
    )
    .unwrap()
}

struct Sim {
    s: TestSession,
    el: StringInput,
    now: f64,
    next_timer: Option<f64>,
}

impl Sim {
    fn new(config: Config) -> Self {
        let mut s = TestSession::new(config, Box::new(Seeded::new(7)));
        let mut el = StringInput::default();
        let out = s.restart_test(RestartOptions::default(), 0.0, &NoUi);
        assert!(matches!(out, RestartOutcome::Proceed { .. }), "{out:?}");
        s.init(&mut language(), &mut el).unwrap();
        Sim { s, el, now: 1000.0, next_timer: None }
    }

    fn words(&self) -> Vec<String> {
        self.s.words.all().iter().map(|w| w.text_with_commit.clone()).collect()
    }

    /// Advance time, firing the timer like `setTimeout` would.
    fn advance(&mut self, ms: f64) {
        let target = self.now + ms;
        while let Some(t) = self.next_timer {
            if t > target {
                break;
            }
            self.now = t;
            self.next_timer = match self.s.on_timer_fire(t) {
                TimerNext::After(d) => Some(t + d),
                TimerNext::Stop => None,
            };
        }
        self.now = target;
    }

    fn after_input(&mut self) {
        if self.s.test_active && self.next_timer.is_none() && !self.s.finish_pending() {
            if let Some(start) = self.s.recorder.live_cache().timer_start_ms() {
                self.next_timer = Some(start + 1000.0);
            }
        }
    }

    fn code_for(ch: char) -> String {
        match ch {
            ' ' => "Space".into(),
            c if c.is_ascii_alphabetic() => format!("Key{}", c.to_ascii_uppercase()),
            _ => "NoCode".into(),
        }
    }

    fn key(&mut self, ch: char) {
        let k = KeyEvent { key: ch.to_string(), code: Self::code_for(ch), ..Default::default() };
        self.s.on_keydown(&k, self.now, self.now, &mut self.el, &NoUi);
        let data = ch.to_string();
        if !self.s.on_before_input(&BeforeInput::InsertText(data.clone()), &self.el, &NoUi) {
            let v = self.el.value();
            self.el.set_value(format!("{v}{data}"));
            self.s.on_input(InputKind::InsertText(data), self.now, &mut self.el, &NoUi);
        }
        self.after_input();
        self.advance(40.0);
        self.s.on_keyup(&k, self.now);
        self.advance(60.0);
    }

    fn type_str(&mut self, text: &str) {
        for ch in text.chars() {
            self.key(ch);
        }
    }

    fn backspace(&mut self) {
        let k = KeyEvent { key: "Backspace".into(), code: "Backspace".into(), ..Default::default() };
        self.s.on_keydown(&k, self.now, self.now, &mut self.el, &NoUi);
        if !self.s.on_before_input(&BeforeInput::DeleteContentBackward, &self.el, &NoUi) {
            let mut v = self.el.value();
            v.pop();
            self.el.set_value(v);
            self.s.on_input(InputKind::Delete(DeleteInputType::DeleteContentBackward), self.now, &mut self.el, &NoUi);
        }
        self.advance(40.0);
        self.s.on_keyup(&k, self.now);
        self.advance(60.0);
    }

    /// Let the test fade out and build the result.
    fn complete(&mut self) -> FinishOutcome {
        assert!(self.s.finish_pending(), "test did not finish");
        self.advance(250.0);
        self.s.finish_complete(1_700_000_000_000.0).expect("pending finish")
    }
}

fn words_config(n: u32) -> Config {
    Config { mode: Mode::Words, words: n, ..Config::default() }
}

#[test]
fn perfect_words_test() {
    let mut sim = Sim::new(words_config(10));
    let words = sim.words();
    assert_eq!(words.len(), 10);
    assert!(!words.last().unwrap().ends_with(' '), "last word keeps no commit space");
    let text: String = words.concat();
    sim.type_str(&text);
    let out = sim.complete();
    let r = &out.result;

    let total_chars = text.chars().count() as u32;
    assert_eq!(r.acc, 100.0);
    assert_eq!(r.char_stats, [total_chars, 0, 0, 0]);
    // wpm = correct chars / 5 / minutes, over the rounded duration
    let expected = engine::js::round_to2(total_chars as f64 / 5.0 / (r.test_duration / 60.0));
    assert_eq!(r.wpm, expected);
    assert_eq!(r.raw_wpm, expected);
    assert_eq!(r.mode2, "10");
    assert_eq!(out.invalid, None, "a perfect 10-word test is valid");
    // each keypress is 100ms apart, starting at the first key
    assert!((r.test_duration - (total_chars as f64 - 1.0) * 0.1).abs() < 0.011, "{}", r.test_duration);
    assert!(r.consistency > 0.0);
}

#[test]
fn space_on_empty_input_is_ignored() {
    let mut sim = Sim::new(words_config(10));
    sim.key(' ');
    assert!(!sim.s.test_active, "a leading space must not start the test");
    assert_eq!(sim.s.active_word_index, 0);
}

#[test]
fn mistakes_count_against_accuracy_and_can_be_fixed() {
    let mut sim = Sim::new(words_config(10));
    let words = sim.words();
    let first = words[0].trim_end().to_string();
    // type a wrong letter, delete it, then the right word
    sim.key('z');
    sim.backspace();
    sim.type_str(&words.concat());
    let out = sim.complete();
    let total = words.concat().chars().count() as f64;
    let expected_acc = engine::js::round_to2(total / (total + 1.0) * 100.0);
    assert_eq!(out.result.acc, expected_acc);
    assert_eq!(out.result.char_stats[1], 0, "the corrected letter is not counted incorrect");
    assert!(!first.is_empty());
}

#[test]
fn cannot_backspace_into_a_correct_word_but_can_into_a_wrong_one() {
    let mut sim = Sim::new(words_config(10));
    let words = sim.words();
    sim.type_str(&words[0]); // correct word + space
    assert_eq!(sim.s.active_word_index, 1);
    sim.backspace();
    assert_eq!(sim.s.active_word_index, 1, "previous word was correct");

    let mut sim = Sim::new(words_config(10));
    let words = sim.words();
    let wrong = format!("{}x ", words[0].trim_end());
    sim.type_str(&wrong);
    assert_eq!(sim.s.active_word_index, 1);
    sim.backspace();
    assert_eq!(sim.s.active_word_index, 0, "previous word was wrong");
    assert_eq!(sim.s.current_input(), wrong.trim_end());
}

#[test]
fn confidence_max_blocks_all_backspace() {
    let mut config = words_config(10);
    config.confidence_mode = ConfidenceMode::Max;
    let mut sim = Sim::new(config);
    sim.key('z');
    sim.backspace();
    assert_eq!(sim.s.current_input(), "z");
}

#[test]
fn stop_on_letter_keeps_wrong_letters_out() {
    let mut config = words_config(10);
    config.stop_on_error = StopOnError::Letter;
    let mut sim = Sim::new(config);
    let first = sim.words()[0].clone();
    sim.key('z');
    assert_eq!(sim.s.current_input(), "", "the wrong letter was not kept");
    sim.type_str(&first);
    assert_eq!(sim.s.active_word_index, 1);
}

#[test]
fn time_mode_ends_on_the_timer() {
    let config = Config { mode: Mode::Time, time: 15, ..Config::default() };
    let mut sim = Sim::new(config);
    let text: String = sim.words().concat();
    let mut chars = text.chars();
    // type steadily for 20 seconds; the timer must end the test at 15
    for _ in 0..200 {
        if sim.s.finish_pending() || !sim.s.test_active && sim.s.test_finished {
            break;
        }
        match chars.next() {
            Some(c) => sim.key(c),
            None => break,
        }
    }
    let effects = sim.s.drain_effects();
    let live = effects.iter().filter(|e| matches!(e, Effect::LiveStats(_))).count();
    assert!(live >= 14, "a live stats update every second, got {live}");
    let out = sim.complete();
    assert_eq!(out.result.test_duration, 15.0);
    assert_eq!(out.result.mode2, "15");
    assert_eq!(out.result.chart_data.wpm.len(), 15);
    assert_eq!(out.invalid, None, "{:?}", out.invalid);
}

#[test]
fn ten_word_test_is_not_too_short_but_an_idle_one_is_afk() {
    // stop typing early in a time test: the last five seconds are idle
    let config = Config { mode: Mode::Time, time: 15, ..Config::default() };
    let mut sim = Sim::new(config);
    sim.type_str("th");
    sim.advance(20_000.0);
    let out = sim.complete();
    assert_eq!(out.invalid, Some(Invalid::Afk));
}

#[test]
fn restart_records_an_incomplete_test() {
    let mut sim = Sim::new(words_config(10));
    sim.type_str("the");
    let out = sim.s.restart_test(RestartOptions::default(), sim.now, &NoUi);
    assert!(matches!(out, RestartOutcome::Proceed { from_result_page: false, .. }));
    assert_eq!(sim.s.history.incomplete_tests.len(), 1);
    assert!(!sim.s.test_active);
}
