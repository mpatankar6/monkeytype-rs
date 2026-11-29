//! Port of the parts of `frontend/src/ts/utils/strings.ts` the test engine uses.

const SPACE_CODE_POINTS: [u32; 14] = [
    0x0020, // Regular space (spacebar)
    0x2002, // En space (Option+Space on Mac)
    0x2003, // Em space (Option+Shift+Space on Mac)
    0x2009, // Thin space (various input methods)
    0x3000, // Ideographic space (CJK input methods)
    0x00a0, // Non-breaking space (Alt+0160 on Windows, Option+Space on Mac)
    0x1680, // Ogham space mark
    0x202f, // Narrow no-break space
    0xfeff, // Zero width no-break space
    0x2007, // Figure space
    0x2008, // Punctuation space
    0x2004, // Three-per-em space
    0x200a, // Hair space
    0x200b, // Zero width space
];

/// `isSpace`: true only for a string that is exactly one UTF-16 unit long and
/// is one of the typable space characters.
pub fn is_space(s: &str) -> bool {
    let mut units = s.encode_utf16();
    match (units.next(), units.next()) {
        (Some(u), None) => SPACE_CODE_POINTS.contains(&(u as u32)),
        _ => false,
    }
}

/// `isSpace` for a single code point.
pub fn is_space_char(c: char) -> bool {
    (c as u32) <= 0xFFFF && SPACE_CODE_POINTS.contains(&(c as u32))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CharCounts {
    pub all_correct: u32,
    pub correct_word: u32,
    pub incorrect: u32,
    pub extra: u32,
    pub missed: u32,
}

impl std::ops::AddAssign for CharCounts {
    fn add_assign(&mut self, o: Self) {
        self.all_correct += o.all_correct;
        self.correct_word += o.correct_word;
        self.incorrect += o.incorrect;
        self.extra += o.extra;
        self.missed += o.missed;
    }
}

/// `countChars`. Compares UTF-16 units index by index, as upstream does.
pub fn count_chars(input_word: &str, target_word: &str, credit_partial: bool) -> CharCounts {
    let input = crate::js::utf16(input_word);
    let target = crate::js::utf16(target_word);
    const SPACE: u16 = b' ' as u16;

    let word_correct = input == target;
    let word_partially_correct = target.starts_with(&input);
    let input_has_space = input.contains(&SPACE);

    let mut c = CharCounts::default();
    for i in 0..input.len().max(target.len()) {
        let input_char = input.get(i).copied();
        let target_char = target.get(i).copied();

        if input_char == target_char {
            if target_char == Some(SPACE) && !word_correct {
                c.extra += 1;
            } else {
                c.all_correct += 1;
            }
            if word_correct || (credit_partial && word_partially_correct) {
                c.correct_word += 1;
            }
        } else if input_char.is_none() {
            // missed char
            if !credit_partial {
                c.missed += 1;
            }
        } else if target_char.is_none()
            || (target_char == Some(SPACE) && input_char != Some(SPACE) && !input_has_space)
        {
            // extra char (past target, or typed in place of word-ending space)
            c.extra += 1;
        } else {
            c.incorrect += 1;
        }
    }
    c
}

/// `CHAR_EQUIVALENCE_SETS` (code points copied from upstream; the first set
/// lists U+1FBD twice upstream, which a `Set` collapses).
const CHAR_EQUIVALENCE_SETS: &[&[char]] = &[
    &['\u{2019}', '\u{2018}', '\u{0027}', '\u{02BC}', '\u{05F3}', '\u{02BB}', '\u{1FBD}'],
    &['\u{0022}', '\u{201D}', '\u{201C}', '\u{201E}'],
    &['\u{2013}', '\u{2014}', '\u{002D}', '\u{2010}', '\u{2011}'],
    &['\u{002C}', '\u{201A}'],
];

/// `LANGUAGE_EQUIVALENCE_SETS`, keyed by language without size suffix.
const LANGUAGE_EQUIVALENCE_SETS: &[(&str, &[char])] = &[("russian", &['\u{0451}', '\u{0435}', '\u{0065}'])];

fn single_char(s: &str) -> Option<char> {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// `areCharactersVisuallyEqual(char1, char2, language?)`.
pub fn are_characters_visually_equal(char1: &str, char2: &str, language: Option<&str>) -> bool {
    if char1 == char2 {
        return true;
    }
    if (char1 == " " || char2 == " ") && is_space(char1) && is_space(char2) {
        return true;
    }
    // `Set.has` matches whole strings, so only single characters can match
    let (Some(a), Some(b)) = (single_char(char1), single_char(char2)) else { return false };
    if CHAR_EQUIVALENCE_SETS.iter().any(|set| set.contains(&a) && set.contains(&b)) {
        return true;
    }
    if let Some(lang) = language {
        let lang = crate::text::remove_language_size(lang);
        if let Some((_, set)) = LANGUAGE_EQUIVALENCE_SETS.iter().find(|(l, _)| *l == lang) {
            if set.contains(&a) && set.contains(&b) {
                return true;
            }
        }
    }
    false
}

/// `whorf(speed, wordlen)` from `utils/misc.ts`: the flex min-burst threshold.
pub fn whorf(speed: f64, wordlen: f64) -> f64 {
    speed.min((speed * 1.03f64.powf(-2.0 * (wordlen - 3.0))).floor())
}

/// `encodeURIComponent`: everything but `A-Z a-z 0-9 - _ . ! ~ * ' ( )`
/// as UTF-8 percent escapes.
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `decodeURIComponent`, keeping malformed escapes as they are.
pub fn decode_uri_component(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}


#[cfg(test)]
mod uri_tests {
    use super::*;

    #[test]
    fn uri_components_round_trip() {
        assert_eq!(encode_uri_component("english 1k"), "english%201k");
        assert_eq!(encode_uri_component("a&b=c/é"), "a%26b%3Dc%2F%C3%A9");
        assert_eq!(encode_uri_component("it's(ok)!"), "it's(ok)!");
        assert_eq!(decode_uri_component("a%26b%3Dc%2F%C3%A9"), "a&b=c/é");
        assert_eq!(decode_uri_component("100%"), "100%");
    }
}
