//! Port of `frontend/src/ts/test/english-punctuation.ts`: swaps words like
//! "is" for contractions like "isn't" when punctuation is on.

use crate::{
    random::{random_element, Random},
    text::{ascii_ci_eq, capitalize_first_letter_of_each_word, split_non_word_ends},
};

const PAIRS: &[(&str, &[&str])] = &[
    ("are", &["aren't"]),
    ("can", &["can't"]),
    ("could", &["couldn't"]),
    ("did", &["didn't"]),
    ("does", &["doesn't"]),
    ("do", &["don't"]),
    ("had", &["hadn't"]),
    ("has", &["hasn't"]),
    ("have", &["haven't"]),
    ("is", &["isn't"]),
    ("it", &["it's", "it'll"]),
    ("i", &["i'm", "i'll", "i've", "i'd"]),
    ("you", &["you'll", "you're", "you've", "you'd"]),
    ("that", &["that's", "that'll", "that'd"]),
    ("must", &["mustn't", "must've"]),
    ("there", &["there's", "there'll", "there'd"]),
    ("he", &["he's", "he'll", "he'd"]),
    ("she", &["she's", "she'll", "she'd"]),
    ("we", &["we're", "we'll", "we'd"]),
    ("they", &["they're", "they'll", "they'd"]),
    ("should", &["shouldn't", "should've"]),
    ("was", &["wasn't"]),
    ("were", &["weren't"]),
    ("will", &["won't"]),
    ("would", &["wouldn't", "would've"]),
    ("going", &["goin'"]),
];

/// The first pair whose word matches `^\W*word\W*$` (case-insensitive).
fn find_pair(word: &str) -> Option<&'static (&'static str, &'static [&'static str])> {
    let (_, middle, _) = split_non_word_ends(word);
    PAIRS.iter().find(|(w, _)| ascii_ci_eq(&middle, w))
}

/// `check`.
pub fn check(word: &str) -> bool {
    find_pair(word).is_some()
}

/// `replace`.
pub fn replace(word: &str, rng: &mut dyn Random) -> String {
    let Some((_, replacements)) = find_pair(word) else { return word.to_string() };
    let random_replacement = *random_element(rng, replacements).expect("replacement lists are non-empty");

    let (lead, middle, trail) = split_non_word_ends(word);
    let matched = String::from_utf16_lossy(&middle);
    let first: String = matched.chars().next().map(String::from).unwrap_or_default();

    let replaced = if first == first.to_uppercase() {
        if should_whole_replacement_word_be_capitalised(&matched) {
            random_replacement.to_uppercase()
        } else {
            capitalize_first_letter_of_each_word(random_replacement)
        }
    } else {
        random_replacement.to_string()
    };

    format!("{}{}{}", String::from_utf16_lossy(&lead), replaced, String::from_utf16_lossy(&trail))
}

fn should_whole_replacement_word_be_capitalised(word: &str) -> bool {
    if word == "I" {
        return false;
    }
    word == word.to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_words() {
        assert!(check("is"));
        assert!(check("\"Is,"));
        assert!(check("I"));
        assert!(!check("island"));
        assert!(!check("ıs")); // dotless i does not fold to i
    }

    #[test]
    fn replaces_with_case() {
        let mut first = || 0.0;
        assert_eq!(replace("is", &mut first), "isn't");
        assert_eq!(replace("Is.", &mut first), "Isn't.");
        assert_eq!(replace("IS", &mut first), "ISN'T");
        assert_eq!(replace("I", &mut first), "I'm");
        assert_eq!(replace("(you)", &mut first), "(you'll)");
    }
}
