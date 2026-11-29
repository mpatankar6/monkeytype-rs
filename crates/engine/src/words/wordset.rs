//! Port of `frontend/src/ts/test/wordset.ts`.

use crate::random::{random_element, shuffle, zipfy_random_array_index, Random};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FunboxWordsFrequency {
    #[default]
    Normal,
    Zipf,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wordset {
    pub words: Vec<String>,
    pub ordered_index: usize,
    pub shuffled_indexes: Vec<usize>,
    /// `PseudolangWordGenerator extends Wordset`: random words come from its
    /// ngrams and the length is `Infinity`.
    pub pseudolang: Option<Box<crate::funbox::pseudolang::PseudolangWordGenerator>>,
}

impl Wordset {
    pub fn new(words: Vec<String>) -> Self {
        Self { words, ordered_index: 0, shuffled_indexes: Vec::new(), pseudolang: None }
    }

    pub fn len(&self) -> usize {
        if self.pseudolang.is_some() {
            return usize::MAX;
        }
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn reset_indexes(&mut self) {
        self.ordered_index = 0;
        self.shuffled_indexes.clear();
    }

    /// `randomWord`. `None` stands for upstream's `undefined` (empty wordset,
    /// or a zipf index past the end).
    pub fn random_word(&self, mode: FunboxWordsFrequency, rng: &mut dyn Random) -> Option<String> {
        if let Some(p) = &self.pseudolang {
            return p.random_word(rng);
        }
        match mode {
            FunboxWordsFrequency::Zipf => {
                let i = zipfy_random_array_index(rng, self.words.len());
                if i < 0.0 { None } else { self.words.get(i as usize).cloned() }
            }
            FunboxWordsFrequency::Normal => random_element(rng, &self.words).cloned(),
        }
    }

    /// `shuffledWord`: every word once, in random order, then reshuffle.
    pub fn shuffled_word(&mut self, rng: &mut dyn Random) -> Option<String> {
        if self.shuffled_indexes.is_empty() {
            self.generate_shuffled_indexes(rng);
        }
        let i = self.shuffled_indexes.pop()?;
        self.words.get(i).cloned()
    }

    pub fn generate_shuffled_indexes(&mut self, rng: &mut dyn Random) {
        self.shuffled_indexes = (0..self.words.len()).collect();
        shuffle(rng, &mut self.shuffled_indexes);
    }

    /// `nextWord`: words in order, wrapping around.
    pub fn next_word(&mut self) -> Option<String> {
        if self.ordered_index >= self.words.len() {
            self.ordered_index = 0;
        }
        let w = self.words.get(self.ordered_index).cloned();
        self.ordered_index += 1;
        w
    }
}
