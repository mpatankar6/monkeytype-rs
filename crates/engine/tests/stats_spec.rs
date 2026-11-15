//! Port of `frontend/__tests__/test/events/stats.spec.ts`.
//!
//! Upstream mocks (Config, test words, custom-text limit, test state) are
//! modelled by [`H`], which builds the `EventLogContext` that upstream's
//! `buildEventLog()` would have assembled from those mocks.

use std::collections::HashMap;

use engine::events::data::EventRecorder;
use engine::events::helpers::{find_input_value_mismatches, get_events_for_word};
use engine::events::stats::{self, testing as stats_testing};
use engine::events::types::*;

// ---------------------------------------------------------------------------
// fixtures
// ---------------------------------------------------------------------------

/// Mirrors the spec's `beforeEach` state + mocked modules.
struct H {
    rec: EventRecorder,
    /// `Config.mode`
    mode: Mode,
    /// `Config.funbox`
    funbox: Vec<String>,
    /// `Config.words`
    words: u32,
    /// `Config.time`
    time: u32,
    /// `CustomText.getLimit()`
    custom_limit_mode: CustomTextLimitMode,
    custom_limit_value: u32,
    /// `TestWords.words` (each entry is `textWithCommit`)
    target_words: Vec<String>,
    /// the spec's `inputPerWord`
    input_per_word: HashMap<usize, String>,
    /// `mockState.activeWordIndex` (not read by the stats functions; kept for fidelity)
    #[allow(dead_code)]
    active_word_index: usize,
}

impl H {
    fn new() -> Self {
        let mut rec = EventRecorder::new();
        rec.reset_test_events();
        rec.reset_pressed_keys();
        H {
            rec,
            mode: Mode::Words,
            funbox: Vec::new(),
            words: 25,
            time: 0,
            custom_limit_mode: CustomTextLimitMode::Word,
            custom_limit_value: 0,
            target_words: Vec::new(),
            input_per_word: HashMap::new(),
            active_word_index: 0,
        }
    }

    /// `logTestEvent(type, ms, data)` with `isResultCalculating() === false`.
    fn log(&mut self, ms: f64, data: TestEventData) {
        self.rec.log_test_event(ms, data, false).unwrap();
    }

    fn mode2(&self) -> String {
        match self.mode {
            Mode::Time => self.time.to_string(),
            Mode::Words => self.words.to_string(),
            Mode::Custom => "custom".into(),
            Mode::Zen => "zen".into(),
            // getCurrentQuote() is mocked to null → `${-1}`
            Mode::Quote => "-1".into(),
        }
    }

    /// `buildEventLog()`
    fn build(&self) -> EventLog {
        let is_custom = self.mode == Mode::Custom;
        let ctx = EventLogContext {
            target_words: self.target_words.clone(),
            mode: self.mode,
            mode2: self.mode2(),
            custom_text_limit_mode: is_custom.then_some(self.custom_limit_mode),
            custom_text_limit_value: is_custom.then_some(self.custom_limit_value),
            is_funbox_with_nospace_property_active: (!self.funbox.is_empty())
                .then(|| self.nospace()),
            bailed_out: false,
            has_korean: false,
        };
        self.rec.build_event_log(ctx)
    }

    fn nospace(&self) -> bool {
        self.funbox.iter().any(|f| f == "nospace")
    }

    /// `pushWords(...)`
    fn push_words(&mut self, words: &[&str]) {
        let nospace = self.nospace();
        for (i, word) in words.iter().enumerate() {
            let is_last = i == words.len() - 1;
            let with_sep = if is_last || nospace || word.ends_with('\n') {
                word.to_string()
            } else {
                format!("{word} ")
            };
            // TestWords.push: textWithCommit === the pushed string
            self.target_words.push(with_sep);
        }
    }

    /// The spec's `input(overrides)` helper.
    fn input(&mut self, o: In) -> TestEventData {
        let word_index = o.word_index.unwrap_or(0);
        let data = o.data.clone().unwrap_or_else(|| "a".into());
        let input_stopped = o.input_stopped.unwrap_or(false);

        let input_value = match &o.input_value {
            Some(v) => v.clone(),
            None => {
                let prev = self.input_per_word.get(&word_index).cloned().unwrap_or_default();
                let v = if input_stopped { prev } else { prev + &data };
                self.input_per_word.insert(word_index, v.clone());
                v
            }
        };

        let op = match o.input_type {
            None | Some("insertText") => InputOp::Insert {
                input_type: InsertInputType::InsertText,
                data,
                correct: o.correct.unwrap_or(true),
                is_composition_ending: false,
                input_stopped,
                commits_word: o.commits_word,
                last_word: false,
            },
            Some("deleteContentBackward") => InputOp::Delete {
                input_type: DeleteInputType::DeleteContentBackward,
                cleared_next_word: false,
            },
            Some("deleteWordBackward") => InputOp::Delete {
                input_type: DeleteInputType::DeleteWordBackward,
                cleared_next_word: false,
            },
            Some(other) => panic!("unsupported inputType {other}"),
        };

        TestEventData::Input(InputEventData {
            char_index: o.char_index.unwrap_or(0),
            word_index,
            input_value,
            automatic: false,
            op,
        })
    }
}

#[derive(Default, Clone)]
struct In {
    char_index: Option<usize>,
    word_index: Option<usize>,
    data: Option<String>,
    correct: Option<bool>,
    input_type: Option<&'static str>,
    input_stopped: Option<bool>,
    commits_word: bool,
    input_value: Option<String>,
}

fn ci(char_index: usize) -> In {
    In { char_index: Some(char_index), ..Default::default() }
}

fn wd(word_index: usize, char_index: usize, data: &str) -> In {
    In {
        word_index: Some(word_index),
        char_index: Some(char_index),
        data: Some(data.into()),
        ..Default::default()
    }
}

/// A raw (non-helper) delete event literal. `inputValue` absent upstream → "".
fn raw_delete(
    word_index: usize,
    char_index: usize,
    ty: DeleteInputType,
    input_value: Option<&str>,
    automatic: bool,
    cleared_next_word: bool,
) -> TestEventData {
    TestEventData::Input(InputEventData {
        char_index,
        word_index,
        input_value: input_value.unwrap_or("").into(),
        automatic,
        op: InputOp::Delete { input_type: ty, cleared_next_word },
    })
}

use DeleteInputType::{DeleteContentBackward as DCB, DeleteWordBackward as DWB};

fn key_down(code: &str) -> TestEventData {
    TestEventData::Keydown(KeydownEventData { code: code.into(), ..Default::default() })
}

fn key_up(code: &str) -> TestEventData {
    TestEventData::Keyup(KeyupEventData { code: code.into(), ..Default::default() })
}

fn kd() -> TestEventData {
    key_down("KeyA")
}

fn ku() -> TestEventData {
    key_up("KeyA")
}

fn t_start(v: f64) -> TestEventData {
    TestEventData::Timer(TimerEventData::Boundary { event: TimerBoundary::Start, timer: v, date: 0.0 })
}

fn t_end(v: f64) -> TestEventData {
    TestEventData::Timer(TimerEventData::Boundary { event: TimerBoundary::End, timer: v, date: 0.0 })
}

fn t_step(v: f64) -> TestEventData {
    TestEventData::Timer(TimerEventData::Step { timer: v, drift: Some(0.0), slow_timer: false, catchup: false })
}

fn t_step_catchup(v: f64) -> TestEventData {
    TestEventData::Timer(TimerEventData::Step { timer: v, drift: None, slow_timer: false, catchup: true })
}

/// `setupBasicTest()`
fn setup_basic_test(h: &mut H) {
    h.log(1000.0, t_start(0.0));
    let e = h.input(In::default());
    h.log(1200.0, e);
    let e = h.input(ci(1));
    h.log(1400.0, e);
    let e = h.input(ci(2));
    h.log(1600.0, e);
    h.log(2000.0, t_step(1.0));
    let e = h.input(ci(3));
    h.log(2200.0, e);
    let e = h.input(ci(4));
    h.log(2400.0, e);
    h.log(3000.0, t_step(2.0));
    let e = h.input(ci(5));
    h.log(3200.0, e);
    h.log(4000.0, t_step(3.0));
    h.log(4000.0, t_end(3.0));
}

/// Log an input built by the `input()` helper.
macro_rules! inp {
    ($h:expr, $ms:expr, $o:expr) => {{
        let e = $h.input($o);
        $h.log($ms as f64, e);
    }};
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

// ---------------------------------------------------------------------------
// getLaggedTimerBoundaries
// ---------------------------------------------------------------------------

mod get_lagged_timer_boundaries {
    use super::*;

    #[test]
    fn returns_step_boundaries_and_end() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2000.0, t_step(1.0));
        h.log(3000.0, t_step(2.0));
        h.log(4000.0, t_step(3.0));
        h.log(4000.0, t_end(3.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), vec![1000.0, 2000.0, 3000.0]);
    }

    #[test]
    fn includes_end_as_boundary_when_end_ms_mod_1000_gte_500ms() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2000.0, t_step(1.0));
        h.log(2500.0, t_end(1.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), vec![1000.0, 1500.0]);
    }

    #[test]
    fn skips_end_when_too_close_to_last_step() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2000.0, t_step(1.0));
        h.log(2400.0, t_end(1.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), vec![1000.0]);
    }

    #[test]
    fn includes_end_boundary_when_end_ms_mod_1000_rounds_to_0_5s() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2000.0, t_step(1.0));
        h.log(2496.0, t_end(1.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), vec![1000.0, 1496.0]);
    }

    #[test]
    fn skips_end_boundary_when_end_ms_mod_1000_rounds_below_0_5s() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2000.0, t_step(1.0));
        h.log(2494.0, t_end(1.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), vec![1000.0]);
    }

    #[test]
    fn skips_end_boundary_for_49_test_even_when_step_fires_slightly_early_drift() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1995.0, t_step(1.0));
        h.log(2490.0, t_end(1.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), vec![995.0]);
    }

    #[test]
    fn includes_end_boundary_for_99_test_even_when_step_fires_late_drift() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2510.0, t_step(1.0));
        h.log(2990.0, t_end(1.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), vec![1510.0, 1990.0]);
    }

    #[test]
    fn excludes_short_trailing_interval_lt_500ms_for_non_round_test_duration() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2000.0, t_step(1.0));
        h.log(2350.0, t_end(1.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), vec![1000.0]);
    }

    #[test]
    fn excludes_short_trailing_interval_lt_500ms_for_sub_one_second_test_duration() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1350.0, t_end(0.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), Vec::<f64>::new());
    }

    #[test]
    fn returns_empty_when_no_timer_events() {
        let mut h = H::new();
        h.log(1000.0, kd());
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), Vec::<f64>::new());
    }

    #[test]
    fn adjusts_end_in_zen_mode_by_removing_trailing_afk() {
        let mut h = H::new();
        h.mode = Mode::Zen;
        h.log(1000.0, t_start(0.0));
        h.log(1500.0, kd());
        h.log(1600.0, ku());
        h.log(2000.0, t_step(1.0));
        h.log(3000.0, t_step(2.0));
        h.log(5000.0, t_end(4.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()), vec![500.0]);
    }

    #[test]
    fn skips_end_boundary_when_end_ms_rounds_up_to_whole_second() {
        let mut h = H::new();
        h.log(0.0, t_start(0.0));
        for i in 1..=20 {
            h.log(i as f64 * 1000.0 - 10.0, t_step(i as f64));
        }
        h.log(19997.0, t_end(20.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()).len(), 20);
    }

    #[test]
    fn skips_end_boundary_in_time_mode_even_when_end_ms_mod_1000_gte_500ms() {
        let mut h = H::new();
        h.mode = Mode::Time;
        h.log(0.0, t_start(0.0));
        for i in 1..=120 {
            h.log(i as f64 * 1000.0 - 8.0, t_step(i as f64));
        }
        h.log(119994.0, t_end(120.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()).len(), 120);
    }

    #[test]
    fn skips_end_boundary_in_custom_time_mode() {
        let mut h = H::new();
        h.mode = Mode::Custom;
        h.custom_limit_mode = CustomTextLimitMode::Time;
        h.log(0.0, t_start(0.0));
        for i in 1..=30 {
            h.log(i as f64 * 1000.0, t_step(i as f64));
        }
        h.log(29994.0, t_end(30.0));
        assert_eq!(stats::get_lagged_timer_boundaries(&h.build()).len(), 30);
    }

    /// describe("invariant: boundaries.length === Math.round(endMs / 1000)")
    mod invariant_boundaries_length_eq_math_round_end_ms_div_1000 {
        use super::*;

        fn check(end_ms: f64) {
            let mut h = H::new();
            h.log(0.0, t_start(0.0));
            let full_seconds = (end_ms / 1000.0).floor() as u32;
            for i in 1..=full_seconds {
                h.log(i as f64 * 1000.0, t_step(i as f64));
            }
            h.log(end_ms, t_end(full_seconds as f64));
            let boundaries = stats::get_lagged_timer_boundaries(&h.build());
            // Math.round(endMs / 1000) — all rows are positive, non-.5 values
            let rounded = (end_ms / 1000.0 + 0.5).floor() as usize;
            assert_eq!(boundaries.len(), rounded);
        }

        #[test]
        fn holds_for_00_exactly_5s() {
            check(5000.0);
        }
        #[test]
        fn holds_for_49_5_49s() {
            check(5490.0);
        }
        #[test]
        fn holds_for_50_5_50s() {
            check(5500.0);
        }
        #[test]
        fn holds_for_99_5_99s() {
            check(5990.0);
        }
        #[test]
        fn holds_for_sub_1s_49() {
            check(490.0);
        }
        #[test]
        fn holds_for_sub_1s_99() {
            check(990.0);
        }
    }
}

// ---------------------------------------------------------------------------
// getTimerBoundaries
// ---------------------------------------------------------------------------

mod get_timer_boundaries {
    use super::*;

    #[test]
    fn returns_empty_when_no_end_event() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2000.0, t_step(1.0));
        assert_eq!(stats::get_timer_boundaries(&h.build()), Vec::<f64>::new());
    }

    #[test]
    fn returns_ideal_grid_boundaries_based_on_end_events_tick_count() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1995.0, t_step(1.0));
        h.log(3050.0, t_step(2.0));
        h.log(3990.0, t_step(3.0));
        h.log(4000.0, t_end(3.0));
        assert_eq!(stats::get_timer_boundaries(&h.build()), vec![1000.0, 2000.0, 3000.0]);
    }

    #[test]
    fn uses_end_events_timer_field_for_tick_count_ignoring_step_count() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2079.0, t_step(1.0));
        h.log(6000.0, t_end(5.0));
        assert_eq!(
            stats::get_timer_boundaries(&h.build()),
            vec![1000.0, 2000.0, 3000.0, 4000.0, 5000.0]
        );
    }

    #[test]
    fn derives_boundaries_from_wall_clock_when_a_suspended_tab_froze_the_timer() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1050.0, kd());
        h.log(1150.0, ku());
        h.log(11000.0, t_end(0.0));
        assert_eq!(
            stats::get_timer_boundaries(&h.build()),
            vec![1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0, 9000.0, 10000.0]
        );
    }

    #[test]
    fn appends_fractional_tail_for_non_timed_test_with_5s_plus_remainder() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(4500.0, t_end(3.0));
        assert_eq!(stats::get_timer_boundaries(&h.build()), vec![1000.0, 2000.0, 3000.0, 3500.0]);
    }

    #[test]
    fn omits_fractional_tail_under_5s_for_non_timed_test() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(4250.0, t_end(3.0));
        assert_eq!(stats::get_timer_boundaries(&h.build()), vec![1000.0, 2000.0, 3000.0]);
    }

    #[test]
    fn omits_fractional_tail_in_time_mode_regardless_of_remainder() {
        let mut h = H::new();
        h.mode = Mode::Time;
        h.log(0.0, t_start(0.0));
        h.log(15500.0, t_end(15.0));
        assert_eq!(stats::get_timer_boundaries(&h.build()).len(), 15);
    }

    #[test]
    fn trims_zen_mode_trailing_afk_and_caps_tick_count() {
        let mut h = H::new();
        h.mode = Mode::Zen;
        h.log(1000.0, t_start(0.0));
        h.log(1500.0, kd());
        h.log(1600.0, ku());
        h.log(5000.0, t_end(4.0));
        assert_eq!(stats::get_timer_boundaries(&h.build()), vec![500.0]);
    }
}

// ---------------------------------------------------------------------------
// getTimerBoundaryLabels
// ---------------------------------------------------------------------------

mod get_timer_boundary_labels {
    use super::*;

    #[test]
    fn returns_empty_when_no_timer_events() {
        let h = H::new();
        assert_eq!(stats::get_timer_boundary_labels(&h.build(), true), Vec::<String>::new());
    }

    #[test]
    fn labels_clean_step_boundaries_by_index() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2000.0, t_step(1.0));
        h.log(3000.0, t_step(2.0));
        h.log(4000.0, t_step(3.0));
        h.log(4000.0, t_end(3.0));
        assert_eq!(stats::get_timer_boundary_labels(&h.build(), true), s(&["1", "2", "3"]));
    }

    #[test]
    fn labels_a_fractional_trailing_end_boundary_with_its_time() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2000.0, t_step(1.0));
        h.log(3000.0, t_step(2.0));
        h.log(4000.0, t_step(3.0));
        h.log(4500.0, t_end(3.0));
        assert_eq!(stats::get_timer_boundary_labels(&h.build(), true), s(&["1", "2", "3", "3.50"]));
    }

    #[test]
    fn tolerates_small_step_drift_within_1_frame() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1995.0, t_step(1.0));
        h.log(2990.0, t_step(2.0));
        h.log(3985.0, t_step(3.0));
        h.log(4000.0, t_end(3.0));
        assert_eq!(stats::get_timer_boundary_labels(&h.build(), true), s(&["1", "2", "3"]));
    }

    #[test]
    fn labels_the_bucket_containing_a_catchup_recovery_with_lag() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(2079.0, t_step(1.0));
        h.log(4101.0, t_step_catchup(2.0));
        h.log(4101.0, t_step(3.0));
        h.log(5050.0, t_step(4.0));
        h.log(5050.0, t_end(4.0));
        assert_eq!(stats::get_timer_boundary_labels(&h.build(), true), s(&["1", "2", "3", "LAG"]));
    }
}

// ---------------------------------------------------------------------------
// getStartToFirstKeypressMs / getLastKeypressToEndMs / getTestDurationMs
// ---------------------------------------------------------------------------

mod get_start_to_first_keypress_ms {
    use super::*;

    #[test]
    fn returns_time_from_start_to_first_keydown() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1150.0, kd());
        assert_eq!(stats::get_start_to_first_keypress_ms(&h.build()), 150.0);
    }

    #[test]
    fn returns_0_if_keydown_comes_before_start() {
        let mut h = H::new();
        h.log(900.0, kd());
        h.log(1000.0, t_start(0.0));
        assert_eq!(stats::get_start_to_first_keypress_ms(&h.build()), 0.0);
    }

    #[test]
    fn returns_0_in_zen_mode() {
        let mut h = H::new();
        h.mode = Mode::Zen;
        h.log(1000.0, t_start(0.0));
        h.log(1150.0, kd());
        assert_eq!(stats::get_start_to_first_keypress_ms(&h.build()), 0.0);
    }

    #[test]
    fn returns_0_if_no_events() {
        let h = H::new();
        assert_eq!(stats::get_start_to_first_keypress_ms(&h.build()), 0.0);
    }
}

mod get_last_keypress_to_end_ms {
    use super::*;

    #[test]
    fn returns_time_from_last_keydown_to_end() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1500.0, kd());
        h.log(1600.0, ku());
        h.log(1800.0, kd());
        h.log(2000.0, t_end(1.0));
        assert_eq!(stats::get_last_keypress_to_end_ms(&h.build()), 200.0);
    }

    #[test]
    fn returns_0_in_zen_mode() {
        let mut h = H::new();
        h.mode = Mode::Zen;
        h.log(1000.0, t_start(0.0));
        h.log(1500.0, kd());
        h.log(2000.0, t_end(1.0));
        assert_eq!(stats::get_last_keypress_to_end_ms(&h.build()), 0.0);
    }
}

mod get_test_duration_ms {
    use super::*;

    #[test]
    fn returns_end_test_ms() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1500.0, kd());
        h.log(4000.0, t_end(3.0));
        assert_eq!(stats::get_test_duration_ms(&h.build()), 3000.0);
    }

    #[test]
    fn returns_0_if_no_end_event() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        assert_eq!(stats::get_test_duration_ms(&h.build()), 0.0);
    }
}

// ---------------------------------------------------------------------------
// getBurstHistory / getErrorCountHistory / getAfkDuration / getIncompleteTestSeconds
// ---------------------------------------------------------------------------

mod get_burst_history {
    use super::*;

    #[test]
    fn converts_keypresses_to_wpm_using_real_interval_duration() {
        let mut h = H::new();
        setup_basic_test(&mut h);
        let raw = stats::get_burst_history(&h.build());
        assert_eq!(raw[0], 36.0);
        assert_eq!(raw[1], 24.0);
        assert_eq!(raw[2], 12.0);
    }

    #[test]
    fn ignores_non_insert_text_events() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1200, In::default());
        h.log(1400.0, raw_delete(0, 1, DCB, None, false, false));
        h.log(2000.0, t_step(1.0));
        h.log(2000.0, t_end(1.0));
        assert_eq!(stats::get_burst_history(&h.build()), vec![12.0]);
    }
}

mod get_error_count_history {
    use super::*;

    #[test]
    fn counts_incorrect_insert_text_events_per_interval() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1200, In { correct: Some(false), ..Default::default() });
        inp!(h, 1400, ci(1));
        h.log(2000.0, t_step(1.0));
        inp!(h, 2200, In { char_index: Some(2), correct: Some(false), ..Default::default() });
        inp!(h, 2400, In { char_index: Some(3), correct: Some(false), ..Default::default() });
        h.log(3000.0, t_step(2.0));
        h.log(3000.0, t_end(2.0));
        assert_eq!(stats::get_error_count_history(&h.build()), vec![1, 2]);
    }

    #[test]
    fn returns_zeros_when_all_correct() {
        let mut h = H::new();
        setup_basic_test(&mut h);
        assert_eq!(stats::get_error_count_history(&h.build()), vec![0, 0, 0]);
    }
}

mod get_afk_duration {
    use super::*;

    #[test]
    fn counts_intervals_with_no_keydown_events() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1200.0, kd());
        h.log(1300.0, ku());
        h.log(2000.0, t_step(1.0));
        h.log(3000.0, t_step(2.0));
        h.log(3200.0, kd());
        h.log(3300.0, ku());
        h.log(4000.0, t_step(3.0));
        h.log(4000.0, t_end(3.0));
        assert_eq!(stats::get_afk_duration(&h.build()), 1);
    }

    #[test]
    fn counts_frozen_tab_seconds_as_afk_when_the_end_events_timer_stalled_at_0() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1050.0, kd());
        inp!(h, 1100, In::default());
        h.log(1150.0, ku());
        h.log(11000.0, t_end(0.0));
        assert_eq!(stats::get_afk_duration(&h.build()), 9);
    }

    #[test]
    fn returns_0_when_all_intervals_have_keydowns() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(1200.0, kd());
        h.log(1300.0, ku());
        h.log(2000.0, t_step(1.0));
        h.log(2200.0, kd());
        h.log(2300.0, ku());
        h.log(3000.0, t_step(2.0));
        h.log(3000.0, t_end(2.0));
        assert_eq!(stats::get_afk_duration(&h.build()), 0);
    }
}

mod get_incomplete_test_seconds {
    use super::*;

    #[test]
    fn excludes_idle_time_only_the_typed_span_counts() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1200, In::default());
        inp!(h, 2200, ci(1));
        inp!(h, 3200, ci(2));
        h.log(61000.0, t_end(60.0));
        assert_eq!(stats::get_incomplete_test_seconds(&h.build()), 3.0);
    }

    #[test]
    fn keeps_the_full_duration_when_typing_is_continuous() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1200, In::default());
        inp!(h, 2200, ci(1));
        inp!(h, 3200, ci(2));
        inp!(h, 4200, ci(3));
        inp!(h, 5200, ci(4));
        h.log(6000.0, t_end(5.0));
        assert_eq!(stats::get_incomplete_test_seconds(&h.build()), 5.0);
    }

    #[test]
    fn returns_0_for_an_unterminated_log_no_timer_end_event() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1200, In::default());
        assert_eq!(stats::get_incomplete_test_seconds(&h.build()), 0.0);
    }

    #[test]
    fn never_goes_negative() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        h.log(4000.0, t_end(3.0));
        assert_eq!(stats::get_incomplete_test_seconds(&h.build()), 0.0);
    }
}

// ---------------------------------------------------------------------------
// getInputHistory
// ---------------------------------------------------------------------------

mod get_input_history {
    use super::*;

    #[test]
    fn treats_abandoned_word_as_empty_when_firefox_ctrl_backspace_ate_the_sentinel() {
        let mut h = H::new();
        h.push_words(&["hello", "leave"]);

        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "h"));
        inp!(h, 1110, wd(0, 1, "e"));
        inp!(h, 1120, wd(0, 2, "l"));
        inp!(h, 1130, wd(0, 3, "l"));
        inp!(h, 1140, wd(0, 4, "o"));
        inp!(h, 1150, In { commits_word: true, ..wd(0, 5, " ") });

        inp!(h, 1200, In { correct: Some(false), ..wd(1, 0, "=") });
        inp!(h, 1210, In { correct: Some(false), ..wd(1, 1, "r") });
        inp!(h, 1220, In { correct: Some(false), ..wd(1, 2, "i") });

        h.log(1300.0, raw_delete(1, 3, DWB, Some("="), false, false));
        h.log(1400.0, raw_delete(0, 0, DWB, Some(""), false, true));

        h.log(5000.0, t_end(4.0));

        let history = stats::get_input_history(&h.build());
        assert_eq!(history[0], "");
        assert_eq!(history[1], "");
    }
}

// ---------------------------------------------------------------------------
// getAccuracy
// ---------------------------------------------------------------------------

mod get_accuracy {
    use super::*;

    #[test]
    fn calculates_correct_incorrect_percentage() {
        let mut h = H::new();
        inp!(h, 1100, In::default());
        inp!(h, 1200, ci(1));
        inp!(h, 1300, In { char_index: Some(2), correct: Some(false), ..Default::default() });
        let acc = stats::get_accuracy(&h.build(), None);
        assert_eq!(acc.correct, 2);
        assert_eq!(acc.incorrect, 1);
        // toBeCloseTo(66.67, 1)
        let p = acc.percentage.expect("percentage");
        assert!((p - 66.67).abs() < 10f64.powi(-1) / 2.0, "{p}");
    }

    #[test]
    fn returns_null_percentage_for_no_events() {
        let h = H::new();
        assert_eq!(stats::get_accuracy(&h.build(), None).percentage, None);
    }

    #[test]
    fn ignores_delete_events() {
        let mut h = H::new();
        inp!(h, 1100, In::default());
        h.log(1200.0, raw_delete(0, 0, DCB, None, false, false));
        let acc = stats::get_accuracy(&h.build(), None);
        assert_eq!(acc.correct, 1);
        assert_eq!(acc.incorrect, 0);
    }

    #[test]
    fn counts_input_stopped_events_in_accuracy() {
        let mut h = H::new();
        inp!(h, 1100, In::default());
        inp!(
            h,
            1200,
            In { char_index: Some(1), correct: Some(false), input_stopped: Some(true), ..Default::default() }
        );
        let acc = stats::get_accuracy(&h.build(), None);
        assert_eq!(acc.correct, 1);
        assert_eq!(acc.incorrect, 1);
        assert_eq!(acc.percentage, Some(50.0));
    }
}

// ---------------------------------------------------------------------------
// getKeypressSpacing
// ---------------------------------------------------------------------------

mod get_keypress_spacing {
    use super::*;

    #[test]
    fn returns_spacing_between_consecutive_keydowns() {
        let mut h = H::new();
        h.log(1000.0, kd());
        h.log(1050.0, ku());
        h.log(1100.0, kd());
        h.log(1150.0, ku());
        h.log(1250.0, kd());
        h.log(1300.0, ku());
        assert_eq!(stats::get_keypress_spacing(&h.build()), vec![100.0, 150.0]);
    }

    #[test]
    fn returns_empty_for_single_keydown() {
        let mut h = H::new();
        h.log(1000.0, kd());
        assert_eq!(stats::get_keypress_spacing(&h.build()), Vec::<f64>::new());
    }

    fn invariant_total(h: &H) -> (f64, f64) {
        let sum_spacing: f64 = stats::get_keypress_spacing(&h.build()).iter().sum();
        let total = stats::get_start_to_first_keypress_ms(&h.build())
            + sum_spacing
            + stats::get_last_keypress_to_end_ms(&h.build());
        (stats::get_test_duration_ms(&h.build()), total)
    }

    #[test]
    fn clamps_a_pre_start_first_keydown_so_the_timing_invariant_holds() {
        let mut h = H::new();
        h.mode = Mode::Time;
        h.log(-16240.0, kd());
        h.log(0.0, t_start(0.0));
        inp!(h, 0, In::default());
        h.log(100.0, ku());
        h.log(500.0, key_down("KeyS"));
        h.log(580.0, key_up("KeyS"));
        h.log(1000.0, t_step(1.0));
        h.log(1000.0, t_end(1.0));

        let (duration, total) = invariant_total(&h);
        assert!((duration - total).abs() < 100.0, "duration={duration} total={total}");
    }

    #[test]
    fn cleanup_data_drops_post_end_keydowns_so_the_timing_invariant_holds() {
        let mut h = H::new();
        h.mode = Mode::Time;
        h.log(0.0, t_start(0.0));
        h.log(500.0, kd());
        h.log(580.0, ku());
        h.log(700.0, kd());
        h.log(780.0, ku());
        h.log(1000.0, t_step(1.0));
        h.log(1000.0, t_end(1.0));
        h.log(1120.0, kd());
        h.log(1170.0, ku());

        h.rec.cleanup_data();

        let (duration, total) = invariant_total(&h);
        assert!((duration - total).abs() < 100.0, "duration={duration} total={total}");
    }
}

// ---------------------------------------------------------------------------
// getMsSinceLastInputEvent / getKeypressOverlap / getKeypressDurations
// ---------------------------------------------------------------------------

mod get_ms_since_last_input_event {
    use super::*;

    #[test]
    fn returns_the_gap_between_the_last_two_inputs() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1000, In::default());
        inp!(h, 1100, ci(1));
        inp!(h, 1350.25, ci(2));
        assert_eq!(stats::get_ms_since_last_input_event(&h.build()), Some(250.25));
    }

    #[test]
    fn returns_null_with_fewer_than_two_inputs() {
        let mut h = H::new();
        inp!(h, 1000, In::default());
        assert_eq!(stats::get_ms_since_last_input_event(&h.build()), None);
    }
}

mod get_keypress_overlap {
    use super::*;

    #[test]
    fn measures_time_when_multiple_keys_are_held() {
        let mut h = H::new();
        h.log(1000.0, key_down("KeyA"));
        h.log(1050.0, key_down("KeyS"));
        h.log(1080.0, key_up("KeyA"));
        h.log(1100.0, key_up("KeyS"));
        assert_eq!(stats::get_keypress_overlap(&h.build()), 30.0);
    }

    #[test]
    fn returns_0_with_no_overlap() {
        let mut h = H::new();
        h.log(1000.0, key_down("KeyA"));
        h.log(1050.0, key_up("KeyA"));
        h.log(1100.0, key_down("KeyS"));
        h.log(1150.0, key_up("KeyS"));
        assert_eq!(stats::get_keypress_overlap(&h.build()), 0.0);
    }
}

mod get_keypress_durations {
    use super::*;

    #[test]
    fn measures_hold_duration_for_each_key() {
        let mut h = H::new();
        h.log(1000.0, key_down("KeyA"));
        h.log(1080.0, key_up("KeyA"));
        h.log(1100.0, key_down("KeyS"));
        h.log(1200.0, key_up("KeyS"));
        assert_eq!(stats::get_keypress_durations(&h.build()), vec![80.0, 100.0]);
    }

    #[test]
    fn returns_0_for_keys_without_keyup() {
        let mut h = H::new();
        h.log(1000.0, kd());
        assert_eq!(stats::get_keypress_durations(&h.build()), vec![0.0]);
    }
}

// ---------------------------------------------------------------------------
// getKeypressesPerSecond
// ---------------------------------------------------------------------------

mod get_keypresses_per_second {
    use super::*;

    #[test]
    fn counts_insert_text_events_per_timer_interval() {
        let mut h = H::new();
        setup_basic_test(&mut h);
        assert_eq!(stats::get_keypresses_per_second(&h.build()), vec![3, 2, 1]);
    }

    #[test]
    fn ignores_delete_events() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1200, In::default());
        h.log(1400.0, raw_delete(0, 1, DCB, None, false, false));
        h.log(2000.0, t_step(1.0));
        h.log(2000.0, t_end(1.0));
        assert_eq!(stats::get_keypresses_per_second(&h.build()), vec![1]);
    }

    #[test]
    fn returns_empty_for_no_timer_events() {
        let mut h = H::new();
        inp!(h, 1200, In::default());
        assert_eq!(stats::get_keypresses_per_second(&h.build()), Vec::<u32>::new());
    }

    #[test]
    fn counts_keypresses_in_last_partial_second_when_gap_rounds_to_0_5s() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1200, In::default());
        h.log(2000.0, t_step(1.0));
        inp!(h, 2200, ci(1));
        inp!(h, 2400, ci(2));
        h.log(2496.0, t_end(1.0));
        assert_eq!(stats::get_keypresses_per_second(&h.build()), vec![1, 2]);
    }
}

// ---------------------------------------------------------------------------
// getTargetWord / getMissedWords
// ---------------------------------------------------------------------------

mod get_target_word {
    use super::*;

    #[test]
    fn returns_word() {
        let mut h = H::new();
        h.push_words(&["hello"]);
        assert_eq!(stats_testing::get_target_word(&h.build(), 0), Some("hello"));
    }

    #[test]
    fn returns_for_out_of_range() {
        let h = H::new();
        assert_eq!(stats_testing::get_target_word(&h.build(), 0), None);
    }
}

mod get_missed_words {
    use super::*;

    #[test]
    fn strips_the_commit_separator_but_keeps_a_trailing_tab() {
        let mut h = H::new();
        h.push_words(&["foo\t", "bar"]);
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, In { correct: Some(false), ..wd(0, 0, "x") });
        assert_eq!(stats::get_missed_words(&h.build()), vec![("foo\t".to_string(), 1)]);
    }

    #[test]
    fn strips_a_trailing_space_separator() {
        let mut h = H::new();
        h.push_words(&["hello", "world"]);
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, In { correct: Some(false), ..wd(0, 0, "x") });
        assert_eq!(stats::get_missed_words(&h.build()), vec![("hello".to_string(), 1)]);
    }
}

// ---------------------------------------------------------------------------
// getChars
// ---------------------------------------------------------------------------

mod get_chars {
    use super::*;

    #[test]
    fn counts_all_correct_for_a_perfectly_typed_word() {
        let mut h = H::new();
        h.push_words(&["hello"]);
        h.active_word_index = 0;
        h.log(1000.0, t_start(0.0));
        for (i, c) in "hello".chars().enumerate() {
            inp!(h, 1100 + i * 50, wd(0, i, &c.to_string()));
        }
        let chars = stats::get_chars(&h.build(), false, None);
        assert_eq!(chars.all_correct, 5);
        assert_eq!(chars.correct_word, 5);
        assert_eq!(chars.incorrect, 0);
        assert_eq!(chars.extra, 0);
        assert_eq!(chars.missed, 0);
    }

    #[test]
    fn counts_incorrect_chars() {
        let mut h = H::new();
        h.push_words(&["ab"]);
        h.active_word_index = 0;
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "a"));
        inp!(h, 1150, In { correct: Some(false), ..wd(0, 1, "x") });
        let chars = stats::get_chars(&h.build(), false, None);
        assert_eq!(chars.all_correct, 1);
        assert_eq!(chars.incorrect, 1);
    }

    #[test]
    fn counts_extra_chars() {
        let mut h = H::new();
        h.push_words(&["ab"]);
        h.active_word_index = 0;
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "a"));
        inp!(h, 1150, wd(0, 1, "b"));
        inp!(h, 1200, wd(0, 2, "c"));
        let chars = stats::get_chars(&h.build(), false, None);
        assert_eq!(chars.extra, 1);
    }

    #[test]
    fn counts_missed_chars_for_completed_non_last_words() {
        let mut h = H::new();
        h.push_words(&["hello", "world"]);
        h.active_word_index = 1;
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "h"));
        inp!(h, 1150, wd(0, 1, "e"));
        inp!(h, 1200, wd(0, 2, "l"));
        inp!(h, 1250, In { commits_word: true, ..wd(0, 3, " ") });
        inp!(h, 1300, wd(1, 0, "w"));
        let chars = stats::get_chars(&h.build(), false, None);
        assert_eq!(chars.missed, 6);
    }

    #[test]
    fn credits_a_word_committed_with_an_ime_full_width_space() {
        let mut h = H::new();
        h.push_words(&["しり", "かこ"]);
        h.active_word_index = 1;
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "し"));
        inp!(h, 1150, wd(0, 1, "り"));
        inp!(h, 1200, In { commits_word: true, ..wd(0, 2, "\u{3000}") });
        inp!(h, 1300, wd(1, 0, "か"));
        let chars = stats::get_chars(&h.build(), false, None);
        assert_eq!(chars.correct_word, 3);
        assert_eq!(chars.incorrect, 0);
        assert_eq!(chars.extra, 0);
    }
}

// ---------------------------------------------------------------------------
// getWpmHistory
// ---------------------------------------------------------------------------

mod get_wpm_history {
    use super::*;

    #[test]
    fn returns_wpm_at_each_timer_boundary() {
        let mut h = H::new();
        h.push_words(&["hello"]);
        h.active_word_index = 0;
        h.log(1000.0, t_start(0.0));
        for (i, c) in "hello".chars().enumerate() {
            inp!(h, 1100 + i * 50, wd(0, i, &c.to_string()));
        }
        h.log(2000.0, t_step(1.0));
        h.log(2000.0, t_end(1.0));
        assert_eq!(stats::get_wpm_history(&h.build()), vec![60.0]);
    }

    #[test]
    fn returns_cumulative_wpm_across_boundaries() {
        let mut h = H::new();
        h.push_words(&["ab", "cd"]);
        h.active_word_index = 1;
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "a"));
        inp!(h, 1200, wd(0, 1, "b"));
        inp!(h, 1300, wd(0, 2, " "));
        h.log(2000.0, t_step(1.0));
        inp!(h, 2100, wd(1, 0, "c"));
        inp!(h, 2200, wd(1, 1, "d"));
        h.log(3000.0, t_step(2.0));
        h.log(3000.0, t_end(2.0));
        let wpm = stats::get_wpm_history(&h.build());
        assert_eq!(wpm.len(), 2);
        assert_eq!(wpm[0], 36.0);
        assert_eq!(wpm[1], 30.0);
    }

    #[test]
    fn counts_non_last_word_as_correct_without_trailing_space_when_nospace_funbox_is_active() {
        let mut h = H::new();
        h.funbox = vec!["nospace".into()];
        h.push_words(&["ab", "cd"]);
        h.active_word_index = 1;
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "a"));
        inp!(h, 1200, wd(0, 1, "b"));
        inp!(h, 1300, wd(1, 0, "c"));
        inp!(h, 1400, wd(1, 1, "d"));
        h.log(2000.0, t_step(1.0));
        h.log(2000.0, t_end(1.0));
        assert_eq!(stats::get_wpm_history(&h.build()), vec![48.0]);
    }

    #[test]
    fn counts_multiline_word_as_correct_when_target_ends_in_newline() {
        let mut h = H::new();
        h.push_words(&["hello\n", "world"]);
        h.active_word_index = 1;
        h.log(1000.0, t_start(0.0));
        for (i, c) in "hello\n".chars().enumerate() {
            inp!(h, 1100 + i * 50, wd(0, i, &c.to_string()));
        }
        for (i, c) in "world".chars().enumerate() {
            inp!(h, 1500 + i * 50, wd(1, i, &c.to_string()));
        }
        h.log(2000.0, t_step(1.0));
        h.log(2000.0, t_end(1.0));
        assert_eq!(stats::get_wpm_history(&h.build()), vec![132.0]);
    }
}

// ---------------------------------------------------------------------------
// inferActiveWordIndex
// ---------------------------------------------------------------------------

mod infer_active_word_index {
    use super::*;

    // Rust's `testing::infer_active_word_index` takes the log and builds
    // `getEventsPerWord(log.events)` itself; upstream passes
    // `getEventsPerWord(getAllTestEvents())`, which is the same thing.

    #[test]
    fn returns_0_when_no_word_has_input() {
        // upstream: new Map() → an empty log yields an empty map
        let h = H::new();
        assert_eq!(stats_testing::infer_active_word_index(&h.build()), 0);
    }

    #[test]
    fn returns_0_when_entries_exist_but_none_have_input() {
        let mut h = H::new();
        inp!(h, 1000, In { input_value: Some(String::new()), ..wd(0, 0, "") });
        assert_eq!(stats_testing::infer_active_word_index(&h.build()), 0);
    }

    #[test]
    fn returns_max_word_index_when_last_word_has_no_committed_space() {
        let mut h = H::new();
        inp!(h, 1000, In { word_index: Some(0), data: Some("h".into()), ..Default::default() });
        inp!(h, 1050, wd(0, 1, "i"));
        inp!(h, 1100, In { commits_word: true, input_value: Some("hi ".into()), ..wd(0, 2, " ") });
        inp!(h, 1200, In { word_index: Some(1), data: Some("y".into()), ..Default::default() });
        inp!(h, 1250, wd(1, 1, "o"));
        assert_eq!(stats_testing::infer_active_word_index(&h.build()), 1);
    }

    #[test]
    fn advances_past_last_word_when_trailing_space_was_committed() {
        let mut h = H::new();
        inp!(h, 1000, In { word_index: Some(0), data: Some("h".into()), ..Default::default() });
        inp!(h, 1050, wd(0, 1, "i"));
        inp!(h, 1100, In { commits_word: true, input_value: Some("hi ".into()), ..wd(0, 2, " ") });
        assert_eq!(stats_testing::infer_active_word_index(&h.build()), 1);
    }

    #[test]
    fn does_not_advance_when_last_event_is_a_non_space_insert() {
        let mut h = H::new();
        inp!(h, 1000, In { word_index: Some(0), data: Some("h".into()), ..Default::default() });
        inp!(h, 1050, wd(0, 1, "i"));
        assert_eq!(stats_testing::infer_active_word_index(&h.build()), 0);
    }

    #[test]
    fn does_not_advance_when_last_event_is_a_backspace() {
        let mut h = H::new();
        inp!(h, 1000, In { word_index: Some(0), data: Some("h".into()), ..Default::default() });
        inp!(h, 1050, wd(0, 1, "i"));
        inp!(
            h,
            1100,
            In { input_type: Some("deleteContentBackward"), input_value: Some("h".into()), ..wd(0, 1, "") }
        );
        assert_eq!(stats_testing::infer_active_word_index(&h.build()), 0);
    }

    #[test]
    fn picks_max_word_index_across_non_contiguous_buckets_post_regression_order() {
        let mut h = H::new();
        inp!(h, 1000, In { word_index: Some(0), data: Some("h".into()), ..Default::default() });
        inp!(h, 1050, In { commits_word: true, input_value: Some("h ".into()), ..wd(0, 1, " ") });
        inp!(h, 1100, In { word_index: Some(1), data: Some("y".into()), ..Default::default() });
        inp!(
            h,
            1200,
            In { input_type: Some("deleteContentBackward"), input_value: Some("h".into()), ..wd(0, 1, "") }
        );
        assert_eq!(stats_testing::infer_active_word_index(&h.build()), 1);
    }
}

// ---------------------------------------------------------------------------
// getCorrectedWords
// ---------------------------------------------------------------------------

mod get_corrected_words {
    use super::*;

    #[test]
    fn returns_input_as_is_when_no_corrections_made() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "t"));
        inp!(h, 1150, wd(0, 1, "e"));
        inp!(h, 1200, wd(0, 2, "s"));
        inp!(h, 1250, wd(0, 3, "t"));
        assert_eq!(stats::get_corrected_words_history(&h.build()), s(&["test"]));
    }

    #[test]
    fn returns_last_deleted_char_per_position_xact_to_fact() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "x"));
        inp!(h, 1150, wd(0, 1, "a"));
        inp!(h, 1200, wd(0, 2, "c"));
        inp!(h, 1250, wd(0, 3, "t"));
        h.log(1300.0, raw_delete(0, 3, DCB, None, false, false));
        h.log(1350.0, raw_delete(0, 2, DCB, None, false, false));
        h.log(1400.0, raw_delete(0, 1, DCB, None, false, false));
        h.log(1450.0, raw_delete(0, 0, DCB, None, false, false));
        inp!(h, 1500, wd(0, 0, "f"));
        inp!(h, 1550, wd(0, 1, "a"));
        inp!(h, 1600, wd(0, 2, "c"));
        inp!(h, 1650, wd(0, 3, "t"));
        assert_eq!(stats::get_corrected_words_history(&h.build()), s(&["xact"]));
    }

    #[test]
    fn returns_last_deleted_char_per_position_across_multiple_corrections_xest_to_west_to_test() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "x"));
        inp!(h, 1150, wd(0, 1, "e"));
        inp!(h, 1200, wd(0, 2, "s"));
        inp!(h, 1250, wd(0, 3, "t"));
        h.log(1300.0, raw_delete(0, 3, DWB, None, false, false));
        inp!(h, 1400, wd(0, 0, "w"));
        inp!(h, 1450, wd(0, 1, "e"));
        inp!(h, 1500, wd(0, 2, "s"));
        inp!(h, 1550, wd(0, 3, "t"));
        h.log(1600.0, raw_delete(0, 3, DWB, None, false, false));
        inp!(h, 1700, wd(0, 0, "t"));
        inp!(h, 1750, wd(0, 1, "e"));
        inp!(h, 1800, wd(0, 2, "s"));
        inp!(h, 1850, wd(0, 3, "t"));
        assert_eq!(stats::get_corrected_words_history(&h.build()), s(&["west"]));
    }

    #[test]
    fn handles_partial_correction_tset_delete_last_2_st() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "t"));
        inp!(h, 1150, wd(0, 1, "s"));
        inp!(h, 1200, wd(0, 2, "e"));
        inp!(h, 1250, wd(0, 3, "t"));
        h.log(1300.0, raw_delete(0, 3, DCB, None, false, false));
        h.log(1350.0, raw_delete(0, 2, DCB, None, false, false));
        inp!(h, 1400, wd(0, 2, "s"));
        inp!(h, 1450, wd(0, 3, "t"));
        assert_eq!(stats::get_corrected_words_history(&h.build()), s(&["tset"]));
    }

    #[test]
    fn handles_multiple_words() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "a"));
        inp!(h, 1150, wd(0, 1, "b"));
        inp!(h, 1200, wd(1, 0, "x"));
        inp!(h, 1250, wd(1, 1, "y"));
        h.log(1300.0, raw_delete(1, 1, DCB, None, false, false));
        h.log(1350.0, raw_delete(1, 1, DCB, None, false, false));
        inp!(h, 1400, wd(1, 0, "z"));
        inp!(h, 1450, wd(1, 1, "w"));
        let result = stats::get_corrected_words_history(&h.build());
        assert_eq!(result[0], "ab");
        assert_eq!(result[1], "xy");
    }

    #[test]
    fn keeps_the_space_that_commits_a_word() {
        let mut h = H::new();
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, wd(0, 0, "t"));
        inp!(h, 1150, wd(0, 1, "e"));
        inp!(h, 1200, wd(0, 2, "s"));
        inp!(h, 1250, wd(0, 3, "t"));
        inp!(h, 1300, In { commits_word: true, ..wd(0, 4, " ") });
        assert_eq!(stats::get_corrected_words_history(&h.build()), s(&["test "]));
    }
}

// ---------------------------------------------------------------------------
// delete on error
// ---------------------------------------------------------------------------

mod delete_on_error {
    use super::*;

    fn input_events_for_word(h: &H, word_index: usize) -> Vec<InputEventData> {
        let all = h.rec.get_all_test_events();
        get_events_for_word(&all, word_index)
            .into_iter()
            .filter_map(|e| e.input().cloned())
            .collect()
    }

    #[test]
    fn letter_mode_deletes_the_incorrect_char_and_the_one_before_it() {
        let mut h = H::new();
        h.push_words(&["hello", "world"]);
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, In { word_index: Some(0), data: Some("h".into()), ..Default::default() });
        inp!(h, 1110, wd(0, 1, "e"));
        inp!(h, 1120, In { correct: Some(false), ..wd(0, 2, "x") });
        h.log(1120.0, raw_delete(0, 3, DCB, Some("he"), true, false));
        h.log(1120.0, raw_delete(0, 2, DCB, Some("h"), true, false));
        h.log(5000.0, t_end(4.0));

        assert_eq!(find_input_value_mismatches(&input_events_for_word(&h, 0)), vec![]);
        assert_eq!(stats::get_input_history(&h.build())[0], "h");
        let acc = stats::get_accuracy(&h.build(), None);
        assert_eq!(acc.correct, 2);
        assert_eq!(acc.incorrect, 1);
        assert_eq!(stats::get_corrected_words_history(&h.build())[0], "hex");
    }

    #[test]
    fn letter_mode_deletes_only_the_incorrect_char_at_the_start_of_a_word() {
        let mut h = H::new();
        h.push_words(&["hello", "world"]);
        h.log(1000.0, t_start(0.0));
        inp!(
            h,
            1100,
            In { word_index: Some(0), data: Some("x".into()), correct: Some(false), ..Default::default() }
        );
        h.log(1100.0, raw_delete(0, 1, DCB, Some(""), true, false));
        h.log(5000.0, t_end(4.0));

        assert_eq!(find_input_value_mismatches(&input_events_for_word(&h, 0)), vec![]);
        assert_eq!(stats::get_input_history(&h.build())[0], "");
    }

    #[test]
    fn word_mode_clears_the_whole_word() {
        let mut h = H::new();
        h.push_words(&["hello", "world"]);
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, In { word_index: Some(0), data: Some("h".into()), ..Default::default() });
        inp!(h, 1110, wd(0, 1, "e"));
        inp!(h, 1120, In { correct: Some(false), ..wd(0, 2, "x") });
        h.log(1120.0, raw_delete(0, 3, DWB, Some(""), true, false));
        h.log(5000.0, t_end(4.0));

        assert_eq!(find_input_value_mismatches(&input_events_for_word(&h, 0)), vec![]);
        assert_eq!(stats::get_input_history(&h.build())[0], "");
        assert_eq!(stats::get_corrected_words_history(&h.build())[0], "hex");
    }

    #[test]
    fn hard_mode_regresses_to_the_previous_word_on_a_first_char_mistake() {
        let mut h = H::new();
        h.push_words(&["hello", "world"]);
        h.log(1000.0, t_start(0.0));
        for (i, c) in "hello".chars().enumerate() {
            inp!(h, 1100 + i * 10, wd(0, i, &c.to_string()));
        }
        inp!(h, 1150, In { commits_word: true, ..wd(0, 5, " ") });

        h.active_word_index = 1;
        inp!(
            h,
            1200,
            In { word_index: Some(1), data: Some("x".into()), correct: Some(false), ..Default::default() }
        );
        h.log(1200.0, raw_delete(1, 1, DCB, Some(""), true, false));
        h.active_word_index = 0;
        h.log(1200.0, raw_delete(0, 5, DCB, Some("hello"), true, false));
        h.log(5000.0, t_end(4.0));

        assert_eq!(find_input_value_mismatches(&input_events_for_word(&h, 0)), vec![]);
        assert_eq!(find_input_value_mismatches(&input_events_for_word(&h, 1)), vec![]);
        let history = stats::get_input_history(&h.build());
        assert_eq!(history[0], "hello");
        assert_eq!(history[1], "");
    }

    #[test]
    fn marks_its_deletions_as_automatic_the_users_own_are_not() {
        let mut h = H::new();
        h.push_words(&["hello", "world"]);
        h.log(1000.0, t_start(0.0));
        inp!(h, 1100, In { word_index: Some(0), data: Some("h".into()), ..Default::default() });
        inp!(h, 1110, In { correct: Some(false), ..wd(0, 1, "x") });
        h.log(1110.0, raw_delete(0, 2, DCB, Some("h"), true, false));
        h.log(1110.0, raw_delete(0, 1, DCB, Some(""), true, false));
        h.log(1300.0, raw_delete(0, 0, DCB, Some(""), false, false));
        h.log(5000.0, t_end(4.0));

        let deletes: Vec<bool> = input_events_for_word(&h, 0)
            .into_iter()
            .filter(|e| matches!(e.op, InputOp::Delete { .. }))
            .map(|e| e.automatic)
            .collect();
        // upstream: [true, true, undefined] — Rust models the optional flag as bool (absent → false)
        assert_eq!(deletes, vec![true, true, false]);
        assert_eq!(stats::get_input_history(&h.build())[0], "");
    }
}
