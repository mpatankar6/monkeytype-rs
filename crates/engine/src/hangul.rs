//! Port of `Hangul.disassemble(str).join("")` and `Hangul.assemble(array)`
//! from hangul-js 0.2.6 (MIT, Jaemin Jo), which upstream uses to compare
//! Korean input jamo by jamo and to rebuild syllables from typed jamo.

const CHO: [&str; 19] = [
    "ㄱ", "ㄲ", "ㄴ", "ㄷ", "ㄸ", "ㄹ", "ㅁ", "ㅂ", "ㅃ", "ㅅ", "ㅆ", "ㅇ", "ㅈ", "ㅉ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ",
];
const JUNG: [&str; 21] = [
    "ㅏ", "ㅐ", "ㅑ", "ㅒ", "ㅓ", "ㅔ", "ㅕ", "ㅖ", "ㅗ", "ㅗㅏ", "ㅗㅐ", "ㅗㅣ", "ㅛ", "ㅜ", "ㅜㅓ", "ㅜㅔ", "ㅜㅣ",
    "ㅠ", "ㅡ", "ㅡㅣ", "ㅣ",
];
const JONG: [&str; 28] = [
    "", "ㄱ", "ㄲ", "ㄱㅅ", "ㄴ", "ㄴㅈ", "ㄴㅎ", "ㄷ", "ㄹ", "ㄹㄱ", "ㄹㅁ", "ㄹㅂ", "ㄹㅅ", "ㄹㅌ", "ㄹㅍ", "ㄹㅎ",
    "ㅁ", "ㅂ", "ㅂㅅ", "ㅅ", "ㅆ", "ㅇ", "ㅈ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ",
];
const CONSONANTS: [char; 30] = [
    'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ', 'ㅀ', 'ㅁ', 'ㅂ', 'ㅃ',
    'ㅄ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];
const COMPLETE_CHO: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];
const COMPLETE_JUNG: [char; 21] = [
    'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ', 'ㅟ', 'ㅠ', 'ㅡ',
    'ㅢ', 'ㅣ',
];
const COMPLETE_JONG: [char; 27] = [
    'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ', 'ㅀ', 'ㅁ', 'ㅂ', 'ㅄ', 'ㅅ',
    'ㅆ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];

/// `Hangul.disassemble(s).join("")`.
pub fn disassemble(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for c in s.chars() {
        let code = c as u32;
        if (0xAC00..=0xD7A3).contains(&code) {
            let code = code - 0xAC00;
            let jong = (code % 28) as usize;
            let jung = ((code - jong as u32) / 28 % 21) as usize;
            let cho = ((code - jong as u32) / 28 / 21) as usize;
            out.push_str(CHO[cho]);
            out.push_str(JUNG[jung]);
            out.push_str(JONG[jong]);
        } else if code == 0 {
            // upstream's lookup tables are seeded with { 0: 0 }, so NUL is
            // treated as the first initial consonant
            out.push_str(CHO[0]);
        } else if CONSONANTS.contains(&c) {
            if let Some(i) = COMPLETE_CHO.iter().position(|&x| x == c) {
                out.push_str(CHO[i]);
            } else if let Some(i) = COMPLETE_JONG.iter().position(|&x| x == c) {
                // COMPLETE_JONG upstream starts with '' at index 0
                out.push_str(JONG[i + 1]);
            }
        } else if let Some(i) = COMPLETE_JUNG.iter().position(|&x| x == c) {
            out.push_str(JUNG[i]);
        } else {
            out.push(c);
        }
    }
    out
}

const COMPLEX_CONSONANTS: [(char, char, char); 11] = [
    ('ㄱ', 'ㅅ', 'ㄳ'),
    ('ㄴ', 'ㅈ', 'ㄵ'),
    ('ㄴ', 'ㅎ', 'ㄶ'),
    ('ㄹ', 'ㄱ', 'ㄺ'),
    ('ㄹ', 'ㅁ', 'ㄻ'),
    ('ㄹ', 'ㅂ', 'ㄼ'),
    ('ㄹ', 'ㅅ', 'ㄽ'),
    ('ㄹ', 'ㅌ', 'ㄾ'),
    ('ㄹ', 'ㅍ', 'ㄿ'),
    ('ㄹ', 'ㅎ', 'ㅀ'),
    ('ㅂ', 'ㅅ', 'ㅄ'),
];
const COMPLEX_VOWELS: [(char, char, char); 7] = [
    ('ㅗ', 'ㅏ', 'ㅘ'),
    ('ㅗ', 'ㅐ', 'ㅙ'),
    ('ㅗ', 'ㅣ', 'ㅚ'),
    ('ㅜ', 'ㅓ', 'ㅝ'),
    ('ㅜ', 'ㅔ', 'ㅞ'),
    ('ㅜ', 'ㅣ', 'ㅟ'),
    ('ㅡ', 'ㅣ', 'ㅢ'),
];
const HANGUL_OFFSET: u32 = 0xAC00;

/// The JS values that flow through upstream's `assemble`: a UTF-16 code unit
/// (`charCodeAt(0)` / a joined jamo code), `NaN` (`"".charCodeAt(0)`, and the
/// initial `undefined` of `previous_code`/`cho`/`jung1`, which behave the
/// same in every place they are used), or `false` (a failed
/// `_isJungJoinable`/`_isJongJoinable`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Js {
    Code(u16),
    NaN,
    False,
}

/// `s.charCodeAt(0)`.
fn char_code_at0(s: &str) -> Js {
    s.encode_utf16().next().map_or(Js::NaN, Js::Code)
}

/// `HASH[v]` for a hash built by `_makeHash(table)`, i.e. seeded with
/// `{0: 0}`. `offset` is 1 for COMPLETE_JONG, whose upstream index 0 is the
/// (skipped) empty string. Keys `NaN` / `false` are never present.
fn make_hash_lookup(table: &[char], offset: u32, v: Js) -> Option<u32> {
    match v {
        Js::Code(0) => Some(0),
        Js::Code(c) => table
            .iter()
            .position(|&x| x as u32 == c as u32)
            .map(|i| i as u32 + offset),
        Js::NaN | Js::False => None,
    }
}

fn cho_hash(v: Js) -> Option<u32> {
    make_hash_lookup(&COMPLETE_CHO, 0, v)
}
fn jung_hash(v: Js) -> Option<u32> {
    make_hash_lookup(&COMPLETE_JUNG, 0, v)
}
fn jong_hash(v: Js) -> Option<u32> {
    make_hash_lookup(&COMPLETE_JONG, 1, v)
}
fn is_cho(v: Js) -> bool {
    cho_hash(v).is_some()
}
fn is_jung(v: Js) -> bool {
    jung_hash(v).is_some()
}
fn is_jong(v: Js) -> bool {
    jong_hash(v).is_some()
}

/// `_isJungJoinable` / `_isJongJoinable`: the joined code, or `false`.
fn joinable(table: &[(char, char, char)], a: Js, b: Js) -> Js {
    if let (Js::Code(a), Js::Code(b)) = (a, b) {
        for &(x, y, z) in table {
            if x as u32 == a as u32 && y as u32 == b as u32 {
                return Js::Code(z as u16);
            }
        }
    }
    Js::False
}
fn is_jung_joinable(a: Js, b: Js) -> Js {
    joinable(&COMPLEX_VOWELS, a, b)
}
fn is_jong_joinable(a: Js, b: Js) -> Js {
    joinable(&COMPLEX_CONSONANTS, a, b)
}
fn truthy(v: Js) -> bool {
    // joined codes are never 0, so only `false` is falsy here
    !matches!(v, Js::False | Js::NaN | Js::Code(0))
}

fn push_code_unit(out: &mut String, unit: u32) {
    // Every unit reaching here is 0, a jamo from the tables, or a composed
    // syllable <= 0xD7A3, so it is never a surrogate.
    out.push(char::from_u32(unit & 0xFFFF).unwrap_or('\0'));
}

/// `String.fromCharCode(v)`: `NaN` and `false` both become U+0000.
fn from_char_code(v: Js) -> String {
    let mut s = String::new();
    match v {
        Js::Code(c) => push_code_unit(&mut s, c as u32),
        Js::NaN | Js::False => s.push('\0'),
    }
    s
}

/// `String.fromCharCode((CHO_HASH[cho] * 21 + JUNG_HASH[jung]) * 28
/// + JONG_HASH[jong] + HANGUL_OFFSET)`; any `undefined` lookup makes the
/// whole expression `NaN`, i.e. U+0000.
fn compose(cho: Option<u32>, jung: Option<u32>, jong: Option<u32>) -> String {
    let mut s = String::new();
    match (cho, jung, jong) {
        (Some(c), Some(j), Some(t)) => push_code_unit(&mut s, (c * 21 + j) * 28 + t + HANGUL_OFFSET),
        _ => s.push('\0'),
    }
    s
}

struct Assembler<'a> {
    array: &'a [String],
    result: String,
    complete_index: isize,
    jong_joined: bool,
}

impl Assembler<'_> {
    /// `array[k]`. Upstream would throw on `undefined.charCodeAt` if `k` were
    /// out of range, but every access in `_makeHangul` is guarded by
    /// `complete_index + step <= index < array.length`, so this cannot
    /// happen; we nevertheless fall back to `""` (code `NaN`) instead of
    /// panicking.
    fn elem(&self, k: isize) -> &str {
        usize::try_from(k)
            .ok()
            .and_then(|k| self.array.get(k))
            .map_or("", String::as_str)
    }

    fn code(&self, k: isize) -> Js {
        char_code_at0(self.elem(k))
    }

    /// `_makeHangul(index)`: greedily turn `complete_index + 1 ..= index`
    /// into one output piece.
    fn make_hangul(&mut self, index: isize) {
        let ci = self.complete_index;
        let mut cho = Js::NaN;
        let mut jung1 = Js::NaN;
        let mut jong1 = Js::Code(0);
        let mut hangul = String::new();

        self.jong_joined = false;
        if ci + 1 > index {
            return;
        }
        let mut step: isize = 1;
        loop {
            let k = ci + step;
            match step {
                1 => {
                    cho = self.code(k);
                    if is_jung(cho) {
                        let next_is_jung = ci + step < index && {
                            jung1 = self.code(k + 1);
                            is_jung(jung1)
                        };
                        if next_is_jung {
                            // not joinable => fromCharCode(false) => "\0",
                            // and the second vowel is dropped
                            let s = from_char_code(is_jung_joinable(cho, jung1));
                            self.result.push_str(&s);
                        } else {
                            let s = self.elem(k).to_owned();
                            self.result.push_str(&s);
                        }
                        self.complete_index = index;
                        return;
                    } else if !is_cho(cho) {
                        let s = self.elem(k).to_owned();
                        self.result.push_str(&s);
                        self.complete_index = index;
                        return;
                    }
                    hangul = self.elem(k).to_owned();
                }
                2 => {
                    jung1 = self.code(k);
                    if is_cho(jung1) {
                        cho = is_jong_joinable(cho, jung1);
                        hangul = from_char_code(cho);
                        self.result.push_str(&hangul);
                        self.complete_index = index;
                        return;
                    } else {
                        hangul = compose(cho_hash(cho), jung_hash(jung1), Some(0));
                    }
                }
                3 => {
                    let jung2 = self.code(k);
                    let joined = is_jung_joinable(jung1, jung2);
                    if truthy(joined) {
                        jung1 = joined;
                    } else {
                        jong1 = jung2;
                    }
                    hangul = compose(cho_hash(cho), jung_hash(jung1), jong_hash(jong1));
                }
                4 => {
                    let jong2 = self.code(k);
                    let joined = is_jong_joinable(jong1, jong2);
                    if truthy(joined) {
                        jong1 = joined;
                    } else {
                        jong1 = jong2;
                    }
                    hangul = compose(cho_hash(cho), jung_hash(jung1), jong_hash(jong1));
                }
                5 => {
                    let jong2 = self.code(k);
                    jong1 = is_jong_joinable(jong1, jong2);
                    hangul = compose(cho_hash(cho), jung_hash(jung1), jong_hash(jong1));
                }
                // Upstream has no branch for step > 5: `hangul` is kept and
                // the extra elements are silently swallowed. (The stage
                // machine never asks for spans that long, but mirror it.)
                _ => {}
            }

            if ci + step >= index {
                self.result.push_str(&hangul);
                self.complete_index = index;
                return;
            }
            step += 1;
        }
    }
}

/// `Hangul.assemble(array)` where `array` is an array of strings (normally
/// single jamo / characters). Only the first UTF-16 unit of each element is
/// inspected (`charCodeAt(0)`), but elements that are passed through are
/// copied whole, exactly as upstream.
pub fn assemble(jamo: &[String]) -> String {
    let mut a = Assembler { array: jamo, result: String::new(), complete_index: -1, jong_joined: false };
    let mut stage = 0u8;
    // `undefined` initially; it is only read in stages >= 1, which are always
    // entered after it has been assigned, and `undefined` behaves like NaN.
    let mut previous_code = Js::NaN;
    let length = jamo.len() as isize;

    let mut i: isize = 0;
    while i < length {
        let code = a.code(i);
        if !is_cho(code) && !is_jung(code) && !is_jong(code) {
            a.make_hangul(i - 1);
            a.make_hangul(i);
            stage = 0;
            i += 1;
            continue;
        }
        match stage {
            0 => {
                if is_cho(code) {
                    stage = 1;
                } else if is_jung(code) {
                    stage = 4;
                }
            }
            1 => {
                if is_jung(code) {
                    stage = 2;
                } else if truthy(is_jong_joinable(previous_code, code)) {
                    stage = 5;
                } else {
                    a.make_hangul(i - 1);
                }
            }
            2 => {
                if is_jong(code) {
                    stage = 3;
                } else if is_jung(code) {
                    if truthy(is_jung_joinable(previous_code, code)) {
                    } else {
                        a.make_hangul(i - 1);
                        stage = 4;
                    }
                } else {
                    a.make_hangul(i - 1);
                    stage = 1;
                }
            }
            3 => {
                if is_jong(code) {
                    if !a.jong_joined && truthy(is_jong_joinable(previous_code, code)) {
                        a.jong_joined = true;
                    } else {
                        a.make_hangul(i - 1);
                        stage = 1;
                    }
                } else if is_cho(code) {
                    a.make_hangul(i - 1);
                    stage = 1;
                } else if is_jung(code) {
                    a.make_hangul(i - 2);
                    stage = 2;
                }
            }
            4 => {
                if is_jung(code) {
                    if truthy(is_jung_joinable(previous_code, code)) {
                        a.make_hangul(i);
                        stage = 0;
                    } else {
                        a.make_hangul(i - 1);
                    }
                } else {
                    a.make_hangul(i - 1);
                    stage = 1;
                }
            }
            5 => {
                if is_jung(code) {
                    a.make_hangul(i - 2);
                    stage = 2;
                } else {
                    a.make_hangul(i - 1);
                    stage = 1;
                }
            }
            _ => unreachable!(),
        }
        previous_code = code;
        i += 1;
    }
    a.make_hangul(i - 1);
    a.result
}

/// `Hangul.assemble(s.split(""))`.
///
/// JS `split("")` splits by UTF-16 code unit. We split by `char` instead,
/// which is identical for BMP text; a supplementary-plane character becomes
/// two lone-surrogate elements upstream, each of which is non-jamo and is
/// flushed and pushed on its own, so the pair is re-emitted adjacently and
/// the output is the same as treating the character as one element.
pub fn assemble_str(s: &str) -> String {
    let parts: Vec<String> = s.chars().map(String::from).collect();
    assemble(&parts)
}

#[cfg(test)]
mod tests {
    use super::{assemble, assemble_str, disassemble};

    #[test]
    fn syllables_split_into_jamo() {
        assert_eq!(disassemble("가"), "ㄱㅏ");
        assert_eq!(disassemble("값"), "ㄱㅏㅂㅅ");
        assert_eq!(disassemble("왜"), "ㅇㅗㅐ");
        assert_eq!(disassemble("의"), "ㅇㅡㅣ");
        assert_eq!(disassemble("까"), "ㄲㅏ");
    }

    #[test]
    fn standalone_jamo() {
        assert_eq!(disassemble("ㄳ"), "ㄱㅅ");
        assert_eq!(disassemble("ㄲ"), "ㄲ");
        assert_eq!(disassemble("ㅘ"), "ㅗㅏ");
        assert_eq!(disassemble("ㅐ"), "ㅐ");
    }

    #[test]
    fn non_hangul_passes_through_and_nul_quirk() {
        assert_eq!(disassemble("a 1"), "a 1");
        assert_eq!(disassemble("\0"), "ㄱ");
    }

    fn v(s: &str) -> Vec<String> {
        s.chars().map(String::from).collect()
    }

    // Expected outputs below were derived by hand-tracing upstream's
    // `assemble`; "sN" = stage N, "mk(k)" = `_makeHangul(k)`.

    #[test]
    fn assemble_simple_syllable() {
        // ㄱ:s0->s1, ㅏ:s1->s2; end mk(1): step1 ㄱ, step2 (0*21+0)*28+AC00 = 가
        assert_eq!(assemble_str("ㄱㅏ"), "가");
        assert_eq!(assemble(&v("ㄱㅏ")), "가");
    }

    #[test]
    fn assemble_double_final() {
        // ㅂ:s2->s3; ㅅ:s3, joinable(ㅂ,ㅅ) -> jong_joined. end mk(3):
        // step3 jong1=ㅂ (갑), step4 joinable(ㅂ,ㅅ)=ㅄ -> JONG 18 -> 값
        assert_eq!(assemble_str("ㄱㅏㅂㅅ"), "값");
        // step5 path: ㄱㅗㅏㄹㄱ -> step3 ㅘ, step4 jong ㄹ, step5 ㄺ -> 괅
        assert_eq!(assemble_str("ㄱㅗㅏㄹㄱ"), "괅");
    }

    #[test]
    fn assemble_complex_vowel() {
        // ㅐ in s2 joins with ㅗ (no-op); end mk(2): step3 jung1=ㅙ -> 왜
        assert_eq!(assemble_str("ㅇㅗㅐ"), "왜");
        // ㅗ:s0->s4; ㅏ:s4 joinable -> mk(1): step1 vowel+vowel -> "ㅘ"
        assert_eq!(assemble_str("ㅗㅏ"), "ㅘ");
    }

    #[test]
    fn assemble_final_moves_to_next_syllable() {
        // ㄴ:s2->s3; ㅏ:s3 vowel -> mk(1) "가", s2; end mk(3) "나"
        assert_eq!(assemble_str("ㄱㅏㄴㅏ"), "가나");
    }

    #[test]
    fn assemble_cluster_then_vowel() {
        // ㄹ:s3, ㄱ:jong_joined; ㅏ:s3 vowel -> mk(2) "갈"; end mk(4) "가"
        assert_eq!(assemble_str("ㄱㅏㄹㄱㅏ"), "갈가");
        // ㄹ:s1, ㄱ:joinable -> s5, ㅏ:s5 vowel -> mk(0) "ㄹ"; end "가"
        assert_eq!(assemble_str("ㄹㄱㅏ"), "ㄹ가");
        // upstream limitation: 읽어 disassembles to ㅇㅣㄹㄱㅓ, which
        // reassembles as 일거 (the vowel only steals the last consonant)
        assert_eq!(assemble_str("ㅇㅣㄹㄱㅓ"), "일거");
    }

    #[test]
    fn assemble_lone_jamo() {
        // end mk(0): step1 cho, ci+1>=0 -> push "ㄱ"
        assert_eq!(assemble_str("ㄱ"), "ㄱ");
        // step1 vowel with nothing after -> push "ㅏ"
        assert_eq!(assemble_str("ㅏ"), "ㅏ");
        // ㄴ in s1 not joinable with ㄱ -> mk(0) "ㄱ"; end "ㄴ"
        assert_eq!(assemble_str("ㄱㄴ"), "ㄱㄴ");
        // ㅗ in s4 not joinable after ㅏ -> mk(0) "ㅏ"; end "ㅗ"
        assert_eq!(assemble_str("ㅏㅗ"), "ㅏㅗ");
        // ㅅ joinable -> s5; end mk(1): step2 second consonant -> "ㄳ"
        assert_eq!(assemble_str("ㄱㅅ"), "ㄳ");
        // standalone compound jamo ㄳ is jong-only: step1 !cho -> "ㄳ"
        assert_eq!(assemble_str("ㄳ"), "ㄳ");
        assert_eq!(assemble_str(""), "");
    }

    #[test]
    fn assemble_non_hangul_passthrough() {
        // each non-jamo flushes mk(i-1) then pushes itself via mk(i)
        assert_eq!(assemble_str("ㄱㅏ a ㄴㅏ!"), "가 a 나!");
        assert_eq!(assemble_str("hello, world 123"), "hello, world 123");
        assert_eq!(assemble_str("ㅎㅏㄴ😀ㄱㅡㄹ"), "한😀글");
        // multi-char elements are inspected by first unit, copied whole
        assert_eq!(assemble(&["ab".to_string(), "ㄱ".to_string(), "ㅏ".to_string()]), "ab가");
        // empty element: charCodeAt(0) = NaN -> non-jamo, pushes ""
        assert_eq!(assemble(&["ㄱ".to_string(), String::new(), "ㅏ".to_string()]), "ㄱㅏ");
    }

    #[test]
    fn assemble_js_quirks() {
        // ㄳ is a jong (s2->s3); ㅏ in s3 -> mk(1) "가"; end mk(3): step1
        // ㄳ is not a cho -> push "ㄳ" and complete through index 3, so the
        // trailing ㅏ is swallowed
        assert_eq!(assemble_str("ㄱㅏㄳㅏ"), "가ㄳ");
        // step3 jong1=ㄳ -> JONG_HASH 3 -> 갃
        assert_eq!(assemble_str("ㄱㅏㄳ"), "갃");
        // {0: 0} seed: NUL is a cho (s1), ㅏ -> s2; mk(1) step1: NUL is
        // also a jung, next is a jung -> fromCharCode(_isJungJoinable(0,ㅏ)
        // = false) = "\0", the ㅏ is dropped
        assert_eq!(assemble_str("\0ㅏ"), "\0");
        assert_eq!(assemble_str("\0"), "\0");
        // vowel pair that is not joinable inside step1 cannot happen via
        // the stage machine except with NUL; ㅗㅗ goes s4 -> mk(0)
        assert_eq!(assemble_str("ㅗㅗ"), "ㅗㅗ");
    }

    #[test]
    fn assemble_round_trips() {
        for s in [
            "가",
            "값",
            "왜",
            "의사",
            "안녕하세요",
            "대한민국",
            "한국어를 공부합니다",
            "왜 그래요?",
            "값이 싸요",
            "닭고기",
            "괜찮아요",
            "뭐 해?",
            "꽃이 피었습니다",
            "읽다",
            "많이 먹어",
            "삶은 계란",
            "외국인",
            "희망",
            "됐어",
            "쀍",
            "나는 학교에 갑니다. 오늘 날씨가 좋네요!",
            "abc 가나다 123",
        ] {
            assert_eq!(assemble_str(&disassemble(s)), s, "round trip of {s:?}");
        }
    }
}
