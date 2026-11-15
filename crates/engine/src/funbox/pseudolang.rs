//! `CharDistribution` and `PseudolangWordGenerator` from `funbox-functions.ts`.

use std::collections::HashMap;

use crate::js::utf16;
use crate::random::{random_int_from_range, Random};

/// `CharDistribution`. Keys keep JS object order: array-index keys (here the
/// digits `"0"`–`"9"`) first in ascending order, then insertion order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CharDistribution {
    chars: Vec<(String, u32)>,
    pub count: u32,
}

fn is_array_index_key(s: &str) -> bool {
    // a single code point is an array index only if it is an ASCII digit
    s.len() == 1 && s.as_bytes()[0].is_ascii_digit()
}

impl CharDistribution {
    pub fn add_char(&mut self, c: &str) {
        self.count += 1;
        if let Some((_, n)) = self.chars.iter_mut().find(|(k, _)| k == c) {
            *n += 1;
            return;
        }
        if is_array_index_key(c) {
            // insert among the integer keys in ascending order
            let pos = self
                .chars
                .iter()
                .position(|(k, _)| !is_array_index_key(k) || k.as_str() > c)
                .unwrap_or(self.chars.len());
            self.chars.insert(pos, (c.to_string(), 1));
        } else {
            self.chars.push((c.to_string(), 1));
        }
    }

    /// `Object.entries(this.chars)` order.
    pub fn entries(&self) -> &[(String, u32)] {
        &self.chars
    }

    pub fn random_char(&self, rng: &mut dyn Random) -> String {
        let random_index = random_int_from_range(rng, 0.0, self.count as f64 - 1.0);
        let mut running = 0f64;
        for (c, n) in &self.chars {
            running += *n as f64;
            if running > random_index {
                return c.clone();
            }
        }
        self.chars.first().map(|(c, _)| c.clone()).unwrap_or_default()
    }
}

const PREFIX_SIZE: usize = 2;

/// `s.slice(-2)` on UTF-16 units.
fn last_units(s: &[u16]) -> Vec<u16> {
    s[s.len().saturating_sub(PREFIX_SIZE)..].to_vec()
}

/// `PseudolangWordGenerator`. Prefixes are UTF-16 unit sequences because
/// upstream slices them by unit (an astral character can be cut in half).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PseudolangWordGenerator {
    pub words: Vec<String>,
    pub ngrams: HashMap<Vec<u16>, CharDistribution>,
}

impl PseudolangWordGenerator {
    pub fn new(words: Vec<String>) -> Self {
        let mut ngrams: HashMap<Vec<u16>, CharDistribution> = HashMap::new();
        for word in &words {
            let word = format!("{word} ");
            let mut prefix: Vec<u16> = Vec::new();
            for c in word.chars() {
                let cs = c.to_string();
                ngrams.entry(prefix.clone()).or_default().add_char(&cs);
                prefix.extend(utf16(&cs));
                prefix = last_units(&prefix);
            }
        }
        Self { words, ngrams }
    }

    /// `randomWord()` (ignores the frequency mode, like upstream's override).
    ///
    /// Upstream loops forever when built from an empty word list; here that
    /// returns `None` instead.
    pub fn random_word(&self, rng: &mut dyn Random) -> Option<String> {
        if self.ngrams.is_empty() {
            return None;
        }
        let mut word: Vec<u16> = Vec::new();
        loop {
            let prefix = last_units(&word);
            let Some(dist) = self.ngrams.get(&prefix) else {
                word.clear();
                continue;
            };
            let next = dist.random_char(rng);
            if next == " " {
                break;
            }
            word.extend(utf16(&next));
        }
        Some(String::from_utf16_lossy(&word))
    }
}
