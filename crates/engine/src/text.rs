//! String helpers from `frontend/src/ts/utils/strings.ts` and `misc.ts` used by
//! word generation, with JS semantics (UTF-16 indexing, ASCII-only `\w`).

use crate::js::utf16;

/// JS regex `\w` without the `u` flag: `[A-Za-z0-9_]`, tested per UTF-16 unit.
pub fn is_js_word_unit(u: u16) -> bool {
    u < 128 && ((u as u8).is_ascii_alphanumeric() || u == b'_' as u16)
}

/// Uppercase a single UTF-16 unit the way `"x".toUpperCase()` would.
/// A lone surrogate is returned unchanged.
pub fn upper_unit(u: u16) -> Vec<u16> {
    match char::from_u32(u as u32) {
        Some(c) => utf16(&c.to_uppercase().collect::<String>()),
        None => vec![u],
    }
}

/// `str.charAt(0).toUpperCase() + str.slice(1)`.
pub fn capitalize_first_letter(s: &str) -> String {
    let units = utf16(s);
    let Some(&first) = units.first() else { return String::new() };
    let mut out = upper_unit(first);
    out.extend_from_slice(&units[1..]);
    String::from_utf16_lossy(&out)
}

/// `capitalizeFirstLetterOfEachWord`: `split(/ +/)`, capitalize, `join(" ")`.
pub fn capitalize_first_letter_of_each_word(s: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ' ' {
            while chars.peek() == Some(&' ') {
                chars.next();
            }
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    parts.push(current);
    parts.iter().map(|p| capitalize_first_letter(p)).collect::<Vec<_>>().join(" ")
}

/// `getLastChar` as a UTF-16 unit: `word.charAt(word.length - 1)`.
/// `None` stands for both an empty word and an absent one; upstream treats
/// `""` and `undefined` identically everywhere this is compared.
pub fn get_last_char(word: &str) -> Option<u16> {
    word.encode_utf16().last()
}

/// `removeLanguageSize`: `language.replace(/_\d*k$/g, "")`.
pub fn remove_language_size(language: &str) -> String {
    if let Some(rest) = language.strip_suffix('k') {
        let digits = rest.bytes().rev().take_while(u8::is_ascii_digit).count();
        let before = &rest[..rest.len() - digits];
        if let Some(base) = before.strip_suffix('_') {
            return base.to_string();
        }
    }
    language.to_string()
}

/// Splits `word` around its run of `\w` units: `(leading \W*, middle, trailing \W*)`.
/// The middle runs from the first to the last word unit (it may contain `\W`).
pub fn split_non_word_ends(word: &str) -> (Vec<u16>, Vec<u16>, Vec<u16>) {
    let u = utf16(word);
    let first = u.iter().position(|&x| is_js_word_unit(x));
    let last = u.iter().rposition(|&x| is_js_word_unit(x));
    match (first, last) {
        (Some(f), Some(l)) => (u[..f].to_vec(), u[f..=l].to_vec(), u[l + 1..].to_vec()),
        _ => (u, Vec::new(), Vec::new()),
    }
}

/// JS non-unicode case-insensitive equality of a UTF-16 run against an ASCII
/// pattern: only ASCII letters fold.
pub fn ascii_ci_eq(units: &[u16], pattern: &str) -> bool {
    let p = utf16(pattern);
    units.len() == p.len()
        && units.iter().zip(&p).all(|(&a, &b)| {
            let fold = |x: u16| if (b'a' as u16..=b'z' as u16).contains(&x) { x - 32 } else { x };
            fold(a) == fold(b)
        })
}

/// `convertNumberToArabic` and friends: map ASCII digits to another script.
fn convert_digits(num: &str, digits: [char; 10]) -> String {
    // upstream: `indic[parseInt(char)]`; a non-digit gives `indic[NaN]`, i.e.
    // undefined, which string concatenation renders as "undefined"
    num.chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => digits[d as usize].to_string(),
            None => "undefined".to_string(),
        })
        .collect()
}

pub fn convert_number_to_arabic(num: &str) -> String {
    convert_digits(num, ['٠', '١', '٢', '٣', '٤', '٥', '٦', '٧', '٨', '٩'])
}

pub fn convert_number_to_bangla(num: &str) -> String {
    convert_digits(num, ['০', '১', '২', '৩', '৪', '৫', '৬', '৭', '৮', '৯'])
}

pub fn convert_number_to_nepali(num: &str) -> String {
    convert_digits(num, ['०', '१', '२', '३', '४', '५', '६', '७', '८', '९'])
}

pub fn convert_number_to_hindi(num: &str) -> String {
    convert_digits(num, ['०', '१', '२', '३', '४', '५', '६', '७', '८', '९'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capitalize_each_word() {
        assert_eq!(capitalize_first_letter_of_each_word("hello  world"), "Hello World");
        assert_eq!(capitalize_first_letter_of_each_word(" a"), " A");
        assert_eq!(capitalize_first_letter_of_each_word(""), "");
        assert_eq!(capitalize_first_letter_of_each_word("ßa"), "SSa");
        assert_eq!(capitalize_first_letter_of_each_word("i'm"), "I'm");
    }

    #[test]
    fn language_size() {
        assert_eq!(remove_language_size("english_1k"), "english");
        assert_eq!(remove_language_size("english_450k"), "english");
        assert_eq!(remove_language_size("english"), "english");
        assert_eq!(remove_language_size("code_k"), "code");
        assert_eq!(remove_language_size("spanish_1k_x"), "spanish_1k_x");
    }

    #[test]
    fn non_word_ends() {
        let (a, m, b) = split_non_word_ends("\"it's,\"");
        assert_eq!(String::from_utf16_lossy(&a), "\"");
        assert_eq!(String::from_utf16_lossy(&m), "it's");
        assert_eq!(String::from_utf16_lossy(&b), ",\"");
    }

    #[test]
    fn digits() {
        assert_eq!(convert_number_to_arabic("1209"), "١٢٠٩");
    }
}
