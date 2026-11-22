//! Port of `components/pages/test/result/replay.ts`: the result screen's
//! replay, derived from the event log.

use crate::config::Mode;
use crate::events::helpers::{get_events_for_word, get_input_from_dom};
use crate::events::stats::{get_input_history, get_wpm_history};
use crate::events::types::{DeleteInputType, EventLog, InputOp, InsertInputType, TestEventData};

#[derive(Debug, Clone, PartialEq)]
pub enum ReplayAction {
    CorrectLetter(String),
    IncorrectLetter(String),
    BackWord,
    SubmitCorrectWord,
    SubmitErrorWord,
    SetLetterIndex(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimedAction {
    pub action: ReplayAction,
    /// `testMs`.
    pub time: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LetterState {
    #[default]
    Untyped,
    Correct,
    Incorrect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReplayLetter {
    pub ch: String,
    pub state: LetterState,
    pub extra: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReplayWord {
    pub letters: Vec<ReplayLetter>,
    pub typed: bool,
    pub error: bool,
}

/// `getWordsList`: the target words (zen: what was typed).
pub fn words_list(log: &EventLog) -> Vec<String> {
    if log.context.mode == Mode::Zen {
        get_input_history(log)
    } else {
        log.context.target_words.clone()
    }
}

/// `deriveReplayActions`.
pub fn derive_actions(log: &EventLog) -> Vec<TimedAction> {
    let mut actions = Vec::new();
    let mut prev: Option<usize> = None;
    for event in &log.events {
        let TestEventData::Input(data) = &event.data else { continue };
        let wi = data.word_index;
        let time = event.test_ms;
        if let Some(p) = prev
            && wi != p
        {
            if wi > p {
                let typed = get_input_from_dom(get_events_for_word(&log.events, p));
                let correct = log.context.mode == Mode::Zen || log.context.target_words.get(p) == Some(&typed);
                actions.push(TimedAction { action: if correct { ReplayAction::SubmitCorrectWord } else { ReplayAction::SubmitErrorWord }, time });
            } else {
                actions.push(TimedAction { action: ReplayAction::BackWord, time });
            }
        }
        match &data.op {
            InputOp::Insert { input_type: InsertInputType::InsertText | InsertInputType::InsertCompositionText, data: text, correct, input_stopped, .. } => {
                if *input_stopped {
                    prev = Some(wi);
                    continue;
                }
                let action = if *correct { ReplayAction::CorrectLetter(text.clone()) } else { ReplayAction::IncorrectLetter(text.clone()) };
                actions.push(TimedAction { action, time });
            }
            InputOp::Delete { input_type: DeleteInputType::DeleteContentBackward | DeleteInputType::DeleteWordBackward, .. } => {
                // a move back a word already emitted backWord above
                if !prev.is_some_and(|p| wi < p) {
                    actions.push(TimedAction { action: ReplayAction::SetLetterIndex(data.input_value.encode_utf16().count()), time });
                }
            }
            _ => {}
        }
        prev = Some(wi);
    }
    actions
}

/// The replay's module state: the prompt and the play position.
#[derive(Debug, Clone, Default)]
pub struct Replay {
    pub words_list: Vec<String>,
    pub actions: Vec<TimedAction>,
    pub wpm_history: Vec<f64>,
    pub words: Vec<ReplayWord>,
    pub word_pos: usize,
    pub cur_pos: usize,
    pub target_word_pos: usize,
    pub target_cur_pos: usize,
}

impl Replay {
    pub fn from_log(log: &EventLog) -> Self {
        Self {
            words_list: words_list(log),
            actions: derive_actions(log),
            wpm_history: get_wpm_history(log),
            ..Default::default()
        }
    }

    /// `initializeReplayPrompt`: as many words as the actions reach.
    pub fn initialize_prompt(&mut self) {
        let mut count: i64 = 0;
        for a in &self.actions {
            match a.action {
                ReplayAction::BackWord => count -= 1,
                ReplayAction::SubmitCorrectWord | ReplayAction::SubmitErrorWord => count += 1,
                _ => {}
            }
        }
        let take = (count + 1).max(0) as usize;
        self.words = self
            .words_list
            .iter()
            .take(take)
            .map(|w| {
                // the commit character is not shown
                let w = w.strip_suffix(' ').or_else(|| w.strip_suffix('\n')).unwrap_or(w);
                ReplayWord {
                    letters: w.chars().map(|c| ReplayLetter { ch: c.to_string(), state: LetterState::Untyped, extra: false }).collect(),
                    typed: false,
                    error: false,
                }
            })
            .collect();
    }

    /// `handleDisplayLogic` for one action. Returns whether it plays the error sound.
    pub fn apply(&mut self, action: &ReplayAction) -> bool {
        let Some(word) = self.words.get_mut(self.word_pos) else { return false };
        match action {
            ReplayAction::CorrectLetter(_) => {
                if let Some(l) = word.letters.get_mut(self.cur_pos) {
                    l.state = LetterState::Correct;
                }
                self.cur_pos += 1;
                false
            }
            ReplayAction::IncorrectLetter(ch) => {
                if self.cur_pos >= word.letters.len() {
                    word.letters.push(ReplayLetter { ch: ch.clone(), state: LetterState::Incorrect, extra: true });
                }
                if let Some(l) = word.letters.get_mut(self.cur_pos) {
                    l.state = LetterState::Incorrect;
                }
                self.cur_pos += 1;
                true
            }
            ReplayAction::SetLetterIndex(pos) => {
                let pos = *pos;
                self.cur_pos = pos;
                let keep = pos.min(word.letters.len());
                let rest: Vec<ReplayLetter> = word.letters[keep..]
                    .iter()
                    .filter(|l| !l.extra)
                    .map(|l| ReplayLetter { state: LetterState::Untyped, ..l.clone() })
                    .collect();
                word.letters.truncate(keep);
                word.letters.extend(rest);
                false
            }
            ReplayAction::SubmitCorrectWord => {
                word.typed = true;
                self.word_pos += 1;
                self.cur_pos = 0;
                false
            }
            ReplayAction::SubmitErrorWord => {
                word.typed = true;
                word.error = true;
                self.word_pos += 1;
                self.cur_pos = 0;
                true
            }
            ReplayAction::BackWord => {
                self.word_pos = self.word_pos.saturating_sub(1);
                if let Some(prev) = self.words.get_mut(self.word_pos) {
                    let mut cur = prev.letters.len();
                    while cur > 0 && prev.letters[cur - 1].state == LetterState::Untyped {
                        cur -= 1;
                    }
                    self.cur_pos = cur;
                    prev.typed = false;
                    prev.error = false;
                }
                false
            }
        }
    }

    /// `loadOldReplay`: replay silently up to the target position, returning
    /// the index of the next action and the second shown in the stats.
    pub fn load_old(&mut self) -> (usize, u32) {
        let mut start = 0;
        self.cur_pos = 0;
        self.word_pos = 0;
        let actions = self.actions.clone();
        for (i, item) in actions.iter().enumerate() {
            if self.word_pos < self.target_word_pos || (self.word_pos == self.target_word_pos && self.cur_pos < self.target_cur_pos) {
                self.apply(&item.action);
                start = i + 1;
            }
        }
        let time = self.actions.get(start).map(|a| (a.time / 1000.0).floor().max(0.0) as u32).unwrap_or(0);
        (start, time)
    }

    /// `updateStatsString`: "<wpm>wpm\t<time>s".
    pub fn stats(&self, time: u32) -> String {
        let wpm = (time as usize).checked_sub(1).and_then(|i| self.wpm_history.get(i)).copied().unwrap_or(0.0);
        format!("{}wpm\t{}s", crate::format::js_number_to_string(wpm), time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(s: &str) -> String {
        format!("{s} ")
    }

    #[test]
    fn applies_actions_and_seeks() {
        let mut r = Replay {
            words_list: vec![word("ab"), word("cd")],
            actions: vec![
                TimedAction { action: ReplayAction::CorrectLetter("a".into()), time: 0.0 },
                TimedAction { action: ReplayAction::IncorrectLetter("x".into()), time: 100.0 },
                TimedAction { action: ReplayAction::SetLetterIndex(1), time: 200.0 },
                TimedAction { action: ReplayAction::CorrectLetter("b".into()), time: 300.0 },
                TimedAction { action: ReplayAction::SubmitCorrectWord, time: 400.0 },
                TimedAction { action: ReplayAction::IncorrectLetter("z".into()), time: 500.0 },
            ],
            ..Default::default()
        };
        r.initialize_prompt();
        assert_eq!(r.words.len(), 2);
        assert_eq!(r.words[0].letters.len(), 2, "the commit space is not a letter");
        for a in r.actions.clone() {
            r.apply(&a.action);
        }
        assert!(r.words[0].typed && !r.words[0].error);
        assert_eq!(r.words[0].letters[1].state, LetterState::Correct);
        assert_eq!(r.words[1].letters[0].state, LetterState::Incorrect);

        // jump to the second word's first letter
        r.target_word_pos = 1;
        r.target_cur_pos = 0;
        r.initialize_prompt();
        let (start, time) = r.load_old();
        assert_eq!((start, time), (5, 0));
        assert_eq!(r.word_pos, 1);
    }
}
