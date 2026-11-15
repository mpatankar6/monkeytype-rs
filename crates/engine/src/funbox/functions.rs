//! Word-level funbox functions from `frontend/src/ts/test/funbox/funbox-functions.ts`:
//! every `alterText`, `punctuateWord` and `getWord` implementation, plus the
//! `FunboxFunctions` key table (which functions each funbox implements).

use crate::js::utf16;
use crate::random::{random_element, random_int_from_range, Random};
use crate::text::{
    capitalize_first_letter_of_each_word, convert_number_to_arabic, convert_number_to_nepali, upper_unit,
};
use crate::words::generator::get_numbers;

use super::generate::{address_to_cidr, compress_ipv6, get_morse};

/// The function names each funbox implements in `funbox-functions.ts`
/// (`Object.keys(list[name])`). Funboxes without an entry implement none.
pub const FUNCTIONS: &[(&str, &[&str])] = &[
    ("58008", &["getWord", "punctuateWord", "rememberSettings", "getEmulatedChar"]),
    ("simon_says", &["applyConfig", "rememberSettings"]),
    ("tts", &["applyConfig", "rememberSettings", "toggleScript"]),
    ("arrows", &["getWord", "rememberSettings", "getEmulatedChar"]),
    ("rAnDoMcAsE", &["alterText"]),
    ("sPoNgEcAsE", &["alterText"]),
    ("rot13", &["alterText"]),
    ("backwards", &["alterText"]),
    ("capitals", &["alterText"]),
    ("layout_mirror", &["applyConfig", "rememberSettings"]),
    ("layoutfluid", &["applyConfig", "rememberSettings", "handleSpace", "getResultContent"]),
    ("gibberish", &["getWord"]),
    ("ascii", &["getWord"]),
    ("specials", &["getWord"]),
    ("read_ahead_easy", &["rememberSettings", "handleKeydown"]),
    ("read_ahead", &["rememberSettings", "handleKeydown"]),
    ("read_ahead_hard", &["rememberSettings", "handleKeydown"]),
    ("memory", &["applyConfig", "rememberSettings", "start", "restart"]),
    ("nospace", &["rememberSettings"]),
    ("poetry", &["pullSection"]),
    ("wikipedia", &["pullSection"]),
    ("weakspot", &["getWord"]),
    ("pseudolang", &["withWords"]),
    ("IPv4", &["getWord", "punctuateWord", "rememberSettings"]),
    ("IPv6", &["getWord", "punctuateWord", "rememberSettings"]),
    ("binary", &["getWord"]),
    ("hexadecimal", &["getWord", "punctuateWord", "rememberSettings"]),
    ("zipf", &["getWordsFrequencyMode"]),
    ("ddoouubblleedd", &["alterText"]),
    ("instant_messaging", &["alterText"]),
    ("morse", &["alterText"]),
    ("underscore_spaces", &["alterText"]),
    ("ALL_CAPS", &["alterText"]),
    ("polyglot", &["withWords"]),
];

/// The functions `name` implements (`Object.keys(funbox.functions ?? {})`).
pub fn implemented_functions(name: &str) -> &'static [&'static str] {
    FUNCTIONS.iter().find(|(n, _)| *n == name).map(|(_, f)| *f).unwrap_or(&[])
}

fn lower_unit(u: u16) -> Vec<u16> {
    match char::from_u32(u as u32) {
        Some(c) => utf16(&c.to_lowercase().collect::<String>()),
        None => vec![u],
    }
}

/// `replaceCharAt(str, index, chr)` on UTF-16 units.
fn replace_char_at(units: &[u16], index: usize, chr: &str) -> Vec<u16> {
    if index + 1 > units.len() {
        return units.to_vec();
    }
    let mut out = units[..index].to_vec();
    out.extend(utf16(chr));
    out.extend_from_slice(&units[index + 1..]);
    out
}

// ---- alterText ----

/// `rAnDoMcAsE.alterText`: one `Math.random()` per code point.
pub fn random_case(word: &str, rng: &mut dyn Random) -> String {
    let mut out = String::new();
    for c in word.chars() {
        if rng.random() < 0.5 {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// `sPoNgEcAsE.alterText`: alternates per UTF-16 unit.
pub fn sponge_case(word: &str) -> String {
    let mut out: Vec<u16> = Vec::new();
    for (i, &u) in utf16(word).iter().enumerate() {
        if i % 2 == 0 {
            out.extend(lower_unit(u));
        } else {
            out.extend(upper_unit(u));
        }
    }
    String::from_utf16_lossy(&out)
}

/// `rot13.alterText`.
pub fn rot13(word: &str) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
    let mut out = String::new();
    for ch in word.chars() {
        let lower: String = ch.to_lowercase().collect();
        // alphabet.indexOf(lower): only a single a-z letter is found
        let index = match lower.as_bytes() {
            [b] if b.is_ascii_lowercase() => Some((b - b'a') as usize),
            _ => None,
        };
        let Some(index) = index else {
            out.push(ch);
            continue;
        };
        let rotated = ALPHABET[(index + 13) % 26] as char;
        let upper: String = ch.to_uppercase().collect();
        if upper == ch.to_string() {
            out.push(rotated.to_ascii_uppercase());
        } else {
            out.push(rotated);
        }
    }
    out
}

/// `backwards.alterText`: `word.split("").reverse().join("")`.
///
/// JS reverses UTF-16 units, which splits surrogate pairs into lone
/// surrogates; a Rust `String` cannot hold those, so each becomes U+FFFD.
pub fn backwards(word: &str) -> String {
    let mut u = utf16(word);
    u.reverse();
    String::from_utf16_lossy(&u)
}

/// `capitals.alterText`.
pub fn capitals(word: &str) -> String {
    capitalize_first_letter_of_each_word(word)
}

/// `ddoouubblleedd.alterText`: `word.replace(/./gu, "$&$&")`.
pub fn ddoouubblleedd(word: &str) -> String {
    let mut out = String::new();
    for c in word.chars() {
        out.push(c);
        if !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            out.push(c);
        }
    }
    out
}

/// `instant_messaging.alterText`.
pub fn instant_messaging(word: &str) -> String {
    let mut w = word.to_lowercase();
    // .replace(/[.!?]$/g, "\n")
    if w.ends_with(['.', '!', '?']) {
        w.pop();
        w.push('\n');
    }
    // .replace(/[().'"]/g, "")
    w.retain(|c| !matches!(c, '(' | ')' | '.' | '\'' | '"'));
    // .replace(/\n+/g, "\n")
    let mut out = String::new();
    for c in w.chars() {
        if c == '\n' && out.ends_with('\n') {
            continue;
        }
        out.push(c);
    }
    out
}

/// `morse.alterText`.
pub fn morse(word: &str) -> String {
    get_morse(word)
}

/// `underscore_spaces.alterText`.
pub fn underscore_spaces(word: &str, word_index: usize, limit: i64) -> String {
    if word_index as i64 == limit - 1 {
        return word.to_string();
    }
    format!("{word}_")
}

/// `ALL_CAPS.alterText`.
pub fn all_caps(word: &str) -> String {
    word.to_uppercase()
}

/// Applies the `alterText` of funbox `name`. `None` if it has none.
pub fn alter_text_for(
    name: &str,
    word: &str,
    word_index: usize,
    words_bound: i64,
    rng: &mut dyn Random,
) -> Option<String> {
    Some(match name {
        "rAnDoMcAsE" => random_case(word, rng),
        "sPoNgEcAsE" => sponge_case(word),
        "rot13" => rot13(word),
        "backwards" => backwards(word),
        "capitals" => capitals(word),
        "ddoouubblleedd" => ddoouubblleedd(word),
        "instant_messaging" => instant_messaging(word),
        "morse" => morse(word),
        "underscore_spaces" => underscore_spaces(word, word_index, words_bound),
        "ALL_CAPS" => all_caps(word),
        _ => return None,
    })
}

// ---- punctuateWord ----

/// `58008.punctuateWord`.
pub fn punctuate_58008(word: &str, rng: &mut dyn Random) -> String {
    let mut w = utf16(word);
    if w.len() > 3 {
        if rng.random() < 0.5 {
            let i = random_int_from_range(rng, 1.0, w.len() as f64 - 2.0) as usize;
            w = replace_char_at(&w, i, ".");
        }
        if rng.random() < 0.75 {
            let index = random_int_from_range(rng, 1.0, w.len() as f64 - 2.0) as usize;
            let dot = b'.' as u16;
            if w.get(index - 1) != Some(&dot) && w.get(index + 1) != Some(&dot) && w.get(index + 1) != Some(&(b'0' as u16))
            {
                let special = random_element(rng, &["/", "*", "-", "+"]).copied().unwrap_or("undefined");
                w = replace_char_at(&w, index, special);
            }
        }
    }
    String::from_utf16_lossy(&w)
}

/// `IPv4.punctuateWord`.
pub fn punctuate_ipv4(word: &str, rng: &mut dyn Random) -> String {
    if rng.random() < 0.25 {
        return address_to_cidr(word, rng);
    }
    word.to_string()
}

/// `IPv6.punctuateWord`.
pub fn punctuate_ipv6(word: &str, rng: &mut dyn Random) -> String {
    let mut w = word.to_string();
    if rng.random() < 0.25 {
        w = address_to_cidr(word, rng);
    }
    if w.contains(':') {
        w = compress_ipv6(&w);
    }
    w
}

/// `hexadecimal.punctuateWord`.
pub fn punctuate_hexadecimal(word: &str) -> String {
    format!("0x{word}")
}

/// Applies the `punctuateWord` of funbox `name`. `None` if it has none.
pub fn punctuate_word_for(name: &str, word: &str, rng: &mut dyn Random) -> Option<String> {
    Some(match name {
        "58008" => punctuate_58008(word, rng),
        "IPv4" => punctuate_ipv4(word, rng),
        "IPv6" => punctuate_ipv6(word, rng),
        "hexadecimal" => punctuate_hexadecimal(word),
        _ => return None,
    })
}

// ---- getWord (the language-dependent one) ----

/// `58008.getWord`, given `Config.language`.
pub fn get_word_58008(language: &str, rng: &mut dyn Random) -> String {
    let num = get_numbers(7, rng);
    if language.starts_with("kurdish") {
        convert_number_to_arabic(&num)
    } else if language.starts_with("nepali") {
        convert_number_to_nepali(&num)
    } else {
        num
    }
}

// ---- getEmulatedChar ----

/// `getEmulatedChar(event)` of funbox `name`, given `event.key`.
/// `None` is upstream's `null` (also when the funbox has no such function).
pub fn get_emulated_char(name: &str, key: &str) -> Option<&'static str> {
    match name {
        "58008" => (key == "Enter").then_some(" "),
        "arrows" => match key {
            "a" | "ArrowLeft" | "j" => Some("←"),
            "s" | "ArrowDown" | "k" => Some("↓"),
            "w" | "ArrowUp" | "i" => Some("↑"),
            "d" | "ArrowRight" | "l" => Some("→"),
            _ => None,
        },
        _ => None,
    }
}
