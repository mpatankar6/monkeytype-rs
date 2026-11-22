//! LZ-based compression with the URI-safe alphabet (`compressToURI` /
//! `decompressFromURI` in the `lz-ts` package, the same format as lz-string's
//! `compressToEncodedURIComponent`). Shared test settings links use it.
//! Works on UTF-16 code units like the JavaScript original.

use std::collections::{HashMap, HashSet};

const KEY_URI_SAFE: &[u8; 65] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+-$";

struct BitWriter {
    bits_per_char: u32,
    val: u32,
    position: u32,
    out: String,
}

impl BitWriter {
    /// `n` bits of `value`, least significant first.
    fn write(&mut self, mut value: u32, n: u32) {
        for _ in 0..n {
            self.val = (self.val << 1) | (value & 1);
            if self.position == self.bits_per_char - 1 {
                self.position = 0;
                self.out.push(KEY_URI_SAFE[self.val as usize] as char);
                self.val = 0;
            } else {
                self.position += 1;
            }
            value >>= 1;
        }
    }

    fn finish(mut self) -> String {
        loop {
            self.val <<= 1;
            if self.position == self.bits_per_char - 1 {
                self.out.push(KEY_URI_SAFE[self.val as usize] as char);
                break;
            }
            self.position += 1;
        }
        self.out
    }
}

/// `compressToURI(input)`.
pub fn compress_to_uri(input: &str) -> String {
    let units: Vec<u16> = input.encode_utf16().collect();
    let mut dict: HashMap<Vec<u16>, u32> = HashMap::new();
    let mut to_create: HashSet<Vec<u16>> = HashSet::new();
    let mut w: Vec<u16> = Vec::new();
    let mut enlarge_in: u32 = 2;
    let mut dict_size: u32 = 3;
    let mut num_bits: u32 = 2;
    let mut out = BitWriter { bits_per_char: 6, val: 0, position: 0, out: String::new() };

    fn emit(
        w: &[u16],
        dict: &HashMap<Vec<u16>, u32>,
        to_create: &mut HashSet<Vec<u16>>,
        out: &mut BitWriter,
        enlarge_in: &mut u32,
        num_bits: &mut u32,
    ) {
        if to_create.remove(w) {
            let code = w[0];
            if code < 256 {
                out.write(0, *num_bits);
                out.write(code as u32, 8);
            } else {
                out.write(1, *num_bits);
                out.write(code as u32, 16);
            }
            *enlarge_in -= 1;
            if *enlarge_in == 0 {
                *enlarge_in = 1 << *num_bits;
                *num_bits += 1;
            }
        } else {
            out.write(dict[w], *num_bits);
        }
        *enlarge_in -= 1;
        if *enlarge_in == 0 {
            *enlarge_in = 1 << *num_bits;
            *num_bits += 1;
        }
    }

    for &c in &units {
        let key = vec![c];
        if !dict.contains_key(&key) {
            dict.insert(key.clone(), dict_size);
            dict_size += 1;
            to_create.insert(key);
        }
        let mut wc = w.clone();
        wc.push(c);
        if dict.contains_key(&wc) {
            w = wc;
        } else {
            emit(&w, &dict, &mut to_create, &mut out, &mut enlarge_in, &mut num_bits);
            dict.insert(wc, dict_size);
            dict_size += 1;
            w = vec![c];
        }
    }
    if !w.is_empty() {
        emit(&w, &dict, &mut to_create, &mut out, &mut enlarge_in, &mut num_bits);
    }
    out.write(2, num_bits);
    out.finish()
}

/// `decompressFromURI(input)`; `None` for invalid data.
pub fn decompress_from_uri(input: &str) -> Option<String> {
    let input: Vec<u8> = input.replace(' ', "+").into_bytes();
    if input.is_empty() {
        return Some(String::new());
    }
    let value_of = |i: usize| -> u32 {
        input.get(i).and_then(|b| KEY_URI_SAFE.iter().position(|k| k == b)).map(|p| p as u32).unwrap_or(0)
    };
    const RESET: u32 = 32;
    let mut val = value_of(0);
    let mut position = RESET;
    let mut index = 1usize;
    let read = |n: u32, val: &mut u32, position: &mut u32, index: &mut usize| -> u32 {
        let mut bits = 0;
        let max = 1u32 << n;
        let mut power = 1u32;
        while power != max {
            let resb = *val & *position;
            *position >>= 1;
            if *position == 0 {
                *position = RESET;
                *val = value_of(*index);
                *index += 1;
            }
            if resb > 0 {
                bits |= power;
            }
            power <<= 1;
        }
        bits
    };

    let mut dictionary: Vec<Vec<u16>> = vec![vec![], vec![], vec![]];
    let mut enlarge_in: u32 = 4;
    let mut num_bits: u32 = 3;
    let c = match read(2, &mut val, &mut position, &mut index) {
        0 => read(8, &mut val, &mut position, &mut index) as u16,
        1 => read(16, &mut val, &mut position, &mut index) as u16,
        _ => return Some(String::new()),
    };
    dictionary.push(vec![c]);
    let mut w = vec![c];
    let mut result: Vec<u16> = w.clone();
    loop {
        if index > input.len() {
            return Some(String::new());
        }
        let mut cc = read(num_bits, &mut val, &mut position, &mut index) as usize;
        match cc {
            0 | 1 => {
                let bits = if cc == 0 { 8 } else { 16 };
                let ch = read(bits, &mut val, &mut position, &mut index) as u16;
                dictionary.push(vec![ch]);
                cc = dictionary.len() - 1;
                enlarge_in -= 1;
            }
            2 => return String::from_utf16(&result).ok(),
            _ => {}
        }
        if enlarge_in == 0 {
            enlarge_in = 1 << num_bits;
            num_bits += 1;
        }
        let entry = if cc < dictionary.len() {
            dictionary[cc].clone()
        } else if cc == dictionary.len() {
            let mut e = w.clone();
            e.push(w[0]);
            e
        } else {
            return None;
        };
        result.extend_from_slice(&entry);
        let mut next = w.clone();
        next.push(entry[0]);
        dictionary.push(next);
        enlarge_in -= 1;
        w = entry;
        if enlarge_in == 0 {
            enlarge_in = 1 << num_bits;
            num_bits += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for s in [
            "",
            "a",
            "hello hello hello",
            r#"["time","60",null,true,false,"english","normal",null]"#,
            "ünïcödé ✓ 漢字 and emoji 🐒🐒🐒",
            &"abcabcabcabc".repeat(200),
        ] {
            let c = compress_to_uri(s);
            assert!(c.bytes().all(|b| KEY_URI_SAFE.contains(&b)));
            assert_eq!(decompress_from_uri(&c).as_deref(), Some(s), "{s}");
        }
    }
}
