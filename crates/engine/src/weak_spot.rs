//! Port of `frontend/src/ts/test/weak-spot.ts`: per-character score tracking
//! and picking words that contain the user's weak characters.

use std::collections::HashMap;

use crate::random::Random;
use crate::words::wordset::{FunboxWordsFrequency, Wordset};

/// Changes how quickly it 'learns' scores - very roughly the score for a char
/// is based on last `PER_CHAR_COUNT` occurrences.
pub const PER_CHAR_COUNT: u32 = 50;

/// Choose the highest scoring word from this many random words.
pub const WORD_SAMPLES: usize = 20;

/// Score penalty (in milliseconds) for getting a letter wrong.
pub const INCORRECT_PENALTY: f64 = 5000.0;

/// `Score`: an exponential moving average.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Score {
    pub average: f64,
    pub count: u32,
}

impl Score {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, score: f64) {
        if self.count < PER_CHAR_COUNT {
            self.count += 1;
        }
        let adjust_rate = 1.0 / self.count as f64;
        // Keep an exponential moving average of the score over time.
        self.average = score * adjust_rate + self.average * (1.0 - adjust_rate);
    }
}

/// Module state of `weak-spot.ts` (`scores`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeakSpot {
    scores: HashMap<String, Score>,
}

impl WeakSpot {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn scores(&self) -> &HashMap<String, Score> {
        &self.scores
    }

    /// `updateScore(char, isCorrect)`. `ms_since_last_input_event` is
    /// `getLiveCachedMsSinceLastInputEvent()`.
    pub fn update_score(&mut self, ch: &str, is_correct: bool, ms_since_last_input_event: Option<f64>) {
        let Some(spacing) = ms_since_last_input_event else { return };
        let mut score = spacing;
        if !is_correct {
            score += INCORRECT_PENALTY;
        }
        self.scores.entry(ch.to_string()).or_default().update(score);
    }

    /// `score(word)`: mean average over the word's scored code points.
    pub fn score(&self, word: &str) -> f64 {
        let mut total = 0.0;
        let mut num_chars = 0u32;
        let mut buf = [0u8; 4];
        for c in word.chars() {
            if let Some(s) = self.scores.get(&*c.encode_utf8(&mut buf)) {
                total += s.average;
                num_chars += 1;
            }
        }
        if num_chars == 0 { 0.0 } else { total / num_chars as f64 }
    }

    /// `getWord(wordset)`: the highest scoring of `WORD_SAMPLES` random
    /// words (first wins ties). `None` where upstream would get `undefined`
    /// from `randomWord` (an empty wordset), on which it throws.
    pub fn get_word(&self, wordset: &Wordset, rng: &mut dyn Random) -> Option<String> {
        let mut high_score: Option<f64> = None;
        let mut random_word = String::new();
        for i in 0..WORD_SAMPLES {
            let new_word = wordset.random_word(FunboxWordsFrequency::Normal, rng)?;
            let new_score = self.score(&new_word);
            if i == 0 || high_score.is_none() || high_score.is_some_and(|h| new_score > h) {
                random_word = new_word;
                high_score = Some(new_score);
            }
        }
        Some(random_word)
    }
}
