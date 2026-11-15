//! Port of `frontend/src/ts/test/test-words.ts`: the words of the current test.

use crate::direction::{get_word_direction, reverse_direction, Direction};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitChar {
    Space,
    Newline,
    None,
}

impl CommitChar {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Space => " ",
            Self::Newline => "\n",
            Self::None => "",
        }
    }

    /// `commitCharsToDisplay`: only a newline is shown as part of the word.
    fn displayed(self) -> &'static str {
        match self {
            Self::Newline => "\n",
            _ => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub text_with_commit: String,
    pub commit: CommitChar,
    pub display: String,
    /// Language fallback and reversal already applied.
    pub direction: Direction,
    pub section_index: usize,
}

/// Direction settings of the current test (`isLanguageRightToLeft`, `isDirectionReversed`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DirectionContext {
    pub language_rtl: bool,
    pub reversed: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Words {
    list: Vec<Word>,
}

/// `text.replace(/[.?!":\-,]/g, "").toLowerCase()`.
pub fn raw_text(text: &str) -> String {
    text.chars().filter(|c| !matches!(c, '.' | '?' | '!' | '"' | ':' | '-' | ',')).collect::<String>().to_lowercase()
}

impl Words {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// `get()`: all words.
    pub fn all(&self) -> &[Word] {
        &self.list
    }

    /// `get(i)`.
    pub fn get(&self, i: usize) -> Option<&Word> {
        self.list.get(i)
    }

    /// `get(i, true)`: punctuation stripped and lowercased.
    pub fn get_raw(&self, i: usize) -> Option<Word> {
        let word = self.list.get(i)?;
        let text = raw_text(&word.text);
        Some(Word {
            text_with_commit: format!("{text}{}", word.commit.as_str()),
            display: format!("{text}{}", word.commit.displayed()),
            text,
            commit: word.commit,
            direction: word.direction,
            section_index: word.section_index,
        })
    }

    /// `getCurrent()`.
    pub fn current(&self, active_word_index: usize) -> Option<&Word> {
        self.list.get(active_word_index)
    }

    /// `push`: splits a trailing space/newline off as the commit character.
    pub fn push(&mut self, word: &str, section_index: usize, dir: DirectionContext) -> &Word {
        let (text, commit) = if let Some(t) = word.strip_suffix(' ') {
            (t, CommitChar::Space)
        } else if let Some(t) = word.strip_suffix('\n') {
            (t, CommitChar::Newline)
        } else {
            (word, CommitChar::None)
        };
        let fallback = if dir.language_rtl { Direction::Rtl } else { Direction::Ltr };
        let mut direction = get_word_direction(text, fallback);
        if dir.reversed {
            direction = reverse_direction(direction);
        }
        self.list.push(Word {
            text: text.to_string(),
            text_with_commit: format!("{text}{}", commit.as_str()),
            commit,
            display: format!("{text}{}", commit.displayed()),
            direction,
            section_index,
        });
        self.list.last().expect("just pushed")
    }

    pub fn reset(&mut self) {
        self.list.clear();
    }

    /// `removeCommitCharacterFromLastWord`.
    pub fn remove_commit_character_from_last_word(&mut self) {
        let Some(last) = self.list.last_mut() else { return };
        if last.text.is_empty() {
            return;
        }
        if matches!(last.commit, CommitChar::Space | CommitChar::Newline) {
            last.commit = CommitChar::None;
            last.text_with_commit = last.text.clone();
            last.display = last.text.clone();
        }
    }
}
