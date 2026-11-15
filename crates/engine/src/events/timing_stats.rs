//! Port of `frontend/src/ts/test/events/timing-stats.ts`.
//!
//! Key timing statistics derived from an event log: pure math backing the
//! event log viewer (and, upstream, an offline anticheat report).

use crate::js::to_fixed;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Significant {
    pub r: f64,
    pub sigmas: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuantumFit {
    pub period_ms: f64,
    pub strength: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DistStats {
    pub n: usize,
    pub min: f64,
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
    pub max: f64,
    pub mean: f64,
    pub sd: f64,
    pub cv: f64,
    pub spread_low: Option<f64>,
    pub spread_high: Option<f64>,
    pub autocorrelation: Option<Significant>,
    pub runs_z: Option<f64>,
    pub drift: Option<f64>,
    pub quantum: Option<QuantumFit>,
    pub distinct_count: usize,
    pub kurtosis: Option<f64>,
    pub skew: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CrossStats {
    pub lag0: Option<Significant>,
    pub lag1: Option<Significant>,
    pub overlap_rate: Option<f64>,
    pub overlap_runs_z: Option<f64>,
}

/// Values above this multiple of the median are pauses, not typing.
pub const PAUSE_CUTOFF_MULTIPLE: f64 = 2.5;

fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    values.into_iter().fold(0.0, |a, b| a + b)
}

fn sorted(values: &[f64]) -> Vec<f64> {
    let mut v = values.to_vec();
    v.sort_by(|a, b| (a - b).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
    v
}

/// Lag-1 autocorrelation of the logs of the values.
pub fn compute_autocorrelation(values: &[f64]) -> Option<Significant> {
    let logs: Vec<Option<f64>> = values.iter().map(|&v| if v > 0.0 { Some(v.ln()) } else { None }).collect();
    let present: Vec<f64> = logs.iter().flatten().copied().collect();
    if present.len() < 30 {
        return None;
    }
    let mean = sum(present.iter().copied()) / present.len() as f64;
    let (mut numerator, mut denominator, mut pairs) = (0.0, 0.0, 0usize);
    for i in 0..logs.len() {
        let Some(current) = logs[i] else { continue };
        denominator += (current - mean).powf(2.0);
        if i > 0 {
            if let Some(previous) = logs[i - 1] {
                numerator += (current - mean) * (previous - mean);
                pairs += 1;
            }
        }
    }
    if denominator <= 0.0 || pairs < 30 {
        return None;
    }
    let r = numerator / denominator;
    Some(Significant { r, sigmas: r * (pairs as f64).sqrt() })
}

/// Wald–Wolfowitz runs test on a binary series.
pub fn runs_z_from_signs(signs: &[bool]) -> Option<f64> {
    let n = signs.len();
    if n < 30 {
        return None;
    }
    let above = signs.iter().filter(|&&s| s).count();
    let below = n - above;
    if above == 0 || below == 0 {
        return None;
    }
    let runs = 1 + signs.windows(2).filter(|w| w[0] != w[1]).count();
    let (n, above, below) = (n as f64, above as f64, below as f64);
    let expected = (2.0 * above * below) / n + 1.0;
    let variance = (2.0 * above * below * (2.0 * above * below - n)) / (n * n * (n - 1.0));
    if variance <= 0.0 {
        return None;
    }
    Some((runs as f64 - expected) / variance.sqrt())
}

pub fn compute_runs_z(values: &[f64]) -> Option<f64> {
    if values.len() < 30 {
        return None;
    }
    let s = sorted(values);
    let median = s[s.len() / 2];
    let signs: Vec<bool> = values.iter().filter(|&&v| v != median).map(|&v| v > median).collect();
    runs_z_from_signs(&signs)
}

fn median_of(slice: &[f64]) -> f64 {
    let s = sorted(slice);
    s[s.len() / 2]
}

/// Median of the last third over the median of the first third.
pub fn compute_drift(values: &[f64]) -> Option<f64> {
    if values.len() < 60 {
        return None;
    }
    let third = values.len() / 3;
    let first = median_of(&values[..third]);
    if first <= 0.0 {
        return None;
    }
    Some(median_of(&values[values.len() - third..]) / first)
}

/// Pearson correlation of the logs of two index-aligned series.
pub fn correlate_logs(xs: &[f64], ys: &[f64]) -> Option<Significant> {
    let mut log_x = Vec::new();
    let mut log_y = Vec::new();
    for i in 0..xs.len().min(ys.len()) {
        let (x, y) = (xs[i], ys[i]);
        if x <= 0.0 || y <= 0.0 {
            continue;
        }
        log_x.push(x.ln());
        log_y.push(y.ln());
    }
    if log_x.len() < 30 {
        return None;
    }
    let mean_x = sum(log_x.iter().copied()) / log_x.len() as f64;
    let mean_y = sum(log_y.iter().copied()) / log_y.len() as f64;
    let (mut cov, mut var_x, mut var_y) = (0.0, 0.0, 0.0);
    for i in 0..log_x.len() {
        let dx = log_x[i] - mean_x;
        let dy = log_y[i] - mean_y;
        cov += dx * dy;
        var_x += dx * dx;
        var_y += dy * dy;
    }
    if var_x <= 0.0 || var_y <= 0.0 {
        return None;
    }
    let r = cov / (var_x * var_y).sqrt();
    Some(Significant { r, sigmas: r * (log_x.len() as f64).sqrt() })
}

/// Stats that exist because `durations[i]` and `spacings[i]` describe the same keypress.
pub fn compute_cross_stats(spacings: &[f64], durations: &[f64]) -> CrossStats {
    let lag0 = correlate_logs(durations, spacings);
    let lag1 = correlate_logs(spacings, durations.get(1..).unwrap_or(&[]));

    let mut flags = Vec::new();
    for (i, &gap) in spacings.iter().enumerate() {
        let Some(&hold) = durations.get(i) else { continue };
        if hold <= 0.0 {
            continue;
        }
        flags.push(hold > gap);
    }

    CrossStats {
        lag0,
        lag1,
        overlap_rate: if flags.is_empty() {
            None
        } else {
            Some(flags.iter().filter(|&&f| f).count() as f64 / flags.len() as f64)
        },
        overlap_runs_z: runs_z_from_signs(&flags),
    }
}

const QUANTUM_MIN_MS: f64 = 0.5;
const QUANTUM_MAX_MS: f64 = 30.0;
const QUANTUM_COARSE_STEP: f64 = 0.02;
const QUANTUM_MIN_STRENGTH: f64 = 0.3;
const QUANTUM_MIN_PROMINENCE: f64 = 4.0;

/// Rayleigh statistic of the phases: 0 for scattered values, 1 for values all
/// on multiples of `period`.
pub fn comb_strength(values: &[f64], period: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for &v in values {
        let angle = (2.0 * std::f64::consts::PI * v) / period;
        re += angle.cos();
        im += angle.sin();
    }
    re.hypot(im) / values.len() as f64
}

/// The grid the values sit on, found by sweeping every period.
pub fn detect_quantum(values: &[f64]) -> Option<QuantumFit> {
    if values.len() < 50 {
        return None;
    }
    let n = values.len() as f64;
    let mean = sum(values.iter().copied()) / n;
    let sd = (values.iter().fold(0.0, |a, &b| a + (b - mean).powf(2.0)) / n).sqrt();
    let max_period = QUANTUM_MAX_MS.min(sd);
    if max_period < QUANTUM_MIN_MS {
        return None;
    }

    let mut scan = Vec::new();
    let mut peak = 0.0;
    let mut period = QUANTUM_MIN_MS;
    while period <= max_period {
        let strength = comb_strength(values, period);
        scan.push(QuantumFit { period_ms: period, strength });
        if strength > peak {
            peak = strength;
        }
        period += QUANTUM_COARSE_STEP;
    }
    if peak < QUANTUM_MIN_STRENGTH {
        return None;
    }

    let strengths = sorted(&scan.iter().map(|e| e.strength).collect::<Vec<_>>());
    let typical = strengths[scan.len() >> 1];
    if peak < typical * QUANTUM_MIN_PROMINENCE {
        return None;
    }

    // every harmonic scores as highly as the grid itself, so the fundamental is
    // the largest period still reaching the peak
    let mut fundamental = scan[0];
    for &entry in &scan {
        if entry.strength >= peak * 0.98 {
            fundamental = entry;
        }
    }

    let mut best = fundamental;
    let mut period = fundamental.period_ms - QUANTUM_COARSE_STEP;
    while period <= fundamental.period_ms + QUANTUM_COARSE_STEP {
        let strength = comb_strength(values, period);
        if strength > best.strength {
            best = QuantumFit { period_ms: period, strength };
        }
        period += 0.0005;
    }
    Some(best)
}

fn typing_values(values: &[f64]) -> Option<Vec<f64>> {
    let positive = sorted(&values.iter().copied().filter(|&v| v > 0.0).collect::<Vec<_>>());
    let median = *positive.get(positive.len() / 2)?;
    Some(positive.into_iter().filter(|&v| v < median * PAUSE_CUTOFF_MULTIPLE).collect())
}

/// Excess kurtosis over the typing values only (pauses filtered out).
pub fn compute_kurtosis(values: &[f64]) -> Option<f64> {
    let typing = typing_values(values)?;
    if typing.len() < 8 {
        return None;
    }
    let n = typing.len() as f64;
    let mean = sum(typing.iter().copied()) / n;
    let m2 = typing.iter().fold(0.0, |a, &b| a + (b - mean).powf(2.0)) / n;
    if m2 < 1e-9 {
        return None;
    }
    let m4 = typing.iter().fold(0.0, |a, &b| a + (b - mean).powf(4.0)) / n;
    Some(m4 / m2.powf(2.0) - 3.0)
}

// Acklam's rational approximation to the inverse normal cdf
const PROBIT_A: [f64; 6] = [
    -3.969683028665376e1, 2.209460984245205e2, -2.759285104469687e2, 1.38357751867269e2,
    -3.066479806614716e1, 2.506628277459239,
];
const PROBIT_B: [f64; 5] =
    [-5.447609879822406e1, 1.615858368580409e2, -1.556989798598866e2, 6.680131188771972e1, -1.328068155288572e1];
const PROBIT_C: [f64; 6] = [
    -7.784894002430293e-3, -3.223964580411365e-1, -2.400758277161838, -2.549732539343734, 4.374664141464968,
    2.938163982698783,
];
const PROBIT_D: [f64; 4] = [7.784695709041462e-3, 3.224671290700398e-1, 2.445134137142996, 3.754408661907416];

pub fn probit(p: f64) -> f64 {
    let low = 0.02425;
    if p < low || p > 1.0 - low {
        let q = (-2.0 * (if p < low { p } else { 1.0 - p }).ln()).sqrt();
        let value = (((((PROBIT_C[0] * q + PROBIT_C[1]) * q + PROBIT_C[2]) * q + PROBIT_C[3]) * q + PROBIT_C[4])
            * q
            + PROBIT_C[5])
            / ((((PROBIT_D[0] * q + PROBIT_D[1]) * q + PROBIT_D[2]) * q + PROBIT_D[3]) * q + 1.0);
        return if p < low { value } else { -value };
    }
    let q = p - 0.5;
    let r = q * q;
    ((((((PROBIT_A[0] * r + PROBIT_A[1]) * r + PROBIT_A[2]) * r + PROBIT_A[3]) * r + PROBIT_A[4]) * r + PROBIT_A[5])
        * q)
        / (((((PROBIT_B[0] * r + PROBIT_B[1]) * r + PROBIT_B[2]) * r + PROBIT_B[3]) * r + PROBIT_B[4]) * r + 1.0)
}

/// Probability-plot correlation coefficient against a normal: 1.0 is exactly a bell.
pub fn compute_bellness(values: &[f64], use_logs: bool) -> Option<f64> {
    let usable: Vec<f64> = if use_logs {
        values.iter().copied().filter(|&v| v > 0.0).map(f64::ln).collect()
    } else {
        values.iter().copied().filter(|&v| v > 0.0).collect()
    };
    if usable.len() < 30 {
        return None;
    }
    let s = sorted(&usable);
    let n = s.len();
    let expected: Vec<f64> = (0..n).map(|i| probit((i as f64 + 1.0 - 0.375) / (n as f64 + 0.25))).collect();

    let mean_value = sum(s.iter().copied()) / n as f64;
    let mean_expected = sum(expected.iter().copied()) / n as f64;
    let (mut cov, mut var_value, mut var_expected) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let dv = s[i] - mean_value;
        let de = expected[i] - mean_expected;
        cov += dv * de;
        var_value += dv * dv;
        var_expected += de * de;
    }
    if var_value <= 0.0 || var_expected <= 0.0 {
        return None;
    }
    Some(cov / (var_value * var_expected).sqrt())
}

/// The bell test with pauses removed.
pub fn compute_bellness_typing(values: &[f64], use_logs: bool) -> Option<f64> {
    compute_bellness(&typing_values(values)?, use_logs)
}

pub fn compute_dist_stats(values: &[f64]) -> Option<DistStats> {
    if values.is_empty() {
        return None;
    }
    let s = sorted(values);
    let quantile = |p: f64| s[(p * (s.len() - 1) as f64).floor() as usize];
    let (p10, p50, p90) = (quantile(0.1), quantile(0.5), quantile(0.9));

    let n = values.len() as f64;
    let mean = sum(values.iter().copied()) / n;
    let m2 = values.iter().fold(0.0, |a, &b| a + (b - mean).powf(2.0)) / n;
    let m3 = values.iter().fold(0.0, |a, &b| a + (b - mean).powf(3.0)) / n;
    let sd = m2.sqrt();

    let mut distinct: Vec<String> = values.iter().map(|&v| to_fixed(v, 3)).collect();
    distinct.sort();
    distinct.dedup();

    Some(DistStats {
        n: values.len(),
        min: s[0],
        p10,
        p50,
        p90,
        max: s[s.len() - 1],
        mean,
        sd,
        cv: if mean > 0.0 { sd / mean } else { 0.0 },
        spread_low: if p50 > 0.0 { Some((p50 - p10) / p50) } else { None },
        spread_high: if p50 > 0.0 { Some((p90 - p50) / p50) } else { None },
        autocorrelation: compute_autocorrelation(values),
        runs_z: compute_runs_z(values),
        drift: compute_drift(values),
        quantum: detect_quantum(values),
        distinct_count: distinct.len(),
        kurtosis: compute_kurtosis(values),
        skew: if m2 > 0.0 { m3 / m2.powf(1.5) } else { 0.0 },
    })
}
