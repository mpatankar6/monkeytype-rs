//! The event log as upstream's JSON (`JSON.stringify(eventLog)`), for the
//! "Copy last event log" command. Optional `true` flags are left out when
//! false, like upstream's `?: true` fields.

use serde_json::{json, Map, Value};

use super::types::*;

fn flag(m: &mut Map<String, Value>, key: &str, on: bool) {
    if on {
        m.insert(key.into(), Value::Bool(true));
    }
}

fn num(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.0e15 { json!(n as i64) } else { json!(n) }
}

fn keys(code: &str, ctrl: bool, shift: bool, alt: bool, meta: bool) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("code".into(), json!(code));
    flag(&mut m, "ctrl", ctrl);
    flag(&mut m, "shift", shift);
    flag(&mut m, "alt", alt);
    flag(&mut m, "meta", meta);
    m
}

fn data_json(data: &TestEventData) -> (&'static str, Value) {
    match data {
        TestEventData::Keydown(k) => ("keydown", Value::Object(keys(&k.code, k.ctrl, k.shift, k.alt, k.meta))),
        TestEventData::Keyup(k) => {
            let mut m = keys(&k.code, k.ctrl, k.shift, k.alt, k.meta);
            flag(&mut m, "estimated", k.estimated);
            ("keyup", Value::Object(m))
        }
        TestEventData::Timer(TimerEventData::Step { timer, drift, slow_timer, catchup }) => {
            let mut m = Map::new();
            m.insert("event".into(), json!("step"));
            m.insert("timer".into(), num(*timer));
            if let Some(d) = drift {
                m.insert("drift".into(), num(*d));
            }
            flag(&mut m, "slowTimer", *slow_timer);
            flag(&mut m, "catchup", *catchup);
            ("timer", Value::Object(m))
        }
        TestEventData::Timer(TimerEventData::Boundary { event, timer, date }) => {
            let e = if *event == TimerBoundary::Start { "start" } else { "end" };
            ("timer", json!({ "event": e, "timer": num(*timer), "date": num(*date) }))
        }
        TestEventData::Input(i) => {
            let mut m = Map::new();
            m.insert("charIndex".into(), json!(i.char_index));
            m.insert("wordIndex".into(), json!(i.word_index));
            m.insert("inputValue".into(), json!(i.input_value));
            flag(&mut m, "automatic", i.automatic);
            match &i.op {
                InputOp::Insert { input_type, data, correct, is_composition_ending, input_stopped, commits_word, last_word } => {
                    let t = match input_type {
                        InsertInputType::InsertText => "insertText",
                        InsertInputType::InsertCompositionText => "insertCompositionText",
                        InsertInputType::InsertFromComposition => "insertFromComposition",
                        InsertInputType::InsertLineBreak => "insertLineBreak",
                    };
                    m.insert("inputType".into(), json!(t));
                    m.insert("data".into(), json!(data));
                    m.insert("correct".into(), json!(correct));
                    flag(&mut m, "isCompositionEnding", *is_composition_ending);
                    flag(&mut m, "inputStopped", *input_stopped);
                    flag(&mut m, "commitsWord", *commits_word);
                    flag(&mut m, "lastWord", *last_word);
                }
                InputOp::Delete { input_type, cleared_next_word } => {
                    let t = match input_type {
                        DeleteInputType::DeleteWordBackward => "deleteWordBackward",
                        DeleteInputType::DeleteContentBackward => "deleteContentBackward",
                    };
                    m.insert("inputType".into(), json!(t));
                    flag(&mut m, "clearedNextWord", *cleared_next_word);
                }
            }
            ("input", Value::Object(m))
        }
        TestEventData::Composition(CompositionTestEventData::Start { word_index }) => {
            ("composition", json!({ "event": "start", "wordIndex": word_index }))
        }
        TestEventData::Composition(CompositionTestEventData::Data { event, data, word_index }) => {
            let e = if *event == CompositionPhase::Update { "update" } else { "end" };
            ("composition", json!({ "event": e, "data": data, "wordIndex": word_index }))
        }
    }
}

impl EventLog {
    /// The log as upstream's `EventLog` JSON.
    pub fn to_json(&self) -> Value {
        let events: Vec<Value> = self
            .events
            .iter()
            .map(|e| {
                let (kind, data) = data_json(&e.data);
                json!({ "type": kind, "testMs": num(e.test_ms), "data": data })
            })
            .collect();
        let c = &self.context;
        let mut context = Map::new();
        context.insert("targetWords".into(), json!(c.target_words));
        context.insert("mode".into(), json!(c.mode));
        context.insert("mode2".into(), json!(c.mode2));
        if let Some(m) = c.custom_text_limit_mode {
            context.insert("customTextLimitMode".into(), json!(m));
        }
        if let Some(v) = c.custom_text_limit_value {
            context.insert("customTextLimitValue".into(), json!(v));
        }
        if let Some(n) = c.is_funbox_with_nospace_property_active {
            context.insert("isFunboxWithNospacePropertyActive".into(), json!(n));
        }
        context.insert("bailedOut".into(), json!(c.bailed_out));
        context.insert("hasKorean".into(), json!(c.has_korean));
        json!({ "version": self.version, "events": events, "context": Value::Object(context) })
    }
}
