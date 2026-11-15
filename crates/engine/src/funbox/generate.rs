//! Word sources used by `getWord` funboxes: ports of `frontend/src/ts/utils/generate.ts`
//! (except `getNumbers`, which lives in the words generator),
//! `frontend/src/ts/utils/ip-addresses.ts` and `frontend/src/ts/utils/ddr.ts`.

use unicode_normalization::UnicodeNormalization;

use crate::js::{math_round, utf16};
use crate::random::{random_element, random_int_from_range, Random};

/// `n.toString(radix)` for a non-negative integer.
fn to_radix(mut n: u64, radix: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(digits[(n % radix) as usize]);
        n /= radix;
    }
    out.reverse();
    String::from_utf8(out).expect("ascii")
}

fn pad_start(s: String, width: usize, fill: char) -> String {
    let len = s.encode_utf16().count();
    if len >= width {
        return s;
    }
    let mut out: String = std::iter::repeat_n(fill, width - len).collect();
    out.push_str(&s);
    out
}

/// `getBinary`.
pub fn get_binary(rng: &mut dyn Random) -> String {
    let n = (rng.random() * 256.0).floor() as u64;
    pad_start(to_radix(n, 2), 8, '0')
}

/// `getHexadecimal`.
pub fn get_hexadecimal(rng: &mut dyn Random) -> String {
    let rand_len = random_int_from_range(rng, 1.0, 4.0) as usize;
    (0..rand_len)
        .map(|_| {
            let n = (rng.random() * 256.0).floor() as u64;
            pad_start(to_radix(n, 16), 2, '0')
        })
        .collect()
}

const MORSE: &[(char, &str)] = &[
    ('a', ".-"),
    ('b', "-..."),
    ('c', "-.-."),
    ('d', "-.."),
    ('e', "."),
    ('f', "..-."),
    ('g', "--."),
    ('h', "...."),
    ('i', ".."),
    ('j', ".---"),
    ('k', "-.-"),
    ('l', ".-.."),
    ('m', "--"),
    ('n', "-."),
    ('o', "---"),
    ('p', ".--."),
    ('q', "--.-"),
    ('r', ".-."),
    ('s', "..."),
    ('t', "-"),
    ('u', "..-"),
    ('v', "...-"),
    ('w', ".--"),
    ('x', "-..-"),
    ('y', "-.--"),
    ('z', "--.."),
    ('0', "-----"),
    ('1', ".----"),
    ('2', "..---"),
    ('3', "...--"),
    ('4', "....-"),
    ('5', "....."),
    ('6', "-...."),
    ('7', "--..."),
    ('8', "---.."),
    ('9', "----."),
    ('.', ".-.-.-"),
    (',', "--..--"),
    ('?', "..--.."),
    ('\'', ".----."),
    ('/', "-..-."),
    ('(', "-.--."),
    (')', "-.--.-"),
    ('&', ".-..."),
    (':', "---..."),
    (';', "-.-.-."),
    ('=', "-...-"),
    ('+', ".-.-."),
    ('-', "-....-"),
    ('_', "..--.-"),
    ('"', ".-..-."),
    ('$', "...-..-"),
    ('!', "-.-.--"),
    ('@', ".--.-."),
];

/// `replaceSpecialChars`: `str.normalize("NFD").replace(/[̀-ͯ]/g, "")`.
pub fn replace_special_chars(s: &str) -> String {
    s.nfd().filter(|c| !('\u{0300}'..='\u{036f}').contains(c)).collect()
}

/// `getMorse`.
pub fn get_morse(word: &str) -> String {
    let de_accented = replace_special_chars(word);
    let len = utf16(&de_accented).len();
    // upstream indexes the lowercased string with the un-lowercased length
    let lower = utf16(&de_accented.to_lowercase());
    let mut out = String::new();
    for i in 0..len {
        let Some(&unit) = lower.get(i) else { continue };
        let Some(c) = char::from_u32(unit as u32) else { continue };
        if let Some((_, code)) = MORSE.iter().find(|(k, _)| *k == c) {
            out.push_str(code);
            out.push('/');
        }
    }
    out
}

/// `getGibberish`.
pub fn get_gibberish(rng: &mut dyn Random) -> String {
    let rand_len = random_int_from_range(rng, 1.0, 7.0) as usize;
    (0..rand_len)
        .map(|_| char::from(97 + random_int_from_range(rng, 0.0, 25.0) as u8))
        .collect()
}

/// `getASCII`.
pub fn get_ascii(rng: &mut dyn Random) -> String {
    let rand_len = random_int_from_range(rng, 1.0, 10.0) as usize;
    (0..rand_len)
        .map(|_| char::from(33 + random_int_from_range(rng, 0.0, 93.0) as u8))
        .collect()
}

/// `specials` from `generate.ts`.
pub const SPECIALS: &[&str] = &[
    "`", "~", "!", "@", "#", "$", "%", "^", "&", "*", "(", ")", "-", "_", "=", "+", "{", "}", "[", "]", "'", "\"",
    "/", "\\", "|", "?", ";", ":", ">", "<", ",", ".",
];

/// `getSpecials`.
pub fn get_specials(rng: &mut dyn Random) -> String {
    let rand_len = random_int_from_range(rng, 1.0, 7.0) as usize;
    let mut out = String::new();
    for _ in 0..rand_len {
        out.push_str(random_element(rng, SPECIALS).copied().unwrap_or("undefined"));
    }
    out
}

// ---- ip-addresses.ts ----

fn get_random_ipvx_address(
    rng: &mut dyn Random,
    bits: u32,
    parts: u32,
    base: u64,
    pad: bool,
    separator: &str,
) -> String {
    let b = math_round(bits as f64 / parts as f64) as u32;
    let mut addr = Vec::new();
    for _ in 0..parts {
        let n = random_int_from_range(rng, 0.0, 2f64.powi(b as i32) - 1.0) as u64;
        let mut part = to_radix(n, base);
        if pad {
            let width = (b as f64 / (base as f64).log2().ceil()).ceil() as usize;
            part = pad_start(part, width, '0');
        }
        addr.push(part);
    }
    addr.join(separator)
}

fn get_ip_cidr(bits: u32, parts: u32, base: u32, separator: &str, address: &str, mask_size: i64) -> String {
    // parseInt(a, base); upstream only ever passes well-formed addresses
    let mut addr: Vec<i64> = address
        .split(separator)
        .map(|a| i64::from_str_radix(a, base).unwrap_or(0))
        .collect();
    let b = math_round(bits as f64 / parts as f64) as i64;
    let mut bits_left = mask_size;
    for slot in addr.iter_mut().take(parts as usize) {
        bits_left -= b;
        if bits_left < 0 {
            if -bits_left <= b {
                let mask = ((1i64 << b) - 1) ^ ((1i64 << -bits_left) - 1);
                *slot &= mask;
            } else {
                *slot = 0;
            }
        }
    }
    let joined = addr.iter().map(|&a| to_radix(a as u64, base as u64)).collect::<Vec<_>>().join(separator);
    format!("{joined}/{mask_size}")
}

/// `getRandomIPv4address`.
pub fn get_random_ipv4_address(rng: &mut dyn Random) -> String {
    get_random_ipvx_address(rng, 32, 4, 10, false, ".")
}

/// `getRandomIPv6address`.
pub fn get_random_ipv6_address(rng: &mut dyn Random) -> String {
    get_random_ipvx_address(rng, 128, 8, 16, true, ":")
}

/// `addressToCIDR`.
pub fn address_to_cidr(addr: &str, rng: &mut dyn Random) -> String {
    if addr.contains(':') {
        let mask = random_int_from_range(rng, 16.0, 32.0) as i64 * 4;
        get_ip_cidr(128, 8, 16, ":", addr, mask)
    } else {
        let mask = random_int_from_range(rng, 8.0, 32.0) as i64;
        get_ip_cidr(32, 4, 10, ".", addr, mask)
    }
}

/// `compressIpv6`.
pub fn compress_ipv6(ip: &str) -> String {
    let ip_port_split: Vec<&str> = ip.split('/').collect();
    let mut ip_array: Vec<String> =
        ip_port_split[0].split(':').map(|w| w.trim_start_matches('0').to_string()).collect();

    let (mut longest_num, mut longest_start, mut longest_end) = (0i64, -1i64, -1i64);
    let (mut current_num, mut current_start) = (0i64, -1i64);
    for (i, w) in ip_array.iter().enumerate() {
        let i = i as i64;
        if w.is_empty() {
            if current_start == -1 {
                current_start = i;
            }
            current_num += 1;
        } else {
            let current_end = i - 1;
            if longest_num < current_num {
                longest_num = current_num;
                longest_start = current_start;
                longest_end = current_end;
            }
            current_num = 0;
            current_start = -1;
        }
    }
    if longest_num < current_num {
        longest_start = current_start;
        longest_end = ip_array.len() as i64 - 1;
    }

    for (index, w) in ip_array.iter_mut().enumerate() {
        if w.is_empty() {
            let index = index as i64;
            *w = if index >= longest_start && index <= longest_end && longest_start != longest_end {
                ":".into()
            } else {
                "0".into()
            };
        }
    }

    let joined = ip_array.join(":");
    // /:{3,}/gm → "::"
    let mut new_ip = String::new();
    let mut run = 0usize;
    let flush = |out: &mut String, run: usize| {
        if run >= 3 {
            out.push_str("::");
        } else {
            out.extend(std::iter::repeat_n(':', run));
        }
    };
    for c in joined.chars() {
        if c == ':' {
            run += 1;
        } else {
            flush(&mut new_ip, run);
            run = 0;
            new_ip.push(c);
        }
    }
    flush(&mut new_ip, run);

    if ip_port_split.len() > 1 {
        new_ip.push('/');
        new_ip.push_str(ip_port_split[1]);
    }
    new_ip
}

// ---- ddr.ts ----

/// The module-level state of `ddr.ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct DdrState {
    foot_track: bool,
    curr_facing: i64,
    facing_count: i64,
    last_left_step: i64,
    last_right_step: i64,
    left_step_count: i64,
    right_step_count: i64,
}

impl Default for DdrState {
    fn default() -> Self {
        Self {
            foot_track: false,
            curr_facing: 0,
            facing_count: 0,
            last_left_step: 0,
            last_right_step: 3,
            left_step_count: 0,
            right_step_count: 0,
        }
    }
}

impl DdrState {
    fn generate_step(&mut self, left_right_override: bool, rng: &mut dyn Random) -> i64 {
        self.facing_count -= 1;
        let mut random_step = math_round(rng.random()) as i64;
        // `stepValue = Math.round(Math.random() * 5 - 0.5)`: drawn, but every
        // branch below overwrites it
        let _ = rng.random();
        let step_value;
        if left_right_override {
            self.foot_track = math_round(rng.random()) != 0.0;
            step_value = if self.foot_track { 3 } else { 0 };
        } else {
            if self.foot_track {
                // right foot
                if self.last_left_step == random_step {
                    self.left_step_count += 1;
                } else {
                    self.left_step_count = 0;
                }
                if self.left_step_count > 1 || (self.right_step_count > 0 && self.left_step_count > 0) {
                    random_step = 1 - random_step;
                    self.left_step_count = 0;
                }
                self.last_left_step = random_step;
                step_value = random_step * (self.curr_facing + 1);
            } else {
                // left foot
                if self.last_right_step == random_step {
                    self.right_step_count += 1;
                } else {
                    self.right_step_count = 0;
                }
                if self.right_step_count > 1 || (self.right_step_count > 0 && self.left_step_count > 0) {
                    random_step = 1 - random_step;
                    self.right_step_count = 0;
                }
                self.last_right_step = random_step;
                step_value = 3 - random_step * (self.curr_facing + 1);
            }
            // alternation
            self.foot_track = !self.foot_track;

            if self.facing_count < 0 && random_step == 0 {
                self.curr_facing = 1 - self.curr_facing;
                self.facing_count = (rng.random() * 3.0).floor() as i64 + 3;
            }
        }
        step_value
    }

    /// `chart2Word(first)`.
    pub fn chart2_word(&mut self, first: bool, rng: &mut dyn Random) -> String {
        const ARROWS: [&str; 4] = ["←", "↓", "↑", "→"];
        let mut measure = String::new();
        for i in 0..4 {
            let step = self.generate_step(i == 0 && first, rng);
            // arrowArray[-0] is arrowArray[0]; out of range is `undefined`
            let s = usize::try_from(step).ok().and_then(|s| ARROWS.get(s)).copied().unwrap_or("undefined");
            measure.push_str(s);
        }
        measure
    }
}
