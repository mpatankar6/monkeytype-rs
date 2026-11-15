//! Randomness, ported from `randomIntFromRange` (`packages/util/src/numbers.ts`),
//! `shuffle` / `randomElementFromArray` (`frontend/src/ts/utils/arrays.ts`) and
//! `zipfyRandomArrayIndex` (`frontend/src/ts/utils/misc.ts`).
//!
//! Upstream calls `Math.random()` directly. Here every caller takes a
//! [`Random`], so the browser can pass the real `Math.random` and tests can
//! pass a seeded generator.

/// A source of `Math.random()`-style numbers in `[0, 1)`.
pub trait Random {
    fn random(&mut self) -> f64;
}

impl<F: FnMut() -> f64> Random for F {
    fn random(&mut self) -> f64 {
        self()
    }
}

/// Deterministic mulberry32 generator, for tests and replays.
#[derive(Debug, Clone)]
pub struct Seeded(u32);

impl Seeded {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }
}

impl Random for Seeded {
    fn random(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(1 | t);
        t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t))) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

/// `randomIntFromRange(min, max)`: an integer in `[min, max]`, both inclusive.
pub fn random_int_from_range(rng: &mut dyn Random, min: f64, max: f64) -> f64 {
    let min_norm = min.ceil();
    let max_norm = max.floor();
    (rng.random() * (max_norm - min_norm + 1.0) + min_norm).floor()
}

/// `randomElementFromArray`. Upstream returns `undefined` for an empty array.
pub fn random_element<'a, T>(rng: &mut dyn Random, array: &'a [T]) -> Option<&'a T> {
    let i = random_int_from_range(rng, 0.0, array.len() as f64 - 1.0);
    if i < 0.0 {
        return None;
    }
    array.get(i as usize)
}

/// `shuffle`: in-place Fisher–Yates, same draw order as upstream.
pub fn shuffle<T>(rng: &mut dyn Random, elements: &mut [T]) {
    let mut i = elements.len();
    while i > 1 {
        i -= 1;
        let j = random_int_from_range(rng, 0.0, i as f64) as usize;
        elements.swap(i, j);
    }
}

/// `zipfyRandomArrayIndex`: an index drawn from Zipf's law over `dict_length`.
pub fn zipfy_random_array_index(rng: &mut dyn Random, dict_length: usize) -> f64 {
    #[allow(clippy::approx_constant)] // upstream's literal, kept as written
    let gamma = 0.5772156649015329; // Euler–Mascheroni constant
    let h_n = (dict_length as f64 + 0.5).ln() + gamma;
    let r = rng.random();
    let inverse_cdf = (r * h_n - gamma).exp() - 0.5;
    inverse_cdf.floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn int_range_is_inclusive() {
        let mut lo = || 0.0;
        let mut hi = || 0.999_999_999;
        assert_eq!(random_int_from_range(&mut lo, 1.0, 9.0), 1.0);
        assert_eq!(random_int_from_range(&mut hi, 1.0, 9.0), 9.0);
    }

    #[test]
    fn empty_array_has_no_element() {
        let mut r = Seeded::new(1);
        assert_eq!(random_element::<u8>(&mut r, &[]), None);
    }

    #[test]
    fn shuffle_is_a_permutation() {
        let mut r = Seeded::new(42);
        let mut v: Vec<u32> = (0..50).collect();
        shuffle(&mut r, &mut v);
        let mut sorted = v.clone();
        sorted.sort();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>());
        assert_ne!(v, sorted);
    }

    #[test]
    fn zipf_stays_in_bounds() {
        let mut r = Seeded::new(7);
        for _ in 0..10_000 {
            let i = zipfy_random_array_index(&mut r, 200);
            assert!((0.0..200.0).contains(&i), "{i}");
        }
    }
}
