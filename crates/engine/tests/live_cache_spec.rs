//! Port of upstream `frontend/__tests__/test/events/live-cache.spec.ts`.
//!
//! Upstream mocks: `Config = { mode: "words", funbox: [], words: 25, time: 0 }`,
//! `TestWords.words.get() = []`, `getCurrentQuote() = null`,
//! `isResultCalculating() = false`, `getBailedOut() = false`,
//! `getKoreanStatus() = false`. Those become the explicit arguments below.

use engine::events::{
    data::EventRecorder,
    stats::{get_accuracy, get_ms_since_last_input_event},
    types::*,
};

#[derive(Clone, Copy)]
enum Step {
    Input { ms: f64, correct: bool },
    Delete { ms: f64 },
    Timer { ms: f64, event: TimerBoundary },
}

fn input(ms: f64) -> Step {
    Step::Input { ms, correct: true }
}
fn wrong(ms: f64) -> Step {
    Step::Input { ms, correct: false }
}
fn delete(ms: f64) -> Step {
    Step::Delete { ms }
}
fn start(ms: f64) -> Step {
    Step::Timer { ms, event: TimerBoundary::Start }
}
fn end(ms: f64) -> Step {
    Step::Timer { ms, event: TimerBoundary::End }
}

fn log_step(r: &mut EventRecorder, step: Step) {
    let (ms, data) = match step {
        Step::Timer { ms, event } => {
            (ms, TestEventData::Timer(TimerEventData::Boundary { event, timer: 0.0, date: 0.0 }))
        }
        Step::Delete { ms } => (
            ms,
            TestEventData::Input(InputEventData {
                char_index: 0,
                word_index: 0,
                input_value: String::new(),
                automatic: false,
                op: InputOp::Delete { input_type: DeleteInputType::DeleteContentBackward, cleared_next_word: false },
            }),
        ),
        Step::Input { ms, correct } => (
            ms,
            TestEventData::Input(InputEventData {
                char_index: 0,
                word_index: 0,
                input_value: "a".into(),
                automatic: false,
                op: InputOp::Insert {
                    input_type: InsertInputType::InsertText,
                    data: "a".into(),
                    correct,
                    is_composition_ending: false,
                    input_stopped: false,
                    commits_word: false,
                    last_word: false,
                },
            }),
        ),
    };
    // isResultCalculating() mocked to false
    r.log_test_event(ms, data, false).expect("logTestEvent should not throw");
}

/// `buildEventLog()` context under the spec's mocks (mode "words", words 25,
/// no funbox, no custom text, no test words).
fn context() -> EventLogContext {
    EventLogContext {
        target_words: vec![],
        mode: Mode::Words,
        mode2: "25".into(),
        custom_text_limit_mode: None,
        custom_text_limit_value: None,
        is_funbox_with_nospace_property_active: None,
        bailed_out: false,
        has_korean: false,
    }
}

/// `beforeEach`: `resetTestEvents()`, then log the steps and maybe clean up.
fn setup(steps: &[Step], cleanup: bool) -> EventRecorder {
    let mut r = EventRecorder::new();
    r.reset_test_events();
    for &s in steps {
        log_step(&mut r, s);
    }
    if cleanup {
        r.cleanup_data();
    }
    r
}

fn check_accuracy(steps: &[Step], cleanup: bool) {
    let r = setup(steps, cleanup);
    assert_eq!(r.live_cache().accuracy(), get_accuracy(&r.build_event_log(context()), None).percentage);
}

fn check_ms_since_last_input_event(steps: &[Step], cleanup: bool) {
    let r = setup(steps, cleanup);
    assert_eq!(
        r.live_cache().ms_since_last_input_event(),
        get_ms_since_last_input_event(&r.build_event_log(context()))
    );
}

macro_rules! sequence {
    ($name:ident, cleanup = $cleanup:expr, [$($step:expr),* $(,)?]) => {
        mod $name {
            use super::*;

            fn steps() -> Vec<Step> {
                vec![$($step),*]
            }

            #[test]
            fn accuracy() {
                check_accuracy(&steps(), $cleanup);
            }

            #[test]
            fn ms_since_last_input_event() {
                check_ms_since_last_input_event(&steps(), $cleanup);
            }
        }
    };
}

// describe("live-cache parity with the pure stat functions") > describe.each(sequences)

sequence!(empty, cleanup = false, []);

sequence!(timer_only, cleanup = false, [start(1000.0), end(2000.0)]);

sequence!(single_input, cleanup = false, [start(1000.0), input(1000.0)]);

sequence!(all_correct, cleanup = false, [start(1000.0), input(1000.0), input(1123.45), input(1300.1)]);

sequence!(
    mixed,
    cleanup = false,
    [start(1000.0), input(1000.0), wrong(1150.33), input(1290.07), wrong(1400.5)]
);

sequence!(
    deletes,
    cleanup = false,
    [start(1000.0), wrong(1000.0), delete(1210.25), input(1333.33), delete(1500.0)]
);

sequence!(only_deletes, cleanup = false, [delete(1000.0), delete(1100.5)]);

sequence!(
    inputs_after_the_timer_end_cleaned_up,
    cleanup = true,
    [start(1000.0), input(1000.0), wrong(1250.75), end(2000.0), input(2100.0), wrong(2200.2)]
);
