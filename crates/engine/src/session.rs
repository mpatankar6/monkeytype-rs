//! The typing test itself: port of `frontend/src/ts/input/*` (handlers,
//! helpers, listeners), `test/test-logic.ts` (start, finish, fail, restart,
//! init, addWord), `test/test-timer.ts`, and the test state in `states/test.ts`.
//!
//! Upstream spreads this across module globals, Solid signals and the DOM. Here
//! it is one [`TestSession`]. The browser layer supplies the hidden input
//! element ([`InputElement`]) and layout queries ([`UiHooks`]) and drains the
//! [`Effect`]s the session emits to update the page.

use crate::{
    config::{
        ConfidenceMode, Config, DeleteOnError, Difficulty, KeymapMode, MinAcc, MinBurst, MinWpm, Mode,
        OppositeShiftMode, QuickRestart, RepeatQuotes, StopOnError,
    },
    events::{
        data::EventRecorder,
        stats::{get_chars, get_incomplete_test_seconds, get_word_burst},
        types::*,
    },
    js::{js_len, round_to2, slice_drop_last, utf16},
    numbers::calculate_wpm,
    random::Random,
    result::{build_completed_event, check_validity, CompletedResult, Invalid, ResultContext, ValidityContext},
    strings::{are_characters_visually_equal, is_space, whorf},
    text::remove_language_size,
    words::{
        data::{CustomTextSettings, LanguageObject, QuotesController},
        generator::{
            append_commit_character, ErrorSideEffect, FunboxHooks, GenConfig, GenContext, GenState, NoFunbox,
            WordGenError, WordGenerator,
        },
        test_words::{DirectionContext, Words},
    },
};

// ---------------------------------------------------------------------------
// the hidden input element (input/input-element.ts)
// ---------------------------------------------------------------------------

/// The words input element. Upstream keeps a sentinel space at the start of
/// its value so that a backspace on an empty word still fires an input event.
pub trait InputElement {
    fn value(&self) -> String;
    fn set_value(&mut self, value: String);
}

/// A plain-string input element, for tests and headless use.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StringInput(pub String);

impl InputElement for StringInput {
    fn value(&self) -> String {
        self.0.clone()
    }
    fn set_value(&mut self, value: String) {
        self.0 = value;
    }
}

/// `setInputElementValue`.
fn set_input_value(el: &mut dyn InputElement, value: &str) {
    el.set_value(format!(" {value}"));
}

/// `appendToInputElementValue`.
fn append_input_value(el: &mut dyn InputElement, value: &str) {
    let v = el.value();
    el.set_value(format!("{v}{value}"));
}

/// `getInputElementValue().inputValue`: the value without the sentinel.
fn input_value(el: &dyn InputElement) -> String {
    let v = el.value();
    let mut chars = v.chars();
    chars.next();
    chars.as_str().to_string()
}

/// `replaceInputElementLastValueChar`.
fn replace_last_char(el: &mut dyn InputElement, ch: &str) {
    let v = input_value(el);
    set_input_value(el, &format!("{}{ch}", slice_drop_last(&v)));
}

/// The UTF-16 unit of `s` at `i` as a string (`s[i]` in JS), if it is a whole
/// character.
fn char_at(s: &str, i: usize) -> Option<String> {
    let units = utf16(s);
    let u = *units.get(i)?;
    char::from_u32(u as u32).map(String::from)
}

// ---------------------------------------------------------------------------
// what the page provides and receives
// ---------------------------------------------------------------------------

/// Layout and page queries the input handlers make.
pub trait UiHooks {
    /// `canStartTest()`: on the test page and not navigating away.
    fn can_start_test(&self) -> bool {
        true
    }
    /// `TestUI.isMounted()`.
    fn is_mounted(&self) -> bool {
        true
    }
    /// `wouldActiveWordOverflow(inputValue, data)`.
    fn would_active_word_overflow(&self, _input: &str, _data: &str) -> bool {
        false
    }
    /// `isWordRendered(index)`.
    fn is_word_rendered(&self, _index: usize) -> bool {
        true
    }
}

/// Default hooks: always on the test page, nothing overflows.
pub struct NoUi;
impl UiHooks for NoUi {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordChangeDirection {
    Forward,
    Back,
}

/// Live stats the timer computes each second (`setCurrentLiveStats`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveStats {
    pub wpm: f64,
    pub acc: f64,
    pub raw: f64,
    pub seconds: f64,
}

/// Everything known about a finished test.
#[derive(Debug, Clone, PartialEq)]
pub struct FinishOutcome {
    pub result: CompletedResult,
    pub event_log: EventLog,
    pub invalid: Option<Invalid>,
    pub difficulty_failed: bool,
    pub fail_reason: String,
    pub afk_detected: bool,
    pub too_short: bool,
    pub is_repeated: bool,
    /// The test is not saved (invalid, or signed out).
    pub dont_save: bool,
}

/// Page updates the session asks for, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// `TestUI.onTestStart()`
    TestStarted,
    /// `TestUI.afterTestTextInput(correct, visualInputOverride, goingToNextWord)`
    AfterTextInput { correct: bool, visual_input_override: Option<String>, going_to_next_word: bool },
    /// `TestUI.afterTestDelete()`
    AfterDelete,
    /// `TestUI.afterTestCompositionUpdate()`
    CompositionUpdate,
    /// `TestUI.beforeTestWordChange(direction)`
    BeforeWordChange(WordChangeDirection),
    /// `TestUI.afterTestWordChange(direction, lastBurst)`
    AfterWordChange { direction: WordChangeDirection, last_burst: Option<f64> },
    /// `PaceCaret.handleSpace(correctInsert, currentWord)`: sent from
    /// `goToNextWord` before the word index advances.
    PaceSpace { correct: bool, word: String, active_word_index: usize },
    /// `appendRenderedWord`: a word was added at this index (zen adds an empty one).
    WordAdded(usize),
    /// `setWordInput(index, "", "")`: render this word as untyped.
    ClearWordInput(usize),
    /// `flashKeymapKey(key, correct)` (react keymap)
    FlashKey { key: String, correct: bool },
    /// `highlightKeymapKey(key)` (next keymap)
    HighlightKey(String),
    /// `setCurrentLiveStats(...)`
    LiveStats(LiveStats),
    /// `SoundController.playTimeWarning()`
    TimeWarning,
    /// `setSlowTimer()` / low fps mode
    SlowTimer,
    /// A layoutfluid change: its timer's text or visibility, or a layout switch
    /// (already applied to the session's config).
    Layoutfluid(crate::funbox::effects::LayoutfluidEffect),
    /// `memory.start()`: the countdown stops and the words hide.
    MemoryStart,
    /// `memory.restart()`: seconds to memorise the words.
    MemoryRestart(i64),
    /// Funbox activation changed the config (forced values, `applyConfig`).
    FunboxConfigApplied,
    /// `showNoticeNotification(message)`
    Notice(String),
    /// `showErrorNotification(message)`
    Error(String),
    /// A config change upstream makes as a side effect (`setConfig`, `toggleFunbox`, ...).
    ConfigSideEffect(ErrorSideEffect),
    /// Upstream schedules `emulateInsertText({data: "\t", automatic: true})` on a
    /// timeout (code mode auto-indent). The page should call
    /// [`TestSession::emulate_insert_text`] with this on the next tick.
    ScheduleAutoInsert { data: String, now: f64 },
    /// Upstream dispatches a `compositionend` with this data (composition quick end).
    DispatchCompositionEnd(String),
    /// Finishing began: the test should fade out, then the page calls
    /// [`TestSession::finish_complete`].
    FinishStarted,
    /// The result is ready.
    Finished(Box<FinishOutcome>),
    /// `restartTest()` was requested (e.g. a pulled section failed).
    RestartRequested,
}

/// A key event (`KeyboardEvent` fields the handlers read).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: String,
    pub code: String,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
    pub repeat: bool,
}

/// `InputEvent.inputType` values the words input supports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BeforeInput {
    InsertText(String),
    InsertLineBreak,
    DeleteWordBackward,
    DeleteContentBackward,
    /// `insertCompositionText` / `insertFromComposition`, with `event.isComposing`.
    Composition { is_composing: bool },
    /// Any other input type: always prevented.
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputKind {
    InsertText(String),
    InsertLineBreak,
    Delete(DeleteInputType),
    /// `insertCompositionText` / `insertFromComposition` with `event.data`.
    Composition(Option<String>),
    Unsupported,
}

/// Restart options (`RestartOptions`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RestartOptions {
    pub with_same_wordset: bool,
    pub nosave: bool,
    pub practise_missed: bool,
    pub no_anim: bool,
    pub is_quick_restart: bool,
}

/// What `restartTest` decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestartOutcome {
    /// A guard stopped the restart. `prevent_default` is upstream's
    /// `options.event?.preventDefault()`.
    Blocked { prevent_default: bool },
    /// State is reset; fade out, load the language (and quotes), then call
    /// [`TestSession::init`].
    Proceed { from_result_page: bool, no_anim: bool },
}

/// Why `init` could not produce a test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InitError {
    /// The loaded language does not match `config.language`; load it and retry.
    WrongLanguage,
    /// Word generation failed; retry `init` (upstream recurses up to 3 times).
    Generation(WordGenError),
    /// Gave up after too many attempts (`setTestInitFailed(true)`).
    Failed(Option<String>),
}

/// Timer scheduling instruction for the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimerNext {
    /// Fire [`TestSession::on_timer_fire`] again after this many ms.
    After(f64),
    Stop,
}

/// Stats kept across restarts (`getRestartCount`, incomplete tests).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionHistory {
    pub incomplete_tests: Vec<crate::result::IncompleteTest>,
    pub last_result: Option<CompletedResult>,
    pub last_event_log: Option<EventLog>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct TimerState {
    stopped: bool,
    emitted_ticks: u32,
    slow_timer_count: u32,
    slow_timer_fail_enabled: bool,
}

pub struct TestSession {
    pub config: Config,
    pub custom_text: CustomTextSettings,
    pub quotes: QuotesController,
    pub words: Words,
    pub generator: WordGenerator,
    pub recorder: EventRecorder,
    pub funbox: Box<dyn FunboxHooks>,
    rng: Box<dyn Random>,
    /// One `Math.random()` stream shared with the funboxes.
    shared_rng: crate::funbox::active::SharedRandom,
    /// `test/weak-spot.ts` scores (kept across tests, like upstream's module state).
    pub weak_spot: std::rc::Rc<std::cell::RefCell<crate::weak_spot::WeakSpot>>,
    /// The active tags' ids (`getActiveTags()`), saved with the result.
    pub active_tags: Vec<String>,

    pub active_word_index: usize,

    // states/test.ts
    pub test_active: bool,
    pub test_finished: bool,
    pub test_restarting: bool,
    pub result_calculating: bool,
    pub bailed_out: bool,
    pub is_repeated: bool,
    pub is_pace_repeat: bool,
    pub is_test_invalid: bool,
    pub composing: bool,
    pub composition_data: String,
    pub words_have_tab: bool,
    pub words_have_newline: bool,
    pub words_have_numbers: bool,
    pub korean_status: bool,
    pub joining_script: bool,
    pub slow_timer: bool,
    pub language_rtl: bool,
    pub direction_reversed: bool,
    pub selected_quote_id: i64,
    pub test_init_failed: bool,
    pub fail_reason: String,
    pub is_authenticated: bool,
    /// The signed-in user's `favoriteQuotes` (language → quote ids).
    pub favorite_quotes: Vec<(String, Vec<String>)>,
    pub lb_opt_out: Option<bool>,
    /// Name of a long custom text in use (`getCustomTextIndicator()?.isLong`).
    pub custom_text_is_long: bool,
    pub practise_words_active: bool,

    // input/state.ts
    pub correct_shift_used: bool,
    incorrect_shifts_in_a_row: u32,
    awaiting_next_word: bool,
    last_bailout_attempt: f64,
    last_insert_composition_text_data: String,

    timer: TimerState,
    test_reinit_count: u32,
    last_init_error: Option<String>,
    pending_finish: Option<(f64, bool)>,
    /// `Date.now() - performance.now()`, so timer events can carry wall-clock dates.
    date_offset: f64,

    pub history: SessionHistory,
    effects: Vec<Effect>,
}

impl TestSession {
    pub fn new(config: Config, rng: Box<dyn Random>) -> Self {
        let shared_rng = crate::funbox::active::SharedRandom::new(rng);
        Self {
            rng: Box::new(shared_rng.clone()),
            shared_rng,
            weak_spot: Default::default(),
            active_tags: Vec::new(),
            config,
            custom_text: CustomTextSettings::default(),
            quotes: QuotesController::default(),
            words: Words::new(),
            generator: WordGenerator::new(),
            recorder: EventRecorder::new(),
            funbox: Box::new(NoFunbox),
            active_word_index: 0,
            test_active: false,
            test_finished: false,
            test_restarting: false,
            result_calculating: false,
            bailed_out: false,
            is_repeated: false,
            is_pace_repeat: false,
            is_test_invalid: false,
            composing: false,
            composition_data: String::new(),
            words_have_tab: false,
            words_have_newline: false,
            words_have_numbers: false,
            korean_status: false,
            joining_script: false,
            slow_timer: false,
            language_rtl: false,
            direction_reversed: false,
            selected_quote_id: 1,
            test_init_failed: false,
            fail_reason: String::new(),
            is_authenticated: false,
            favorite_quotes: Vec::new(),
            lb_opt_out: None,
            custom_text_is_long: false,
            practise_words_active: false,
            correct_shift_used: true,
            incorrect_shifts_in_a_row: 0,
            awaiting_next_word: false,
            last_bailout_attempt: -1.0,
            last_insert_composition_text_data: String::new(),
            timer: TimerState { stopped: true, slow_timer_fail_enabled: true, ..Default::default() },
            test_reinit_count: 0,
            last_init_error: None,
            pending_finish: None,
            date_offset: 0.0,
            history: SessionHistory::default(),
            effects: Vec::new(),
        }
    }

    /// Set `Date.now() - performance.now()`. Timer start/end events record
    /// `Date.now()`, which the "inconsistent test duration" check compares
    /// against the performance clock.
    pub fn set_date_offset(&mut self, offset: f64) {
        self.date_offset = offset;
    }

    /// `new Date().getTime()` at performance time `now`.
    fn date_now(&self, now: f64) -> f64 {
        (now + self.date_offset).floor()
    }

    /// Take the page updates queued since the last call.
    pub fn drain_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    fn emit(&mut self, e: Effect) {
        self.effects.push(e);
    }

    fn notice(&mut self, msg: impl Into<String>) {
        self.emit(Effect::Notice(msg.into()));
    }

    // -----------------------------------------------------------------------
    // event log helpers
    // -----------------------------------------------------------------------

    fn log(&mut self, now: f64, data: TestEventData) {
        // timestamps come from performance.now() and are always finite
        let _ = self.recorder.log_test_event(now, data, self.result_calculating);
    }

    /// `getCurrentInput()`.
    pub fn current_input(&self) -> String {
        self.recorder.get_current_input(self.active_word_index)
    }

    /// `getInputForWord(i)`.
    pub fn input_for_word(&self, i: usize) -> String {
        self.recorder.get_input_for_word(i)
    }

    fn current_target(&self) -> String {
        self.words.current(self.active_word_index).map(|w| w.text_with_commit.clone()).unwrap_or_default()
    }

    /// `buildEventLog()`.
    pub fn build_event_log(&self) -> EventLog {
        let quote_id = self.generator.current_quote.as_ref().map(|q| q.id);
        let custom = self.config.mode == Mode::Custom;
        self.recorder.build_event_log(EventLogContext {
            target_words: self.words.all().iter().map(|w| w.text_with_commit.clone()).collect(),
            mode: self.config.mode,
            mode2: self.config.mode2(quote_id),
            custom_text_limit_mode: custom.then_some(self.custom_text.limit_mode),
            custom_text_limit_value: custom.then_some(self.custom_text.limit_value),
            is_funbox_with_nospace_property_active: (!self.config.funbox.is_empty())
                .then(|| self.funbox.has_nospace()),
            bailed_out: self.bailed_out,
            has_korean: self.korean_status,
        })
    }

    // -----------------------------------------------------------------------
    // word generation glue
    // -----------------------------------------------------------------------

    fn gen_config(&self) -> GenConfig {
        GenConfig {
            mode: self.config.mode,
            words: self.config.words,
            time: self.config.time,
            language: self.config.language.clone(),
            punctuation: self.config.punctuation,
            numbers: self.config.numbers,
            lazy_mode: self.config.lazy_mode,
            british_english: self.config.british_english,
            show_all_lines: self.config.show_all_lines,
            quote_length: self.config.quote_length.clone(),
        }
    }

    fn gen_state(&self) -> GenState {
        GenState {
            is_repeated: self.is_repeated,
            selected_quote_id: self.selected_quote_id,
            practise_words_active: self.practise_words_active,
            favorite_quotes: self.is_authenticated.then(|| self.favorite_quotes.clone()),
        }
    }

    fn with_gen<R>(&mut self, f: impl FnOnce(&mut WordGenerator, &mut GenContext<'_>) -> R) -> R {
        let config = self.gen_config();
        let state = self.gen_state();
        let mut ctx = GenContext {
            config: &config,
            custom_text: &mut self.custom_text,
            quotes: &mut self.quotes,
            state: &state,
            funbox: self.funbox.as_mut(),
            rng: self.rng.as_mut(),
        };
        f(&mut self.generator, &mut ctx)
    }

    fn are_all_words_generated(&mut self) -> bool {
        let len = self.words.len();
        self.with_gen(|g, ctx| g.are_all_words_generated(ctx, len))
    }

    fn direction_context(&self) -> DirectionContext {
        DirectionContext { language_rtl: self.language_rtl, reversed: self.direction_reversed }
    }

    // -----------------------------------------------------------------------
    // input/helpers
    // -----------------------------------------------------------------------

    /// `getCommitCharacterType`.
    fn commit_character_type(&self, data: &str, input: &str, target: &str) -> Option<CommitCharacterType> {
        if is_space(data) || data == "\n" {
            return Some(CommitCharacterType::Separator);
        }
        if self.funbox.has_nospace() && js_len(input) + js_len(data) == js_len(target) {
            return Some(CommitCharacterType::Nospace);
        }
        None
    }

    /// `normalizeData`.
    fn normalize_data(&self, data: &str, input: &str, target: &str) -> String {
        if let Some(target_char) = char_at(target, js_len(input)) {
            if are_characters_visually_equal(data, &target_char, Some(&self.config.language)) {
                return target_char;
            }
        }
        if is_space(data) {
            return " ".into();
        }
        data.to_string()
    }

    /// `isCharCorrect`.
    fn is_char_correct(&self, data: &str, input: &str, target: &str, correct_shift_used: Option<bool>) -> bool {
        if self.config.mode == Mode::Zen {
            return true;
        }
        if correct_shift_used == Some(false) {
            return false;
        }
        match char_at(target, js_len(input)) {
            Some(t) => data == t,
            None => false,
        }
    }

    /// `shouldGoToNextWord`.
    fn should_go_to_next_word(
        &self,
        data: &str,
        input: &str,
        target: &str,
        commit: Option<CommitCharacterType>,
    ) -> bool {
        let Some(commit) = commit else { return false };
        let c = &self.config;
        if c.mode == Mode::Zen {
            return true;
        }
        // strict space: a leading separator on empty input must not skip the word
        if input.is_empty()
            && commit == CommitCharacterType::Separator
            && (c.strict_space || c.difficulty != Difficulty::Normal)
        {
            return false;
        }
        let correct = format!("{input}{data}") == target;
        if c.stop_on_error != StopOnError::Off && !correct {
            return false;
        }
        if c.delete_on_error != DeleteOnError::Off && !correct {
            return false;
        }
        true
    }

    /// `checkIfFailedDueToMinBurst`.
    fn failed_due_to_min_burst(&self, input_with_data: &str, current_word: &str, last_burst: Option<f64>) -> bool {
        let c = &self.config;
        let Some(burst) = last_burst else { return false };
        if c.min_burst == MinBurst::Off {
            return false;
        }
        let word_length = if c.mode == Mode::Zen { js_len(input_with_data) } else { js_len(current_word) } as f64;
        let flex = whorf(c.min_burst_custom_speed, word_length);
        (c.min_burst == MinBurst::Fixed && burst < c.min_burst_custom_speed)
            || (c.min_burst == MinBurst::Flex && burst < flex)
    }

    /// `checkIfFailedDueToDifficulty`.
    fn failed_due_to_difficulty(
        &self,
        data: &str,
        input: &str,
        target: &str,
        correct: bool,
        commit: Option<CommitCharacterType>,
    ) -> bool {
        let c = &self.config;
        if c.mode == Mode::Zen {
            return false;
        }
        let expert = c.difficulty == Difficulty::Expert
            && commit.is_some()
            && !(commit == Some(CommitCharacterType::Separator) && input.is_empty())
            && format!("{input}{data}") != target;
        let master = c.difficulty == Difficulty::Master && !correct;
        expert || master
    }

    /// `checkIfFinished`.
    fn should_finish(
        &self,
        going_to_next_word: bool,
        input_with_data: &str,
        current_word: &str,
        all_words_typed: bool,
        all_words_generated: bool,
    ) -> bool {
        let c = &self.config;
        let word_is_correct = input_with_data == current_word;
        // stop/delete on error take the last character back, so quick end must
        // not finish on a character that is about to go away
        let quick_end = c.quick_end
            && js_len(current_word) == js_len(input_with_data)
            && c.stop_on_error == StopOnError::Off
            && c.delete_on_error == DeleteOnError::Off;
        all_words_typed && all_words_generated && (word_is_correct || quick_end || going_to_next_word)
    }

    // -----------------------------------------------------------------------
    // input/handlers/before-insert-text.ts
    // -----------------------------------------------------------------------

    /// `onBeforeInsertText`: returns true to prevent the insertion.
    pub fn on_before_insert_text(&self, data: &str, el: &dyn InputElement, ui: &dyn UiHooks) -> bool {
        let c = &self.config;
        if self.test_restarting || self.awaiting_next_word || self.result_calculating {
            return true;
        }
        // only allow newlines if the test has newlines or in zen mode
        if data == "\n" && !self.words_have_newline && c.mode != Mode::Zen {
            return true;
        }
        // prevent space in nospace funbox
        if is_space(data) && self.funbox.has_nospace() {
            return true;
        }

        let input = input_value(el);
        let word = self.words.current(self.active_word_index);
        let target = word.map(|w| w.text_with_commit.clone()).unwrap_or_default();
        let display = word.map(|w| w.display.clone()).unwrap_or_default();

        let data = self.normalize_data(data, &input, &target);
        let commit = self.commit_character_type(&data, &input, &target);

        // a separator on empty input is ignored unless something needs it
        let delete_on_error_is_hard = c.mode != Mode::Zen && c.delete_on_error.is_hard();
        let allow_first_separator = c.strict_space || c.difficulty != Difficulty::Normal || delete_on_error_is_hard;
        if is_space(&data) && input.is_empty() && !allow_first_separator {
            return true;
        }

        // block input if the word is too long
        let input_limit = if c.mode == Mode::Zen { 30 } else { js_len(&target) + 20 };
        let over_limit = js_len(&input) >= input_limit;
        let going_to_next_word = self.should_go_to_next_word(&data, &input, &target, commit);
        if over_limit && !going_to_next_word {
            return true;
        }

        // keep a too-long word from jumping to the next line
        let input_is_longer_than_or_equal_to_word = js_len(&self.current_input()) >= js_len(&display);
        if !self.slow_timer
            && !data.is_empty()
            && !c.blind_mode
            && !c.hide_extra_letters
            && !c.delete_on_error.is_hard()
            && input_is_longer_than_or_equal_to_word
            && !going_to_next_word
            && c.mode != Mode::Zen
            && ui.would_active_word_overflow(&input, &data)
        {
            return true;
        }
        false
    }

    // -----------------------------------------------------------------------
    // input/handlers/before-delete.ts
    // -----------------------------------------------------------------------

    /// `onBeforeDelete`: returns true to prevent the deletion.
    pub fn on_before_delete(&self, el: &dyn InputElement, ui: &dyn UiHooks) -> bool {
        if !self.test_active || self.test_restarting || self.awaiting_next_word || self.result_calculating {
            return true;
        }
        let input_is_empty = input_value(el).is_empty();
        if input_is_empty {
            // first word: nothing to go back to
            if self.active_word_index == 0 {
                return true;
            }
            // previous word scrolled off
            if !ui.is_word_rendered(self.active_word_index - 1) {
                return true;
            }
        }
        if self.config.freedom_mode {
            return false;
        }
        let previous_word_correct = match self.active_word_index.checked_sub(1) {
            Some(prev) => {
                let target = self.words.get(prev).map(|w| w.text_with_commit.clone());
                Some(self.input_for_word(prev)) == target
            }
            // words.get(-1) is undefined; getInputForWord(-1) is "", so they differ
            None => false,
        };
        match self.config.confidence_mode {
            ConfidenceMode::On if input_is_empty && !previous_word_correct => return true,
            ConfidenceMode::Max => return true,
            _ => {}
        }
        if input_is_empty && previous_word_correct {
            return true;
        }
        false
    }

    // -----------------------------------------------------------------------
    // input/listeners/input.ts
    // -----------------------------------------------------------------------

    /// `onBeforeInput`: returns true to prevent the default.
    pub fn on_before_input(&self, event: &BeforeInput, el: &dyn InputElement, ui: &dyn UiHooks) -> bool {
        match event {
            BeforeInput::InsertText(data) => self.on_before_insert_text(data, el, ui),
            BeforeInput::InsertLineBreak => self.on_before_insert_text("\n", el, ui),
            BeforeInput::DeleteWordBackward | BeforeInput::DeleteContentBackward => self.on_before_delete(el, ui),
            // firefox fires an extra composition event outside composition
            BeforeInput::Composition { is_composing } => !is_composing,
            BeforeInput::Unsupported => true,
        }
    }

    /// `onInput`, after the browser updated the element.
    pub fn on_input(&mut self, kind: InputKind, now: f64, el: &mut dyn InputElement, ui: &dyn UiHooks) {
        if self.result_calculating || self.test_restarting {
            return;
        }
        match kind {
            InputKind::InsertText(data) => self.on_insert_text(&data, now, InsertOptions::default(), el, ui),
            InputKind::InsertLineBreak => self.on_insert_text("\n", now, InsertOptions::default(), el, ui),
            InputKind::Delete(t) => self.on_delete(t, now, el, ui),
            InputKind::Composition(data) => {
                let all_words_typed = self.active_word_index + 1 >= self.words.len();
                let input_plus_composition = format!("{}{}", self.current_input(), self.composition_data);
                let correct = self.words.current(self.active_word_index).map(|w| &w.text_with_commit)
                    == Some(&input_plus_composition);
                // composition quick end
                if self.are_all_words_generated() && all_words_typed && correct {
                    self.emit(Effect::DispatchCompositionEnd(data.clone().unwrap_or_default()));
                }
                let d = data.unwrap_or_default();
                if self.last_insert_composition_text_data != d {
                    self.last_insert_composition_text_data = d;
                    self.emit(Effect::CompositionUpdate);
                }
            }
            InputKind::Unsupported => {}
        }
        self.flush();
    }

    // -----------------------------------------------------------------------
    // input/handlers/insert-text.ts
    // -----------------------------------------------------------------------

    fn log_delete_on_error_event(&mut self, input_type: DeleteInputType, now: f64, char_index: usize, el: &dyn InputElement) {
        let data = TestEventData::Input(InputEventData {
            char_index,
            word_index: self.active_word_index,
            input_value: input_value(el),
            automatic: true,
            op: InputOp::Delete { input_type, cleared_next_word: false },
        });
        self.log(now, data);
    }

    /// `handleDeleteOnError`.
    fn handle_delete_on_error(&mut self, now: f64, el: &mut dyn InputElement, ui: &dyn UiHooks) {
        let d = self.config.delete_on_error;
        let delete_whole_word = matches!(d, DeleteOnError::Word | DeleteOnError::WordHard);
        let go_back_a_word = matches!(d, DeleteOnError::LetterHard | DeleteOnError::WordHard);
        let input_length = js_len(&self.current_input());

        if input_length > 0 {
            if delete_whole_word {
                set_input_value(el, "");
                self.log_delete_on_error_event(DeleteInputType::DeleteWordBackward, now, input_length, el);
            } else {
                replace_last_char(el, "");
                self.log_delete_on_error_event(DeleteInputType::DeleteContentBackward, now, input_length, el);
                // and the one before it, so a mistake costs progress
                if input_length > 1 {
                    replace_last_char(el, "");
                    self.log_delete_on_error_event(DeleteInputType::DeleteContentBackward, now, input_length - 1, el);
                }
            }
        }

        if go_back_a_word && input_length <= 1 && self.active_word_index > 0 && ui.is_word_rendered(self.active_word_index - 1)
        {
            let input_type =
                if delete_whole_word { DeleteInputType::DeleteWordBackward } else { DeleteInputType::DeleteContentBackward };
            self.go_to_previous_word(input_type, el);
            let len = js_len(&input_value(el));
            self.log_delete_on_error_event(input_type, now, len, el);
        }
    }

    /// `emulateInsertText`.
    pub fn emulate_insert_text(&mut self, data: &str, now: f64, automatic: bool, el: &mut dyn InputElement, ui: &dyn UiHooks) {
        self.emulate_insert_text_inner(data, now, InsertOptions { automatic, ..Default::default() }, el, ui);
        self.flush();
    }

    fn emulate_insert_text_inner(
        &mut self,
        data: &str,
        now: f64,
        opts: InsertOptions,
        el: &mut dyn InputElement,
        ui: &dyn UiHooks,
    ) {
        if self.on_before_insert_text(data, el, ui) {
            return;
        }
        append_input_value(el, data);
        self.on_insert_text(data, now, opts, el, ui);
    }

    /// `onInsertText`. The element already contains `data` at the end.
    fn on_insert_text(&mut self, data: &str, now: f64, opts: InsertOptions, el: &mut dyn InputElement, ui: &dyn UiHooks) {
        let element_input = input_value(el);

        // multi-character data (IME, autocorrect): replay it one character at a
        // time. Upstream splits by UTF-16 unit; astral characters stay whole here
        // because a Rust string cannot hold half of a surrogate pair.
        if data.chars().count() > 1 {
            let keep = utf16(&element_input);
            let cut = keep.len().saturating_sub(js_len(data));
            set_input_value(el, &String::from_utf16_lossy(&keep[..cut]));
            let chars: Vec<char> = data.chars().collect();
            for (i, ch) in chars.iter().enumerate() {
                let o = InsertOptions { last_in_multi_index: Some(i == chars.len() - 1), ..opts };
                self.emulate_insert_text_inner(&ch.to_string(), now, o, el, ui);
            }
            return;
        }

        // character overrides ("…" → "...")
        let target_at_input = char_at(&self.current_target(), js_len(&self.current_input()));
        if data == "…" && target_at_input.as_deref() != Some(data) {
            set_input_value(el, &format!("{}...", drop_units(&element_input, js_len(data))));
            self.on_insert_text("...", now, opts, el, ui);
            return;
        }
        // language overrides (dutch "ĳ" → "ij")
        if remove_language_size(&self.config.language) == "dutch" && data == "ĳ" && target_at_input.as_deref() != Some(data) {
            set_input_value(el, &format!("{}ij", drop_units(&element_input, js_len(data))));
            self.on_insert_text("ij", now, opts, el, ui);
            return;
        }

        let test_input = self.current_input();
        let current_word = self.current_target();

        // visually-equal characters become the target character
        let normalized = self.normalize_data(data, &test_input, &current_word);
        if normalized != data {
            replace_last_char(el, &normalized);
        }
        let data = normalized.as_str();

        if !self.test_active {
            self.start_test(now, ui);
        }

        let last_in_multi_or_single = opts.last_in_multi_index != Some(false);
        let word_index = self.active_word_index;
        let correct_shift_used =
            if self.config.opposite_shift_mode == OppositeShiftMode::Off { None } else { Some(self.correct_shift_used) };
        let commit = self.commit_character_type(data, &test_input, &current_word);
        let correct = self.is_char_correct(data, &test_input, &current_word, correct_shift_used);

        // stop on letter / opposite shift remove the char again (but still count it)
        let mut remove_last_char = false;
        let mut visual_input_override = None;
        if self.config.stop_on_error == StopOnError::Letter && !correct {
            if !self.config.blind_mode {
                visual_input_override = Some(format!("{test_input}{data}"));
            }
            remove_last_char = true;
        }
        if correct_shift_used == Some(false) {
            remove_last_char = true;
            visual_input_override = None;
            self.incorrect_shifts_in_a_row += 1;
            if self.incorrect_shifts_in_a_row >= 5 {
                self.notice("Opposite shift mode is on.");
            }
        } else {
            self.incorrect_shifts_in_a_row = 0;
        }

        let going_to_next_word =
            !remove_last_char && self.should_go_to_next_word(data, &test_input, &current_word, commit);

        if self.config.keymap_mode == KeymapMode::React {
            self.emit(Effect::FlashKey { key: data.to_string(), correct });
        }

        if remove_last_char {
            replace_last_char(el, "");
        }

        let input_value_after_event = input_value(el);
        let is_last_word = word_index + 1 == self.words.len();
        self.log(
            now,
            TestEventData::Input(InputEventData {
                char_index: js_len(&test_input),
                word_index,
                input_value: input_value_after_event,
                automatic: opts.automatic,
                op: InputOp::Insert {
                    input_type: InsertInputType::InsertText,
                    data: data.to_string(),
                    correct,
                    is_composition_ending: opts.is_composition_ending,
                    input_stopped: remove_last_char,
                    commits_word: going_to_next_word,
                    last_word: is_last_word,
                },
            }),
        );

        // WeakSpot.updateScore(data, correct): after logging the event
        let ms = self.recorder.live_cache().ms_since_last_input_event();
        self.weak_spot.borrow_mut().update_score(data, correct, ms);

        // delete on error (nothing to delete if the input was stopped)
        if self.config.delete_on_error != DeleteOnError::Off && !correct && !remove_last_char {
            self.handle_delete_on_error(now, el, ui);
        }

        if last_in_multi_or_single {
            self.emit(Effect::AfterTextInput { correct, visual_input_override, going_to_next_word });
        }

        let mut increased_word_index = false;
        let mut last_burst = None;
        if going_to_next_word {
            let correct_insert = self.config.mode == Mode::Zen || format!("{test_input}{data}") == current_word;
            let r = self.go_to_next_word(correct_insert, now, el);
            last_burst = r.1;
            increased_word_index = r.0;
        }

        // code mode: auto insert tabs
        let next_word = self.current_target();
        let next_has_tab = next_word.starts_with('\t');
        let current_char_is_tab = char_at(&next_word, js_len(&self.current_input())).as_deref() == Some("\t");
        if self.config.language.starts_with("code") && correct && next_has_tab && current_char_is_tab {
            self.emit(Effect::ScheduleAutoInsert { data: "\t".into(), now });
        }

        if !self.composing && last_in_multi_or_single {
            let input_with_data = format!("{test_input}{data}");
            if self.failed_due_to_difficulty(data, &test_input, &current_word, correct, commit) {
                self.fail("difficulty", now);
            } else if increased_word_index && self.failed_due_to_min_burst(&input_with_data, &current_word, last_burst) {
                self.fail("min burst", now);
            } else {
                let all_words_typed = word_index + 1 >= self.words.len();
                let all_generated = self.are_all_words_generated();
                if self.should_finish(going_to_next_word, &input_with_data, &current_word, all_words_typed, all_generated) {
                    self.finish(now, false);
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // input/handlers/delete.ts
    // -----------------------------------------------------------------------

    /// `onDelete`, after the browser removed text from the element.
    fn on_delete(&mut self, input_type: DeleteInputType, now: f64, el: &mut dyn InputElement, _ui: &dyn UiHooks) {
        let real_input_value = el.value();
        let input_before_delete = self.current_input();
        let active_before = self.active_word_index;
        let input_after_delete = input_value(el);

        let before_only_tabs = input_before_delete.chars().all(|c| c == '\t');
        let all_tabs_correct = self.words.current(self.active_word_index).map(|w| w.text_with_commit.starts_with(&input_after_delete));

        if self.config.language.starts_with("code")
            && self.config.code_unindent_on_backspace
            && !input_before_delete.is_empty()
            && before_only_tabs
            && all_tabs_correct == Some(true)
        {
            self.log(
                now,
                TestEventData::Input(InputEventData {
                    char_index: js_len(&input_before_delete),
                    word_index: active_before,
                    input_value: String::new(),
                    automatic: false,
                    op: InputOp::Delete { input_type: DeleteInputType::DeleteWordBackward, cleared_next_word: false },
                }),
            );
            set_input_value(el, "");
            self.go_to_previous_word(input_type, el);
            let post = input_value(el);
            self.log(
                now,
                TestEventData::Input(InputEventData {
                    char_index: js_len(&post),
                    word_index: self.active_word_index,
                    input_value: post,
                    automatic: false,
                    op: InputOp::Delete { input_type: DeleteInputType::DeleteContentBackward, cleared_next_word: false },
                }),
            );
            self.emit(Effect::AfterDelete);
            return;
        }

        if real_input_value.is_empty() {
            // the sentinel was deleted: go back a word
            self.go_to_previous_word(input_type, el);
            // the word we left is untyped now (last write wins, so after navigation)
            self.emit(Effect::ClearWordInput(active_before));
            let post = input_value(el);
            self.log(
                now,
                TestEventData::Input(InputEventData {
                    char_index: js_len(&post),
                    word_index: self.active_word_index,
                    input_value: post,
                    automatic: false,
                    op: InputOp::Delete { input_type, cleared_next_word: !input_before_delete.is_empty() },
                }),
            );
        } else {
            self.log(
                now,
                TestEventData::Input(InputEventData {
                    char_index: js_len(&input_before_delete),
                    word_index: active_before,
                    input_value: input_after_delete,
                    automatic: false,
                    op: InputOp::Delete { input_type, cleared_next_word: false },
                }),
            );
        }
        self.emit(Effect::AfterDelete);
    }

    // -----------------------------------------------------------------------
    // input/helpers/word-navigation.ts
    // -----------------------------------------------------------------------

    /// `goToNextWord`: returns `(increasedWordIndex, lastBurst)`.
    fn go_to_next_word(&mut self, correct_insert: bool, now: f64, el: &mut dyn InputElement) -> (bool, Option<f64>) {
        self.emit(Effect::BeforeWordChange(WordChangeDirection::Forward));

        // handleSpace of the active funboxes (layoutfluid)
        if self.config.funbox.iter().any(|f| f == "layoutfluid") {
            let effects = crate::funbox::effects::layoutfluid_handle_space(
                self.config.mode == Mode::Time,
                &self.config.custom_layoutfluid,
                self.words.len(),
                self.active_word_index,
            );
            self.apply_layoutfluid(effects);
        }

        let mut last_burst = None;
        if self.config.min_burst != MinBurst::Off || self.config.live_burst_style != crate::config::LiveStyle::Off {
            last_burst = Some(get_word_burst(&self.build_event_log(), self.active_word_index, now));
        }

        let word = self.current_target();
        let active_word_index = self.active_word_index;
        self.emit(Effect::PaceSpace { correct: correct_insert, word, active_word_index });

        // upstream awaits addWord only on the last word; otherwise it runs in the
        // background. Running it synchronously gives the same words because the
        // finish check only reads the word list once every word is generated.
        let last_word = self.active_word_index + 1 >= self.words.len();
        if last_word {
            self.awaiting_next_word = true;
            self.add_word(now);
            self.awaiting_next_word = false;
        } else {
            self.add_word(now);
        }

        let mut increased = false;
        if self.active_word_index + 1 < self.words.len() || self.config.mode == Mode::Zen {
            increased = true;
            self.active_word_index += 1;
        }

        set_input_value(el, "");
        self.emit(Effect::AfterWordChange { direction: WordChangeDirection::Forward, last_burst });
        (increased, last_burst)
    }

    /// `goToPreviousWord`.
    fn go_to_previous_word(&mut self, input_type: DeleteInputType, el: &mut dyn InputElement) {
        if self.active_word_index == 0 {
            set_input_value(el, "");
            return;
        }
        self.emit(Effect::BeforeWordChange(WordChangeDirection::Back));
        self.active_word_index -= 1;
        let nospace = self.funbox.has_nospace();
        match input_type {
            DeleteInputType::DeleteWordBackward => set_input_value(el, ""),
            DeleteInputType::DeleteContentBackward => {
                let word = self.input_for_word(self.active_word_index);
                if nospace || word.ends_with('\n') || word.ends_with(' ') {
                    set_input_value(el, slice_drop_last(&word));
                } else {
                    set_input_value(el, &word);
                }
            }
        }
        self.emit(Effect::AfterWordChange { direction: WordChangeDirection::Back, last_burst: None });
    }

    // -----------------------------------------------------------------------
    // input/listeners/composition.ts
    // -----------------------------------------------------------------------

    pub fn on_composition_start(&mut self, now: f64, ui: &dyn UiHooks) {
        if self.test_restarting || self.result_calculating {
            return;
        }
        self.composing = true;
        self.composition_data.clear();
        self.last_insert_composition_text_data.clear();
        if !self.test_active {
            self.start_test(now, ui);
        }
        let wi = self.active_word_index;
        self.log(now, TestEventData::Composition(CompositionTestEventData::Start { word_index: wi }));
        self.flush();
    }

    pub fn on_composition_update(&mut self, data: &str, now: f64) {
        if self.test_restarting || self.result_calculating {
            return;
        }
        self.composition_data = data.to_string();
        let wi = self.active_word_index;
        self.log(
            now,
            TestEventData::Composition(CompositionTestEventData::Data {
                event: CompositionPhase::Update,
                data: data.to_string(),
                word_index: wi,
            }),
        );
    }

    pub fn on_composition_end(&mut self, data: &str, now: f64, el: &mut dyn InputElement, ui: &dyn UiHooks) {
        if self.test_restarting || self.result_calculating {
            return;
        }
        self.composing = false;
        self.composition_data.clear();
        self.last_insert_composition_text_data.clear();
        if !data.is_empty() {
            self.on_insert_text(data, now, InsertOptions { is_composition_ending: true, ..Default::default() }, el, ui);
        }
        let wi = self.active_word_index;
        self.log(
            now,
            TestEventData::Composition(CompositionTestEventData::Data {
                event: CompositionPhase::End,
                data: data.to_string(),
                word_index: wi,
            }),
        );
        self.flush();
    }

    // -----------------------------------------------------------------------
    // input/handlers/keydown.ts, keyup.ts
    // -----------------------------------------------------------------------

    /// `onKeydown`. `date_now` is `Date.now()` (bail-out double tap).
    /// Returns true to prevent the default.
    pub fn on_keydown(
        &mut self,
        e: &KeyEvent,
        now: f64,
        date_now: f64,
        el: &mut dyn InputElement,
        ui: &dyn UiHooks,
    ) -> bool {
        if e.repeat {
            return false;
        }
        let code = crate::events::helpers::get_test_event_code(&e.code, &e.key, &self.config.funbox);
        self.log(
            now,
            TestEventData::Keydown(KeydownEventData { code, ctrl: e.ctrl, shift: e.shift, alt: e.alt, meta: e.meta }),
        );

        let arrows_active = self.config.funbox.iter().any(|f| f == "arrows");
        if matches!(e.key.as_str(), "Home" | "End" | "PageUp" | "PageDown") || (e.key.starts_with("Arrow") && !arrows_active)
        {
            return true;
        }

        let mut prevent = false;
        if e.key == "Tab" {
            if self.words_have_tab && !e.shift {
                self.emulate_insert_text_inner("\t", now, InsertOptions::default(), el, ui);
                prevent = true;
            }
        } else if e.key == "Enter" && e.shift {
            prevent = self.handle_shift_enter(now, date_now);
        }
        self.flush();
        prevent
    }

    /// `handleEnter` with shift held. Returns true to prevent the default.
    fn handle_shift_enter(&mut self, now: f64, date_now: f64) -> bool {
        if self.config.mode == Mode::Zen {
            self.finish(now, false);
            return false;
        }
        if !self.can_quick_restart() {
            let delay = date_now - self.last_bailout_attempt;
            if self.last_bailout_attempt == -1.0 || delay > 200.0 {
                self.last_bailout_attempt = date_now;
                if delay >= 5000.0 {
                    self.notice("Please double tap shift+enter to confirm bail out");
                }
                return true;
            }
            self.bailed_out = true;
            self.finish(now, false);
        }
        false
    }

    /// `onKeyup`. Returns true to prevent the default.
    pub fn on_keyup(&mut self, e: &KeyEvent, now: f64) -> bool {
        let code = crate::events::helpers::get_test_event_code(&e.code, &e.key, &self.config.funbox);
        self.log(
            now,
            TestEventData::Keyup(KeyupEventData {
                code,
                ctrl: e.ctrl,
                shift: e.shift,
                alt: e.alt,
                meta: e.meta,
                estimated: false,
            }),
        );
        let arrows_active = self.config.funbox.iter().any(|f| f == "arrows");
        matches!(e.key.as_str(), "Home" | "End" | "PageUp" | "PageDown") || (e.key.starts_with("Arrow") && !arrows_active)
    }

    /// `canQuickRestart(...)`.
    pub fn can_quick_restart(&self) -> bool {
        let c = &self.config;
        let ct = &self.custom_text;
        let words_long = c.mode == Mode::Words && (c.words >= 1000 || c.words == 0);
        let time_long = c.mode == Mode::Time && (c.time >= 900 || c.time == 0);
        let custom_long = c.mode == Mode::Custom && self.custom_text_is_long;
        let custom_words_long = c.mode == Mode::Custom
            && matches!(ct.limit_mode, CustomTextLimitMode::Word | CustomTextLimitMode::Section)
            && (ct.limit_value >= 1000 || ct.limit_value == 0);
        let custom_time_long = c.mode == Mode::Custom
            && ct.limit_mode == CustomTextLimitMode::Time
            && (ct.limit_value >= 900 || ct.limit_value == 0);
        !(words_long || time_long || custom_long || custom_words_long || custom_time_long)
    }

    // -----------------------------------------------------------------------
    // test-logic.ts: start / addWord / finish / fail
    // -----------------------------------------------------------------------

    /// `startTest`.
    pub fn start_test(&mut self, now: f64, ui: &dyn UiHooks) -> bool {
        if !ui.can_start_test() {
            return false;
        }
        self.test_active = true;
        self.timer_clear(false, now);
        // TestTimer.start
        self.slow_timer = false;
        self.timer.slow_timer_count = 0;
        self.timer.emitted_ticks = 0;
        self.timer.stopped = false;
        self.log(
            now,
            TestEventData::Timer(TimerEventData::Boundary { event: TimerBoundary::Start, timer: 0.0, date: self.date_now(now) }),
        );
        self.emit(Effect::TestStarted);
        if self.config.funbox.iter().any(|f| f == "memory") {
            self.emit(Effect::MemoryStart);
        }
        true
    }

    /// `addWord`.
    fn add_word(&mut self, now: f64) {
        if self.config.mode == Mode::Zen {
            // appendRenderedWord({ display: "" })
            self.emit(Effect::WordAdded(self.words.len()));
            return;
        }
        let mut bound: i64 = 100;
        if let Some(p) = self.funbox.to_push() {
            if let Some(n) = p.split(':').nth(1).and_then(|v| v.trim().parse::<i64>().ok()) {
                bound = n - 1;
            }
        }
        if self.words.len() as i64 - (self.active_word_index as i64 + 1) > bound {
            return;
        }
        if self.are_all_words_generated() {
            return;
        }

        if self.funbox.has_pull_section() && (self.words.len() as i64 - (self.active_word_index as i64)) < 20 {
            let language = self.config.language.clone();
            match self.funbox.pull_section(&language) {
                None => {
                    self.emit(Effect::Error("Error while getting section. Please try again later".into()));
                    let name = self.funbox.pull_section_funbox_name().unwrap_or_default();
                    self.emit(Effect::ConfigSideEffect(ErrorSideEffect::ToggleFunbox(name)));
                    self.emit(Effect::RestartRequested);
                    return;
                }
                Some(section) => {
                    let nospace = self.funbox.has_nospace();
                    let dir = self.direction_context();
                    let mut word_count = 0;
                    for (i, w) in section.iter().enumerate() {
                        if word_count >= self.config.words && self.config.mode == Mode::Words {
                            break;
                        }
                        word_count += 1;
                        self.words.push(&append_commit_character(w, nospace), i, dir);
                        self.emit(Effect::WordAdded(self.words.len() - 1));
                    }
                }
            }
        }

        let len = self.words.len();
        let prev1 = self.words.get(len.wrapping_sub(1)).map(|w| w.text.clone()).unwrap_or_default();
        let prev2 = if len >= 2 { self.words.get(len - 2).map(|w| w.text.clone()) } else { None };
        let next = self.with_gen(|g, ctx| g.get_next_word(ctx, len, bound, Some(&prev1), prev2.as_deref()));
        match next {
            Ok(r) => {
                let dir = self.direction_context();
                self.words.push(&r.word, r.section_index, dir);
                self.emit(Effect::WordAdded(self.words.len() - 1));
            }
            Err(_) => {
                self.fail("word generation error", now);
                self.emit(Effect::Error("Error while getting next word. Please try again later".into()));
            }
        }
        if self.are_all_words_generated() {
            self.words.remove_commit_character_from_last_word();
        }
    }

    /// `fail(reason)`.
    pub fn fail(&mut self, reason: &str, now: f64) {
        self.fail_reason = reason.to_string();
        self.finish(now, true);
    }

    /// The synchronous start of `finish()`: stop the timer and log its end.
    /// The rest runs in [`Self::finish_complete`] once the test has faded out.
    pub fn finish(&mut self, now: f64, difficulty_failed: bool) {
        if !self.test_active || self.pending_finish.is_some() {
            return;
        }
        self.result_calculating = true;
        self.timer_clear(true, now);
        self.pending_finish = Some((now, difficulty_failed));
        self.emit(Effect::FinishStarted);
    }

    /// Whether a finish is waiting for [`Self::finish_complete`].
    pub fn finish_pending(&self) -> bool {
        self.pending_finish.is_some()
    }

    /// The rest of `finish()`: build and check the result. `date_now` is
    /// `Date.now()` for the result timestamp.
    pub fn finish_complete(&mut self, date_now: f64) -> Option<FinishOutcome> {
        let (_now, difficulty_failed) = self.pending_finish.take()?;

        self.recorder.force_release_all_keys(self.result_calculating);
        self.test_finished = true;
        self.test_active = false;
        self.recorder.cleanup_data();

        let event_log = self.build_event_log();
        let language = if self.config.mode == Mode::Quote {
            remove_language_size(&self.config.language)
        } else {
            self.config.language.clone()
        };
        let incomplete_seconds: f64 = self.history.incomplete_tests.iter().map(|t| t.seconds).sum();
        let ctx = ResultContext {
            language,
            custom_text: (self.config.mode == Mode::Custom).then(|| crate::result::CompletedEventCustomText {
                text_len: self.custom_text.text.len(),
                mode: match self.custom_text.mode {
                    crate::words::data::CustomTextMode::Repeat => "repeat",
                    crate::words::data::CustomTextMode::Random => "random",
                    crate::words::data::CustomTextMode::Shuffle => "shuffle",
                }
                .into(),
                pipe_delimiter: self.custom_text.pipe_delimiter,
                limit_mode: self.custom_text.limit_mode,
                limit_value: self.custom_text.limit_value,
            }),
            quote_group: self.generator.current_quote.as_ref().map(|q| q.group as i64),
            tags: self.active_tags.clone(),
            punctuation: self.config.punctuation,
            numbers: self.config.numbers,
            lazy_mode: self.config.lazy_mode,
            timestamp: date_now,
            funbox: self.config.funbox.clone(),
            difficulty: self.config.difficulty.as_str().into(),
            blind_mode: self.config.blind_mode,
            stop_on_letter: self.config.stop_on_error == StopOnError::Letter,
            restart_count: self.history.incomplete_tests.len() as u32,
            incomplete_tests: self.history.incomplete_tests.clone(),
            incomplete_seconds,
        };
        let result = build_completed_event(&event_log, ctx);

        let afk_detected = crate::result::afk_detected(&event_log);
        let vctx = ValidityContext {
            difficulty_failed,
            is_repeated: self.is_repeated,
            custom_limit_mode: self.custom_text.limit_mode,
            custom_limit_value: self.custom_text.limit_value,
            lb_opt_out: if self.is_authenticated { Some(self.lb_opt_out.unwrap_or(false)) } else { None },
        };
        let invalid = check_validity(&event_log, &result, &vctx);
        if let Some(inv) = &invalid {
            self.notice(inv.message(&self.fail_reason));
            if inv.marks_invalid() {
                self.is_test_invalid = true;
            }
        }
        let too_short = invalid == Some(Invalid::TooShort);

        if (self.is_repeated || difficulty_failed) && self.config.result_saving {
            self.history.incomplete_tests.push(crate::result::IncompleteTest {
                acc: result.acc,
                seconds: get_incomplete_test_seconds(&event_log),
            });
        }

        // signed out: never saved
        let dont_save = invalid.is_some() || !self.is_authenticated;
        if !dont_save {
            self.history.incomplete_tests.clear();
        }

        self.history.last_result = Some(result.clone());
        self.history.last_event_log = Some(event_log.clone());
        self.result_calculating = false;

        let outcome = FinishOutcome {
            result,
            event_log,
            invalid,
            difficulty_failed,
            fail_reason: self.fail_reason.clone(),
            afk_detected,
            too_short,
            is_repeated: self.is_repeated,
            dont_save,
        };
        self.emit(Effect::Finished(Box::new(outcome.clone())));
        Some(outcome)
    }

    /// Nothing to do yet; kept so every entry point ends the same way.
    fn flush(&mut self) {}

    // -----------------------------------------------------------------------
    // test-timer.ts
    // -----------------------------------------------------------------------

    /// `TestTimer.clear(logEnd, now)`.
    fn timer_clear(&mut self, log_end: bool, now: f64) {
        self.timer.stopped = true;
        if log_end {
            let seconds = self.recorder.live_cache().test_seconds(now);
            self.log(
                now,
                TestEventData::Timer(TimerEventData::Boundary { event: TimerBoundary::End, timer: seconds, date: self.date_now(now) }),
            );
        }
    }

    /// Disable the slow-timer failure (`disableSlowTimerFail`).
    pub fn disable_slow_timer_fail(&mut self) {
        self.timer.slow_timer_fail_enabled = false;
    }

    /// The timer's `onComplete`: call one second after start and then whenever
    /// the previous call asks.
    pub fn on_timer_fire(&mut self, now: f64) -> TimerNext {
        if self.timer.stopped {
            return TimerNext::Stop;
        }
        let Some(start) = self.recorder.live_cache().timer_start_ms() else {
            return TimerNext::Stop;
        };
        let expected_this = start + (self.timer.emitted_ticks as f64 + 1.0) * 1000.0;
        let drift = round_to2(now - expected_this);
        if drift < 0.0 {
            return TimerNext::After(expected_this - now);
        }

        self.check_if_timer_is_slow(drift, now);

        let ticks_due = ((now - start) / 1000.0).floor() as i64;
        while !self.timer.stopped && (self.timer.emitted_ticks as i64 + 1) < ticks_due {
            self.timer_step(now, true);
            let ticks = self.timer.emitted_ticks as f64;
            let slow = self.slow_timer;
            self.log(now, TestEventData::Timer(TimerEventData::Step { timer: ticks, drift: None, slow_timer: slow, catchup: true }));
        }
        if !self.timer.stopped {
            self.timer_step(now, false);
            let ticks = self.timer.emitted_ticks as f64;
            let slow = self.slow_timer;
            self.log(now, TestEventData::Timer(TimerEventData::Step { timer: ticks, drift: Some(drift), slow_timer: slow, catchup: false }));
        }
        self.flush();
        if self.timer.stopped {
            return TimerNext::Stop;
        }
        let expected_next = start + (self.timer.emitted_ticks as f64 + 1.0) * 1000.0;
        TimerNext::After((expected_next - now).max(0.0))
    }

    fn max_time(&self) -> Option<u32> {
        match self.config.mode {
            Mode::Time => Some(self.config.time),
            Mode::Custom if self.custom_text.limit_mode == CustomTextLimitMode::Time => Some(self.custom_text.limit_value),
            _ => None,
        }
    }

    fn play_time_warning(&mut self, test_time: u32) {
        let Some(max) = self.max_time() else { return };
        let Ok(warn) = self.config.play_time_warning.as_str().parse::<i64>() else { return };
        if test_time as i64 == max as i64 - warn {
            self.emit(Effect::TimeWarning);
        }
    }

    /// `layoutfluid(testTime)`.
    fn layoutfluid_tick(&mut self, test_time: u32) {
        if !self.config.funbox.iter().any(|f| f == "layoutfluid") {
            return;
        }
        let effects = crate::funbox::effects::layoutfluid_timer(
            self.config.mode == Mode::Time,
            test_time,
            self.config.time,
            &self.config.custom_layoutfluid,
            &self.config.layout,
        );
        self.apply_layoutfluid(effects);
    }

    fn apply_layoutfluid(&mut self, effects: Vec<crate::funbox::effects::LayoutfluidEffect>) {
        for e in effects {
            if let crate::funbox::effects::LayoutfluidEffect::SetLayout(l) = &e {
                self.config.set_json("layout", serde_json::Value::String(l.clone()));
                self.config.set_json("keymapLayout", serde_json::Value::String(l.clone()));
            }
            self.emit(Effect::Layoutfluid(e));
        }
    }

    fn check_if_time_is_up(&mut self, test_time: u32, now: f64) {
        if let Some(max) = self.max_time() {
            if max != 0 && test_time >= max {
                self.slow_timer = false;
                self.timer.slow_timer_count = 0;
                self.finish(now, false);
            }
        }
    }

    fn timer_step(&mut self, now: f64, catching_up: bool) {
        self.timer.emitted_ticks += 1;
        let test_time = self.timer.emitted_ticks;
        if catching_up {
            if self.config.play_time_warning != crate::config::PlayTimeWarning::Off {
                self.play_time_warning(test_time);
            }
            self.layoutfluid_tick(test_time);
            self.check_if_time_is_up(test_time, now);
            return;
        }
        let log = self.build_event_log();
        let chars = get_chars(&log, true, None);
        let duration_ms = self.recorder.live_cache().test_duration_ms(now).unwrap_or(0.0);
        let acc = self.recorder.live_cache().accuracy();
        let wpm = crate::js::math_round(calculate_wpm(chars.correct_word as f64, duration_ms / 1000.0));
        let raw = crate::js::math_round(calculate_wpm(
            (chars.all_correct + chars.extra + chars.incorrect) as f64,
            duration_ms / 1000.0,
        ));
        let seconds = self.recorder.live_cache().test_seconds(now);
        self.emit(Effect::LiveStats(LiveStats { wpm, acc: acc.unwrap_or(100.0), raw, seconds }));

        if self.config.play_time_warning != crate::config::PlayTimeWarning::Off {
            self.play_time_warning(test_time);
        }
        self.layoutfluid_tick(test_time);
        let failed = self.check_if_failed(wpm, acc, now);
        if !failed {
            self.check_if_time_is_up(test_time, now);
        }
    }

    fn check_if_failed(&mut self, wpm: f64, acc: Option<f64>, now: f64) -> bool {
        let c = &self.config;
        if c.min_wpm == MinWpm::Custom && wpm < c.min_wpm_custom_speed && self.active_word_index > 3 {
            self.slow_timer = false;
            self.timer.slow_timer_count = 0;
            self.fail("min speed", now);
            return true;
        }
        if c.min_acc == MinAcc::Custom && acc.is_some_and(|a| a < c.min_acc_custom) {
            self.slow_timer = false;
            self.timer.slow_timer_count = 0;
            self.fail("min accuracy", now);
            return true;
        }
        false
    }

    fn check_if_timer_is_slow(&mut self, drift: f64, now: f64) {
        if !self.timer.slow_timer_fail_enabled {
            return;
        }
        let c = &self.config;
        if (c.mode == Mode::Time && c.time < 130 && c.time > 0) || (c.mode == Mode::Words && c.words < 250 && c.words > 0) {
            if drift > 125.0 {
                self.slow_timer = true;
                self.emit(Effect::SlowTimer);
            }
            if drift > 250.0 {
                self.timer.slow_timer_count += 1;
            }
            if drift > 500.0 || self.timer.slow_timer_count > 5 {
                self.notice("This could be caused by \"efficiency mode\" on Microsoft Edge.");
                self.emit(Effect::Error(
                    "Stopping the test due to bad performance. This would cause test calculations to be incorrect. If this happens a lot, please report this.".into(),
                ));
                self.fail("slow timer", now);
            }
        }
    }

    // -----------------------------------------------------------------------
    // test-logic.ts: restart / init
    // -----------------------------------------------------------------------

    /// `recordIncompleteTest`.
    fn record_incomplete_test(&mut self, now: f64) {
        if !self.config.result_saving {
            return;
        }
        self.timer_clear(true, now);
        let log = self.build_event_log();
        let seconds = get_incomplete_test_seconds(&log);
        let acc = round_to2(self.recorder.live_cache().accuracy().unwrap_or(100.0));
        self.history.incomplete_tests.push(crate::result::IncompleteTest { acc, seconds });
    }

    /// `resetTestState`.
    fn reset_test_state(&mut self, now: f64) {
        self.recorder.reset_test_events();
        self.timer_clear(false, now);
        self.is_test_invalid = false;
        self.test_active = false;
        self.bailed_out = false;
        self.korean_status = false;
        self.composing = false;
        self.composition_data.clear();
        self.test_reinit_count = 0;
        self.fail_reason.clear();
        self.pending_finish = None;
    }

    /// `stop()`: leave the test without generating a new one.
    pub fn stop(&mut self, now: f64) {
        if self.test_restarting || self.result_calculating {
            return;
        }
        if self.test_active {
            self.record_incomplete_test(now);
        }
        self.reset_test_state(now);
    }

    /// The synchronous part of `restartTest`: guards and state reset.
    pub fn restart_test(&mut self, mut opts: RestartOptions, now: f64, ui: &dyn UiHooks) -> RestartOutcome {
        if !ui.is_mounted() {
            return RestartOutcome::Blocked { prevent_default: false };
        }
        if self.test_active && self.config.funbox.iter().any(|f| f == "no_quit") {
            self.notice("No quit funbox is active. Please finish the test.");
            return RestartOutcome::Blocked { prevent_default: true };
        }
        if self.test_restarting || self.result_calculating {
            return RestartOutcome::Blocked { prevent_default: true };
        }
        let mut prevent_default = false;
        if self.test_active {
            if opts.is_quick_restart {
                if self.config.mode != Mode::Zen {
                    prevent_default = true;
                }
                if !self.can_quick_restart() {
                    let message = match self.config.quick_restart {
                        QuickRestart::Tab => "Press shift + tab or use your mouse to confirm.",
                        QuickRestart::Esc => "Press shift + escape or use your mouse to confirm.",
                        QuickRestart::Enter => "Press shift + enter or use your mouse to confirm.",
                        QuickRestart::Off => "Use your mouse to confirm.",
                    };
                    self.notice(format!("Quick restart disabled in long tests. {message}"));
                    return RestartOutcome::Blocked { prevent_default };
                }
            }
            if self.is_repeated {
                opts.with_same_wordset = true;
            }
            self.record_incomplete_test(now);
        }

        if self.config.mode == Mode::Quote
            && self
                .generator
                .current_quote
                .as_ref()
                .is_some_and(|q| self.config.language.starts_with(&q.language))
            && self.config.repeat_quotes == RepeatQuotes::Typing
            && (self.test_active || !self.fail_reason.is_empty())
        {
            opts.with_same_wordset = true;
        }

        self.reset_test_state(now);
        self.is_repeated = opts.with_same_wordset;
        self.is_pace_repeat = self.config.repeated_pace && opts.with_same_wordset;

        let from_result_page = self.test_finished;
        self.test_restarting = true;
        self.test_finished = false;
        let _ = prevent_default;
        RestartOutcome::Proceed { from_result_page, no_anim: opts.no_anim }
    }

    /// `init()`, given the loaded language. On `Err(Generation)` call again
    /// (upstream retries up to three times); on `Err(Failed)` give up.
    /// `el` is reset to empty like `setInputElementValue("")` in restartTest.
    pub fn init(&mut self, language: &mut LanguageObject, el: &mut dyn InputElement) -> Result<(), InitError> {
        set_input_value(el, "");
        self.test_reinit_count += 1;
        if self.test_reinit_count > 3 {
            self.test_init_failed = true;
            self.test_restarting = false;
            return Err(InitError::Failed(self.last_init_error.clone()));
        }

        self.words.reset();
        self.active_word_index = 0;

        if language.name != self.config.language {
            return Err(InitError::WrongLanguage);
        }

        if self.config.mode == Mode::Quote && self.config.quote_length.contains(&-3) && !self.is_authenticated {
            self.config.quote_length = vec![0, 1, 2, 3];
        }

        let allow_lazy_mode = !language.no_lazy_mode || self.config.mode == Mode::Custom;
        if self.config.lazy_mode && !allow_lazy_mode {
            self.notice("This language does not support lazy mode.");
            self.config.lazy_mode = false;
        }

        // Funbox.activate(): build the active funboxes for this test
        self.funbox = if self.config.funbox.is_empty() {
            Box::new(NoFunbox)
        } else {
            match crate::funbox::active::ActiveFunboxes::new(
                &self.config.funbox,
                &self.config.language,
                Box::new(self.shared_rng.clone()),
            ) {
                Ok(mut active) => {
                    let ws = self.weak_spot.clone();
                    active.set_weak_spot_provider(Box::new(move |wordset, rng| {
                        ws.borrow().get_word(wordset, rng).unwrap_or_default()
                    }));
                    Box::new(active)
                }
                Err(msg) => {
                    self.notice(msg);
                    self.config.funbox.clear();
                    Box::new(NoFunbox)
                }
            }
        };

        // the config half of Funbox.activate()
        if !self.config.funbox.is_empty() {
            let before = self.config.clone();
            if let Err(failure) = crate::funbox::effects::activate_config(&mut self.config, language.joining_script) {
                match failure {
                    crate::funbox::effects::ActivateFailure::Notice(m) => self.notice(m),
                    crate::funbox::effects::ActivateFailure::Error(m) => self.emit(Effect::Error(m)),
                }
                self.config.funbox.clear();
                self.funbox = Box::new(NoFunbox);
            }
            if self.config != before {
                self.emit(Effect::FunboxConfigApplied);
            }
        }

        self.language_rtl = language.right_to_left;
        self.direction_reversed = false;

        let generated = self.with_gen(|g, ctx| g.generate_words(ctx, language));
        let generated = match generated {
            Ok(g) => g,
            Err(e) => {
                self.last_init_error = Some(e.message.clone());
                if !e.message.is_empty() {
                    self.notice(e.message.clone());
                }
                if let Some(effect) = e.side_effect.clone() {
                    match &effect {
                        ErrorSideEffect::SetModeWords => self.config.mode = Mode::Words,
                        ErrorSideEffect::SetQuoteLengthAll => self.config.quote_length = vec![0, 1, 2, 3],
                        ErrorSideEffect::ToggleFunbox(_) => {}
                    }
                    self.emit(Effect::ConfigSideEffect(effect));
                }
                return Err(InitError::Generation(e));
            }
        };

        self.words_have_numbers = generated.facts.has_numbers;
        self.words_have_tab = generated.facts.has_tab;
        self.words_have_newline = generated.facts.has_newline;
        self.korean_status = generated.facts.has_korean;

        let dir = self.direction_context();
        for (w, s) in generated.words.iter().zip(&generated.section_indexes) {
            self.words.push(w, *s, dir);
        }
        if self.are_all_words_generated() {
            self.words.remove_commit_character_from_last_word();
        }

        if self.config.keymap_mode == KeymapMode::Next && self.config.mode != Mode::Zen {
            let first = self.words.current(0).and_then(|w| w.text.chars().next()).map(String::from).unwrap_or_default();
            self.emit(Effect::HighlightKey(first));
        }

        self.joining_script = generated.all_joining_script
            || self.config.mode == Mode::Custom
            || self.config.mode == Mode::Zen;

        self.test_restarting = false;
        // restart() of the active funboxes (memory)
        if self.config.funbox.iter().any(|f| f == "memory") {
            let d = crate::funbox::effects::memory_timer_duration(self.words.len()) as i64;
            self.emit(Effect::MemoryRestart(d));
        }
        Ok(())
    }

    /// Whether the language for `config.language` must be (re)loaded before
    /// `init` (quote mode also needs its quote file loaded into `quotes`).
    pub fn quotes_language_needed(&self) -> Option<String> {
        if self.config.mode != Mode::Quote {
            return None;
        }
        let lang = if self.config.language.starts_with("swiss_german") { "german".to_string() } else { self.config.language.clone() };
        self.quotes.needs_fetch(&lang).then(|| remove_language_size(&lang))
    }

    /// `repeatTest()`: restart with the same words (not in zen).
    pub fn repeat_test(&mut self, now: f64, ui: &dyn UiHooks) -> Option<RestartOutcome> {
        if self.config.mode == Mode::Zen {
            self.notice("Repeat test disabled in zen mode");
            return None;
        }
        Some(self.restart_test(RestartOptions { with_same_wordset: true, ..Default::default() }, now, ui))
    }

    /// Random source used by the session.
    pub fn rng(&mut self) -> &mut dyn Random {
        self.rng.as_mut()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommitCharacterType {
    Separator,
    Nospace,
}

#[derive(Debug, Clone, Copy, Default)]
struct InsertOptions {
    is_composition_ending: bool,
    last_in_multi_index: Option<bool>,
    automatic: bool,
}

/// `s.slice(0, -n)` in UTF-16 units.
fn drop_units(s: &str, n: usize) -> String {
    let u = utf16(s);
    String::from_utf16_lossy(&u[..u.len().saturating_sub(n)])
}

