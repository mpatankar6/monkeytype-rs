//! Port of `frontend/src/ts/test/events/live-cache.ts`.
//!
//! Running tallies maintained as events arrive, so live readers don't rescan
//! the event log. For replay, derive from the event log directly.

use super::types::*;
use crate::js::round_to2;

#[derive(Debug, Clone, Default)]
pub struct LiveCache {
    correct_inputs: u32,
    total_inputs: u32,
    timer_start_ms: Option<f64>,
    ms_since_last_input_event: Option<f64>,
    last_input_event_ms: Option<f64>,
}

impl LiveCache {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn record_event(&mut self, event: &TestEvent) {
        match &event.data {
            TestEventData::Input(d) => {
                if let Some(correct) = d.correct() {
                    self.total_inputs += 1;
                    if correct {
                        self.correct_inputs += 1;
                    }
                }
                if let Some(last) = self.last_input_event_ms {
                    self.ms_since_last_input_event = Some(round_to2(event.ms - last));
                }
                self.last_input_event_ms = Some(event.ms);
            }
            TestEventData::Timer(TimerEventData::Boundary { event: TimerBoundary::Start, .. }) => {
                self.timer_start_ms = Some(event.ms);
            }
            _ => {}
        }
    }

    pub fn accuracy(&self) -> Option<f64> {
        if self.total_inputs == 0 {
            None
        } else {
            Some(self.correct_inputs as f64 / self.total_inputs as f64 * 100.0)
        }
    }

    pub fn ms_since_last_input_event(&self) -> Option<f64> {
        self.ms_since_last_input_event
    }

    pub fn timer_start_ms(&self) -> Option<f64> {
        self.timer_start_ms
    }

    /// Upstream throws if the timer has not started; this returns `None`.
    pub fn test_duration_ms(&self, now: f64) -> Option<f64> {
        self.timer_start_ms.map(|start| now - start)
    }

    pub fn test_seconds(&self, now: f64) -> f64 {
        let start = self.timer_start_ms.unwrap_or(now);
        ((now - start) / 1000.0).floor()
    }
}
