//! Port of `frontend/src/ts/test/events/types.ts`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestEventType {
    Keydown,
    Keyup,
    Input,
    Timer,
    Composition,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeydownEventData {
    /// A `KeyboardEvent.code`, `"NoCode"`, or `"NoCode{n}"` once indexed.
    pub code: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeyupEventData {
    pub code: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
    /// The keyup never happened; it was estimated when the test ended.
    pub estimated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerBoundary {
    Start,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TimerEventData {
    Step {
        timer: f64,
        /// Omitted on catch-up steps.
        drift: Option<f64>,
        slow_timer: bool,
        /// Fired as part of a catch-up burst after a stall.
        catchup: bool,
    },
    Boundary {
        event: TimerBoundary,
        timer: f64,
        /// `Date.now()` when the event fired.
        date: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertInputType {
    InsertText,
    InsertCompositionText,
    /// Safari fires this deprecated type.
    InsertFromComposition,
    InsertLineBreak,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteInputType {
    DeleteWordBackward,
    DeleteContentBackward,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputOp {
    Insert {
        input_type: InsertInputType,
        data: String,
        correct: bool,
        is_composition_ending: bool,
        input_stopped: bool,
        /// A space that advanced to the next word rather than being inserted.
        commits_word: bool,
        last_word: bool,
    },
    Delete {
        input_type: DeleteInputType,
        /// Destination event of a regression that crossed back over a word with
        /// leftover content; the cleared word is `word_index + 1`.
        cleared_next_word: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct InputEventData {
    pub char_index: usize,
    pub word_index: usize,
    pub input_value: String,
    /// Produced by Monkeytype itself, not a keypress.
    pub automatic: bool,
    pub op: InputOp,
}

impl InputEventData {
    pub fn is_insert_text(&self) -> bool {
        matches!(self.op, InputOp::Insert { input_type: InsertInputType::InsertText, .. })
    }

    /// `"correct" in event.data` → `Some(correct)`.
    pub fn correct(&self) -> Option<bool> {
        match self.op {
            InputOp::Insert { correct, .. } => Some(correct),
            InputOp::Delete { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompositionPhase {
    Update,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompositionTestEventData {
    Start { word_index: usize },
    Data { event: CompositionPhase, data: String, word_index: usize },
}

impl CompositionTestEventData {
    pub fn word_index(&self) -> usize {
        match self {
            Self::Start { word_index } | Self::Data { word_index, .. } => *word_index,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TestEventData {
    Keydown(KeydownEventData),
    Keyup(KeyupEventData),
    Timer(TimerEventData),
    Input(InputEventData),
    Composition(CompositionTestEventData),
}

impl TestEventData {
    pub fn event_type(&self) -> TestEventType {
        match self {
            Self::Keydown(_) => TestEventType::Keydown,
            Self::Keyup(_) => TestEventType::Keyup,
            Self::Timer(_) => TestEventType::Timer,
            Self::Input(_) => TestEventType::Input,
            Self::Composition(_) => TestEventType::Composition,
        }
    }

    /// `"wordIndex" in event.data`.
    pub fn word_index(&self) -> Option<usize> {
        match self {
            Self::Input(d) => Some(d.word_index),
            Self::Composition(d) => Some(d.word_index()),
            _ => None,
        }
    }
}

/// An event as recorded, with its absolute timestamp (`ms`).
#[derive(Debug, Clone, PartialEq)]
pub struct TestEvent {
    pub ms: f64,
    pub data: TestEventData,
}

/// An event in an [`EventLog`], timed relative to the timer start (`testMs`).
#[derive(Debug, Clone, PartialEq)]
pub struct TestEventNoMs {
    pub test_ms: f64,
    pub data: TestEventData,
}

impl TestEventNoMs {
    pub fn input(&self) -> Option<&InputEventData> {
        match &self.data {
            TestEventData::Input(d) => Some(d),
            _ => None,
        }
    }

    pub fn timer(&self) -> Option<&TimerEventData> {
        match &self.data {
            TestEventData::Timer(d) => Some(d),
            _ => None,
        }
    }

    pub fn is_keydown(&self) -> bool {
        matches!(self.data, TestEventData::Keydown(_))
    }

    pub fn is_timer_boundary(&self, which: TimerBoundary) -> bool {
        matches!(self.data, TestEventData::Timer(TimerEventData::Boundary { event, .. }) if event == which)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Time,
    Words,
    Quote,
    Custom,
    Zen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CustomTextLimitMode {
    /// upstream value "word"
    Word,
    Time,
    Section,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EventLogContext {
    /// Each target word including its trailing commit character (space/newline).
    pub target_words: Vec<String>,
    pub mode: Mode,
    pub mode2: String,
    pub custom_text_limit_mode: Option<CustomTextLimitMode>,
    pub custom_text_limit_value: Option<u32>,
    pub is_funbox_with_nospace_property_active: Option<bool>,
    pub bailed_out: bool,
    pub has_korean: bool,
}

pub const EVENT_LOG_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct EventLog {
    pub version: u32,
    pub events: Vec<TestEventNoMs>,
    pub context: EventLogContext,
}
