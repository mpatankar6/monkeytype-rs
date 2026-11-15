//! Port of `frontend/src/ts/test/events/data.ts`.
//!
//! Upstream keeps the recorder in module globals and reads other modules
//! (`isResultCalculating`, `getActiveWordIndex`, config, test words) directly.
//! Here the recorder is a struct, and those values are passed in by the caller.

use std::{cell::RefCell, rc::Rc};

use super::{helpers, live_cache::LiveCache, types::*};
use crate::{js::round_to2, numbers::mean};

#[derive(Debug, Clone, PartialEq)]
pub enum LogError {
    InvalidTimestamp(f64),
    InvalidStartEventMs(f64),
}

impl std::fmt::Display for LogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTimestamp(t) => write!(f, "Invalid timestamp: {t}"),
            Self::InvalidStartEventMs(t) => write!(f, "Invalid startEventMs: {t}"),
        }
    }
}

impl std::error::Error for LogError {}

fn sort_tie_rank(t: TestEventType) -> u8 {
    match t {
        TestEventType::Keyup => 0,
        TestEventType::Keydown => 1,
        TestEventType::Timer => 3,
        _ => 2,
    }
}

fn is_indexed_no_code(code: &str) -> bool {
    code.strip_prefix("NoCode")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

#[derive(Debug, Default)]
pub struct EventRecorder {
    keydown_events: Vec<TestEvent>,
    keyup_events: Vec<TestEvent>,
    timer_events: Vec<TestEvent>,
    input_events: Vec<TestEvent>,
    composition_events: Vec<TestEvent>,
    cached_all_events: RefCell<Option<Rc<[TestEventNoMs]>>>,
    no_code_index: usize,
    /// JS `Map` semantics: insertion-ordered, `set` on an existing key keeps its position.
    pressed_keys: Vec<(String, f64)>,
    live_cache: LiveCache,
}

impl EventRecorder {
    pub fn new() -> Self {
        Self::default()
    }

    /// `buildEventLog`. The caller supplies the context (target words, mode, …).
    pub fn build_event_log(&self, context: EventLogContext) -> EventLog {
        EventLog { version: EVENT_LOG_VERSION, events: self.get_all_test_events().to_vec(), context }
    }

    fn pressed_index(&self, key: &str) -> Option<usize> {
        self.pressed_keys.iter().position(|(k, _)| k == key)
    }

    fn set_pressed(&mut self, key: String, timestamp: f64) {
        match self.pressed_index(&key) {
            Some(i) => self.pressed_keys[i].1 = timestamp,
            None => self.pressed_keys.push((key, timestamp)),
        }
    }

    fn delete_pressed(&mut self, key: &str) -> bool {
        match self.pressed_index(key) {
            Some(i) => {
                self.pressed_keys.remove(i);
                true
            }
            None => false,
        }
    }

    /// `logTestEvent`. `is_result_calculating` is upstream's `isResultCalculating()`.
    pub fn log_test_event(
        &mut self,
        now: f64,
        event_data: TestEventData,
        is_result_calculating: bool,
    ) -> Result<(), LogError> {
        self.invalidate_cache();

        let now = round_to2(now);
        if !now.is_finite() {
            return Err(LogError::InvalidTimestamp(now));
        }

        match event_data {
            TestEventData::Keydown(data) => {
                let code = data.code.clone();
                if !helpers::is_key_tracked(&code) {
                    return Ok(());
                }

                if self.delete_pressed(&code) {
                    self.keyup_events.push(TestEvent {
                        ms: now,
                        data: TestEventData::Keyup(KeyupEventData {
                            code: code.clone(),
                            ctrl: data.ctrl,
                            shift: data.shift,
                            alt: data.alt,
                            meta: data.meta,
                            estimated: false,
                        }),
                    });
                }

                if is_result_calculating {
                    return Ok(());
                }

                let key = if code == "NoCode" {
                    let k = format!("NoCode{}", self.no_code_index);
                    self.no_code_index += 1;
                    k
                } else {
                    code
                };

                self.set_pressed(key.clone(), now);
                self.keydown_events.push(TestEvent {
                    ms: now,
                    data: TestEventData::Keydown(KeydownEventData { code: key, ..data }),
                });
            }
            TestEventData::Keyup(data) => {
                let code = data.code.clone();
                let mut key = code.clone();

                if !is_indexed_no_code(&code) {
                    if !helpers::is_key_tracked(&code) {
                        return Ok(());
                    }
                    if code == "NoCode" {
                        let Some(prev) = self.no_code_index.checked_sub(1) else {
                            return Ok(());
                        };
                        key = format!("NoCode{prev}");
                        if self.pressed_index(&key).is_none() {
                            return Ok(());
                        }
                        self.no_code_index -= 1;
                    }
                }

                if !self.delete_pressed(&key) {
                    // not pressed - ignore
                    return Ok(());
                }

                self.keyup_events.push(TestEvent {
                    ms: now,
                    data: TestEventData::Keyup(KeyupEventData { code: key, ..data }),
                });
            }
            data @ TestEventData::Timer(_) => {
                let event = TestEvent { ms: now, data };
                self.live_cache.record_event(&event);
                self.timer_events.push(event);
            }
            data @ TestEventData::Input(_) => {
                let event = TestEvent { ms: now, data };
                self.live_cache.record_event(&event);
                self.input_events.push(event);
            }
            data @ TestEventData::Composition(_) => {
                self.composition_events.push(TestEvent { ms: now, data });
            }
        }
        Ok(())
    }

    fn invalidate_cache(&self) {
        *self.cached_all_events.borrow_mut() = None;
    }

    /// `getCurrentInput`.
    pub fn get_current_input(&self, active_word_index: usize) -> String {
        if let Some(TestEvent { data: TestEventData::Input(last), .. }) = self.input_events.last() {
            // just advanced to a new word - no input event for it yet
            if last.word_index + 1 == active_word_index {
                return String::new();
            }
            // last event is for the active word - return its snapshot
            if last.word_index == active_word_index {
                return last.input_value.clone();
            }
        }
        let all = self.get_all_test_events();
        helpers::get_input_from_dom(helpers::get_events_for_word(&all, active_word_index).into_iter())
    }

    /// `getInputForWord`.
    pub fn get_input_for_word(&self, word_index: usize) -> String {
        let all = self.get_all_test_events();
        helpers::get_input_from_dom(helpers::get_events_for_word(&all, word_index).into_iter())
    }

    fn find_timer(&self, which: TimerBoundary) -> Option<f64> {
        self.timer_events.iter().find_map(|e| match e.data {
            TestEventData::Timer(TimerEventData::Boundary { event, .. }) if event == which => Some(e.ms),
            _ => None,
        })
    }

    fn code_of(e: &TestEvent) -> &str {
        match &e.data {
            TestEventData::Keydown(d) => &d.code,
            TestEventData::Keyup(d) => &d.code,
            _ => "",
        }
    }

    /// `cleanupData`.
    pub fn cleanup_data(&mut self) {
        let timer_start = self.find_timer(TimerBoundary::Start);
        let timer_end = self.find_timer(TimerBoundary::End);

        if let Some(start) = timer_start {
            // keep only the last pre-start keydown; drop all pre-start keyups
            let mut last_pre_start: Option<usize> = None;
            for (i, e) in self.keydown_events.iter().enumerate() {
                if e.ms < start {
                    last_pre_start = Some(i);
                } else {
                    break;
                }
            }
            let mut i = 0;
            self.keydown_events.retain(|e| {
                let keep = e.ms >= start || Some(i) == last_pre_start;
                i += 1;
                keep
            });
            self.keyup_events.retain(|e| e.ms >= start);
        }

        if let Some(end) = timer_end {
            self.input_events.retain(|e| e.ms <= end);
            let post_end_codes: Vec<String> = self
                .keydown_events
                .iter()
                .filter(|e| e.ms > end)
                .map(|e| Self::code_of(e).to_string())
                .collect();
            self.keydown_events.retain(|e| e.ms <= end);
            self.keyup_events
                .retain(|e| e.ms <= end || !post_end_codes.iter().any(|c| c == Self::code_of(e)));
            self.recompute_live_cache();
        }

        self.invalidate_cache();
    }

    fn recompute_live_cache(&mut self) {
        self.live_cache.reset();
        for e in &self.input_events {
            self.live_cache.record_event(e);
        }
        for e in &self.timer_events {
            self.live_cache.record_event(e);
        }
    }

    /// `getAllTestEvents`: every event merged, sorted, and timed relative to the
    /// timer start.
    pub fn get_all_test_events(&self) -> Rc<[TestEventNoMs]> {
        if let Some(cached) = self.cached_all_events.borrow().as_ref() {
            return cached.clone();
        }
        let result = self.compute_all_test_events();
        *self.cached_all_events.borrow_mut() = Some(result.clone());
        result
    }

    fn compute_all_test_events(&self) -> Rc<[TestEventNoMs]> {
        let lists = [
            &self.keydown_events,
            &self.keyup_events,
            &self.timer_events,
            &self.input_events,
            &self.composition_events,
        ];
        let total: usize = lists.iter().map(|l| l.len()).sum();
        if total == 0 {
            return Rc::from(Vec::new());
        }

        let first_event_ms =
            lists.iter().filter_map(|l| l.first().map(|e| e.ms)).fold(f64::INFINITY, f64::min);
        let start_event_ms = self.find_timer(TimerBoundary::Start).unwrap_or(first_event_ms);

        let mut merged: Vec<&TestEvent> = lists.iter().flat_map(|l| l.iter()).collect();
        // stable sort, like Array.prototype.sort
        merged.sort_by(|a, b| {
            a.ms.partial_cmp(&b.ms)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(sort_tie_rank(a.data.event_type()).cmp(&sort_tie_rank(b.data.event_type())))
        });

        merged
            .into_iter()
            .map(|e| TestEventNoMs { test_ms: round_to2(e.ms - start_event_ms), data: e.data.clone() })
            .collect::<Vec<_>>()
            .into()
    }

    /// `getAllTestEvents`, surfacing upstream's `Invalid startEventMs` error.
    pub fn try_get_all_test_events(&self) -> Result<Rc<[TestEventNoMs]>, LogError> {
        if let Some(start) = self.find_timer(TimerBoundary::Start) {
            if !start.is_finite() {
                return Err(LogError::InvalidStartEventMs(start));
            }
        }
        Ok(self.get_all_test_events())
    }

    /// `resetTestEvents`.
    pub fn reset_test_events(&mut self) {
        *self = Self::default();
    }

    /// `getPressedKeys`: `(key, timestamp)` in insertion order.
    pub fn get_pressed_keys(&self) -> &[(String, f64)] {
        &self.pressed_keys
    }

    pub fn live_cache(&self) -> &LiveCache {
        &self.live_cache
    }

    /// `forceReleaseAllKeys`: logs an estimated keyup for every key still held.
    pub fn force_release_all_keys(&mut self, is_result_calculating: bool) {
        let mut keydown_ms_by_code: Vec<(String, f64)> = Vec::new();
        for e in &self.keydown_events {
            let code = Self::code_of(e);
            match keydown_ms_by_code.iter_mut().find(|(c, _)| c == code) {
                Some(entry) => entry.1 = e.ms,
                None => keydown_ms_by_code.push((code.to_string(), e.ms)),
            }
        }

        let mut durations = Vec::new();
        for e in &self.keyup_events {
            let code = Self::code_of(e);
            let Some(pos) = keydown_ms_by_code.iter().position(|(c, _)| c == code) else { continue };
            let d = e.ms - keydown_ms_by_code[pos].1;
            if d > 0.0 {
                durations.push(d);
            }
            keydown_ms_by_code.remove(pos);
        }

        // empty → test ended with all keys still held; will be "too short" anyway
        let avg = if durations.is_empty() { 80.0 } else { round_to2(mean(&durations)) };

        for (key, timestamp) in self.pressed_keys.clone() {
            // timestamps are already rounded, so this cannot fail
            let _ = self.log_test_event(
                timestamp + avg,
                TestEventData::Keyup(KeyupEventData { code: key, estimated: true, ..Default::default() }),
                is_result_calculating,
            );
        }
    }

    /// `__testing.resetPressedKeys`.
    pub fn reset_pressed_keys(&mut self) {
        self.pressed_keys.clear();
        self.no_code_index = 0;
    }
}
