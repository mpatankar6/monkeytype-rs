//! Port of `packages/util/src/numbers.ts` and `frontend/src/ts/utils/numbers.ts`.

pub use crate::js::{is_safe_number, round_to1, round_to2};

/// `mean`. Upstream calls `reduce` without an initial value, which throws on an
/// empty array; the surrounding `catch` turns that into 0.
pub fn mean(array: &[f64]) -> f64 {
    if array.is_empty() {
        return 0.0;
    }
    let mut acc = array[0];
    for &x in &array[1..] {
        acc += x;
    }
    acc / array.len() as f64
}

/// `stdDev` (population standard deviation; 0 for an empty array).
pub fn std_dev(array: &[f64]) -> f64 {
    if array.is_empty() {
        return 0.0;
    }
    let n = array.len() as f64;
    let mean_value = mean(array);
    let mut acc = (array[0] - mean_value).powf(2.0);
    for &x in &array[1..] {
        acc += (x - mean_value).powf(2.0);
    }
    (acc / n).sqrt()
}

/// `kogasa`: maps a coefficient of variation to a 0–100 consistency score.
pub fn kogasa(cov: f64) -> f64 {
    100.0 * (1.0 - (cov + cov.powf(3.0) / 3.0 + cov.powf(5.0) / 5.0).tanh())
}

/// `calculateWpm` from `frontend/src/ts/utils/numbers.ts`.
pub fn calculate_wpm(char_count: f64, duration_seconds: f64) -> f64 {
    if duration_seconds <= 0.0 {
        return 0.0;
    }
    char_count / 5.0 / (duration_seconds / 60.0)
}
