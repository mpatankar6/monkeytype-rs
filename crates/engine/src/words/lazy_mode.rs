//! Port of `frontend/src/ts/test/lazy-mode.ts`.

use std::{collections::HashMap, sync::LazyLock};

use crate::{js::utf16, text::upper_unit};

/// `[accented characters, replacement]` rules.
pub type Accents = Vec<(String, String)>;

// generated from upstream lazy-mode.ts; escapes keep combining marks exact
const ACCENTS: &[(&str, &str)] = &[
    ("\u{E1}\u{E0}\u{E2}\u{E4}\u{E5}\u{E3}\u{105}\u{105}\u{301}\u{101}\u{105}\u{304}\u{103}", "a"),
    ("\u{E9}\u{E8}\u{EA}\u{EB}\u{1EBD}\u{119}\u{119}\u{301}\u{113}\u{119}\u{304}\u{117}\u{11B}", "e"),
    ("\u{ED}\u{EC}\u{EE}\u{EF}\u{129}\u{12F}\u{12F}\u{301}\u{12B}\u{12F}\u{304}\u{131}", "i"),
    ("\u{F3}\u{F2}\u{F4}\u{F6}\u{F8}\u{F5}\u{F3}\u{14D}\u{1EB}\u{1EB}\u{301}\u{1ED}\u{151}", "o"),
    ("\u{FA}\u{F9}\u{FB}\u{FC}\u{16D}\u{169}\u{FA}\u{16B}\u{16F}\u{171}", "u"),
    ("\u{144}\u{148}", "n"),
    ("\u{E7}\u{109}\u{10D}\u{107}", "c"),
    ("\u{159}\u{155}\u{1E5B}", "r"),
    ("\u{10F}\u{111}\u{1E0D}", "d"),
    ("\u{165}\u{21B}\u{1E6D}", "t"),
    ("\u{1E43}", "m"),
    ("\u{E6}", "ae"),
    ("\u{153}", "oe"),
    ("\u{1E85}\u{175}", "w"),
    ("\u{11D}\u{11F}g\u{303}", "g"),
    ("\u{125}", "h"),
    ("\u{135}", "j"),
    ("\u{144}\u{1E47}\u{1E45}", "n"),
    ("\u{15D}\u{15B}\u{161}\u{219}\u{15F}\u{1E63}", "s"),
    ("\u{DF}", "ss"),
    ("\u{17C}\u{17A}\u{17E}", "z"),
    ("\u{FF}\u{1EF9}\u{FD}\u{FF}\u{177}", "y"),
    ("\u{142}\u{13E}\u{13A}", "l"),
    ("\u{623}\u{625}\u{622}", "\u{627}"),
    ("\u{64E}", ""),
    ("\u{64F}", ""),
    ("\u{650}", ""),
    ("\u{652}", ""),
    ("\u{64B}", ""),
    ("\u{64C}", ""),
    ("\u{64D}", ""),
    ("\u{651}", ""),
    ("\u{451}", "\u{435}"),
    ("\u{3AC}", "\u{3B1}"),
    ("\u{3AD}", "\u{3B5}"),
    ("\u{3AF}", "\u{3B9}"),
    ("\u{3CD}", "\u{3C5}"),
    ("\u{3CC}", "\u{3BF}"),
    ("\u{3AE}", "\u{3B7}"),
    ("\u{3CE}", "\u{3C9}"),
    ("\u{FE}", "th"),
];

/// `new Map(accents.flatMap(rule => [...rule[0]].map(a => [a, rule[1]])))`:
/// keyed by code point, later rules overwrite earlier ones.
fn build_map<'a>(rules: impl Iterator<Item = (&'a str, &'a str)>) -> HashMap<char, String> {
    let mut map = HashMap::new();
    for (accented, replacement) in rules {
        for c in accented.chars() {
            map.insert(c, replacement.to_string());
        }
    }
    map
}

static ACCENTS_MAP: LazyLock<HashMap<char, String>> = LazyLock::new(|| build_map(ACCENTS.iter().copied()));

/// The first UTF-16 unit of `slice.toLowerCase()`, as a char if it is one.
fn first_lower_unit(slice: &[u16]) -> Option<char> {
    let first = *slice.first()?;
    // a lone surrogate cannot be an accent key, so no lookup can match it
    let c = char::from_u32(first as u32)?;
    let lower: String = c.to_lowercase().collect();
    let unit = *utf16(&lower).first()?;
    char::from_u32(unit as u32)
}

/// `replaceAccents`.
///
/// Upstream walks the word by UTF-16 unit, but computes each position's case
/// by pairing the word's code points with the uppercased word's UTF-16 units.
/// Both quirks are kept so results match for every input.
pub fn replace_accents(word: &str, additional_accents: Option<&Accents>) -> String {
    if word.is_empty() {
        return String::new();
    }
    let units = utf16(word);
    let uppercased = utf16(&word.to_uppercase());
    let cases: Vec<bool> = word
        .chars()
        .enumerate()
        .map(|(i, c)| {
            let mut buf = [0u16; 2];
            let cu = c.encode_utf16(&mut buf);
            cu.len() == 1 && uppercased.get(i) == Some(&cu[0])
        })
        .collect();

    let additional_map = additional_accents
        .map(|rules| build_map(rules.iter().map(|(a, b)| (a.as_str(), b.as_str()))))
        .unwrap_or_default();

    let mut out: Vec<u16> = Vec::new();
    // accent keys are single BMP code points, so upstream's offset never moves
    for index in 0..units.len() {
        let accent = first_lower_unit(&units[index..])
            .and_then(|k| additional_map.get(&k).or_else(|| ACCENTS_MAP.get(&k)));

        match accent {
            Some(replacement) => {
                for (j, ch) in utf16(replacement).into_iter().enumerate() {
                    let is_upper = cases.get(index + j).copied().unwrap_or(false);
                    if is_upper {
                        out.extend(upper_unit(ch));
                    } else {
                        out.push(ch);
                    }
                }
            }
            None => {
                let ch = units[index];
                if cases.get(index).copied().unwrap_or(false) {
                    out.extend(upper_unit(ch));
                } else {
                    out.push(ch);
                }
            }
        }
    }
    String::from_utf16_lossy(&out)
}

#[cfg(test)]
mod tests {
    use super::replace_accents;

    #[test]
    fn strips_accents_keeping_case() {
        assert_eq!(replace_accents("café", None), "cafe");
        assert_eq!(replace_accents("Ébène", None), "Ebene");
        assert_eq!(replace_accents("straße", None), "strasse");
        assert_eq!(replace_accents("ÆON", None), "AEON");
        assert_eq!(replace_accents("", None), "");
    }

    #[test]
    fn additional_accents_take_priority() {
        let extra = vec![("é".to_string(), "ee".to_string())];
        assert_eq!(replace_accents("café", Some(&extra)), "cafee");
    }
}
