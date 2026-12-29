
//! Paired significance tests for two rankers run on the same queries: a paired t-test and a
//! sign-flip randomization test (Smucker, Allan & Carterette, CIKM 2007).

use crate::java_random::JavaRandom;

pub const ALPHA: f64 = 0.05;
pub const PERMUTATIONS: usize = 100_000;
const SEED: i64 = 42;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TestResult {
    pub mean_difference: f64,
    pub confidence_low: f64,
    pub confidence_high: f64,
    pub p_value_t_test: f64,
    pub p_value_randomization: f64,
    pub sample_size: usize,
}

impl TestResult {
    /// Both tests agree that the difference is significant.
    pub fn is_significant(&self) -> bool {
        self.p_value_t_test < ALPHA && self.p_value_randomization < ALPHA
    }
    pub fn tests_disagree(&self) -> bool {
        (self.p_value_t_test < ALPHA) != (self.p_value_randomization < ALPHA)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("samples differ in length")]
pub struct LengthMismatch;

/// `a[i]` and `b[i]` must be measurements of the same query.
pub fn paired_test(a: &[f64], b: &[f64]) -> Result<TestResult, LengthMismatch> {
    if a.len() != b.len() {
        return Err(LengthMismatch);
    }
    let n = a.len();
    let differences: Vec<f64> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    let mean = super::metrics::mean(&differences);
    let flat = |p: f64| TestResult {
        mean_difference: mean,
        confidence_low: mean,
        confidence_high: mean,
        p_value_t_test: p,
        p_value_randomization: p,
        sample_size: n,
    };
    if n < 2 {
        return Ok(flat(1.0));
    }
    let standard_error = standard_error(&differences, mean);
    // A constant difference: either no evidence at all, or absolute evidence.
    if standard_error == 0.0 {
        return Ok(flat(if mean == 0.0 { 1.0 } else { 0.0 }));
    }
    let df = (n - 1) as u32;
    let margin = student_t_quantile_975(df) * standard_error;
    Ok(TestResult {
        mean_difference: mean,
        confidence_low: mean - margin,
        confidence_high: mean + margin,
        p_value_t_test: student_t_two_tailed(mean / standard_error, df),
        p_value_randomization: randomization_two_tailed(&differences, mean),
        sample_size: n,
    })
}

/// `s / sqrt(n)` with the sample (n-1) standard deviation.
fn standard_error(values: &[f64], mean: f64) -> f64 {
    let sum_squares = values.iter().fold(0.0, |sum, v| {
        let d = v - mean;
        sum + d * d
    });
    let variance = sum_squares / (values.len() - 1) as f64;
    (variance / values.len() as f64).sqrt()
}

/// One `next_long` feeds 64 sign flips, LSB first; bit 0 keeps the sign.
fn randomization_two_tailed(differences: &[f64], observed_mean: f64) -> f64 {
    let observed = observed_mean.abs();
    let mut random = JavaRandom::new(SEED);
    let n = differences.len() as f64;
    let mut extreme = 0usize;
    for _ in 0..PERMUTATIONS {
        let mut sum = 0.0;
        for chunk in differences.chunks(64) {
            let mut bits = random.next_long() as u64;
            for &d in chunk {
                sum += if bits & 1 == 0 { d } else { -d };
                bits >>= 1;
            }
        }
        if (sum / n).abs() >= observed {
            extreme += 1;
        }
    }
    (extreme as f64 + 1.0) / (PERMUTATIONS as f64 + 1.0)
}

/// Two-sided p-value of Student's t: `I_x(df/2, 1/2)` with `x = df / (df + t^2)`.
pub fn student_t_two_tailed(t: f64, df: u32) -> f64 {
    if df == 0 {
        return 1.0;
    }
    if t.is_infinite() {
        return 0.0;
    }
    let df = f64::from(df);
    regularized_incomplete_beta(df / 2.0, 0.5, df / (df + t * t))
}

/// The 97.5 % quantile, found by bisecting [`student_t_two_tailed`].
pub fn student_t_quantile_975(df: u32) -> f64 {
    if df == 0 {
        return 0.0;
    }
    let (mut low, mut high) = (0.0f64, 1000.0f64);
    for _ in 0..200 {
        let mid = 0.5 * (low + high);
        if student_t_two_tailed(mid, df) > ALPHA {
            low = mid;
        } else {
            high = mid;
        }
    }
    0.5 * (low + high)
}

pub(crate) fn regularized_incomplete_beta(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let front = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (-x).ln_1p()).exp();
    // Swap sides where the continued fraction converges slowly.
    if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_continued_fraction(a, b, x) / a
    } else {
        1.0 - front * beta_continued_fraction(b, a, 1.0 - x) / b
    }
}

/// Modified Lentz algorithm.
fn beta_continued_fraction(a: f64, b: f64, x: f64) -> f64 {
    const TINY: f64 = 1e-30;
    const EPSILON: f64 = 3e-16;
    let guard = |v: f64| if v.abs() < TINY { TINY } else { v };

    let qab = a + b;
    let qap = a + 1.0;
    let qam = a - 1.0;
    let mut c = 1.0;
    let mut d = 1.0 / guard(1.0 - qab * x / qap);
    let mut result = d;
    for m in 1..=300 {
        let m = f64::from(m);
        let m2 = 2.0 * m;

        let even = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 / guard(1.0 + even * d);
        c = guard(1.0 + even / c);
        result *= d * c;

        let odd = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 / guard(1.0 + odd * d);
        c = guard(1.0 + odd / c);
        let delta = d * c;
        result *= delta;

        if (delta - 1.0).abs() < EPSILON {
            break;
        }
    }
    result
}

/// Lanczos approximation (g = 7, 9 coefficients).
#[allow(clippy::excessive_precision)]
pub(crate) fn ln_gamma(z: f64) -> f64 {
    use std::f64::consts::PI;
    const COEFFICIENTS: [f64; 9] = [
        0.99999999999980993,
        676.5203681218851,
        -1259.1392167224028,
        771.32342877765313,
        -176.61502916214059,
        12.507343278686905,
        -0.13857109526572012,
        9.9843695780195716e-6,
        1.5056327351493116e-7,
    ];
    if z < 0.5 {
        // Euler reflection.
        return (PI / (PI * z).sin()).ln() - ln_gamma(1.0 - z);
    }
    let x = z - 1.0;
    let mut series = COEFFICIENTS[0];
    for (i, c) in COEFFICIENTS.iter().enumerate().skip(1) {
        series += c / (x + i as f64);
    }
    let t = x + 7.5;
    0.5 * (2.0 * PI).ln() + (x + 0.5) * t.ln() - t + series.ln()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn close(expected: f64, actual: f64, tolerance: f64) {
        assert!(
            (expected - actual).abs() <= tolerance,
            "expected {expected}, got {actual}"
        );
    }

    // Expected values come from closed forms, not from another statistics library.

    #[test]
    fn closed_forms_df_1_and_2() {
        for t in [0.1, 0.5, 1.0, 2.0, 5.0, 12.7062, 50.0] {
            close(
                1.0 - (2.0 / PI) * f64::atan(t),
                student_t_two_tailed(t, 1),
                1e-12,
            );
        }
        for t in [0.1, 0.5, 1.0, 2.0, 4.30265, 20.0] {
            close(
                1.0 - t / f64::sqrt(2.0 + t * t),
                student_t_two_tailed(t, 2),
                1e-12,
            );
        }
    }

    #[test]
    fn distribution_shape() {
        for df in [1, 2, 5, 30, 199, 1000] {
            close(1.0, student_t_two_tailed(0.0, df), 1e-9);
        }
        for df in [1, 3, 17, 199] {
            close(
                student_t_two_tailed(2.5, df),
                student_t_two_tailed(-2.5, df),
                1e-9,
            );
        }
        let mut previous = 1.0;
        for step in 0..=24 {
            let p = student_t_two_tailed(f64::from(step) * 0.25, 10);
            assert!(p <= previous + 1e-9);
            previous = p;
        }
        assert!(student_t_two_tailed(2.0, 1) > student_t_two_tailed(2.0, 10));
        assert!(student_t_two_tailed(2.0, 10) > student_t_two_tailed(2.0, 1000));
    }

    #[test]
    fn quantiles() {
        for (df, expected) in [
            (1, 12.70620),
            (2, 4.30265),
            (5, 2.57058),
            (10, 2.22814),
            (30, 2.04227),
            (120, 1.97993),
        ] {
            close(expected, student_t_quantile_975(df), 1e-5);
        }
        for df in [1, 2, 7, 42, 199] {
            close(
                ALPHA,
                student_t_two_tailed(student_t_quantile_975(df), df),
                1e-9,
            );
        }
        assert!(student_t_quantile_975(1000) < student_t_quantile_975(10));
        close(1.96, student_t_quantile_975(100_000), 1e-3);
    }

    #[test]
    fn beta_and_ln_gamma() {
        for x in [0.0, 0.1, 0.25, 0.5, 0.75, 0.99, 1.0] {
            close(x, regularized_incomplete_beta(1.0, 1.0, x), 1e-12);
        }
        close(
            1.0 - regularized_incomplete_beta(2.5, 0.5, 0.7),
            regularized_incomplete_beta(0.5, 2.5, 0.3),
            1e-12,
        );
        close(0.0, ln_gamma(1.0), 1e-10);
        close(0.0, ln_gamma(2.0), 1e-10);
        close(24f64.ln(), ln_gamma(5.0), 1e-10);
        close(3_628_800f64.ln(), ln_gamma(11.0), 1e-9);
        close(0.5 * PI.ln(), ln_gamma(0.5), 1e-10);
    }

    #[test]
    fn identical_series() {
        let s = [1.0, 0.5, 0.25, 1.0, 0.0];
        let r = paired_test(&s, &s).unwrap();
        close(0.0, r.mean_difference, 1e-9);
        close(1.0, r.p_value_t_test, 1e-9);
        close(1.0, r.p_value_randomization, 1e-9);
        assert!(!r.is_significant() && !r.tests_disagree());
    }

    #[test]
    fn consistent_improvement_is_significant() {
        let b: Vec<f64> = (0..40).map(|i| 0.5 + 0.01 * f64::from(i)).collect();
        let a: Vec<f64> = b.iter().map(|v| v + 0.10).collect();
        let r = paired_test(&a, &b).unwrap();
        close(0.10, r.mean_difference, 1e-9);
        assert!(r.is_significant() && !r.tests_disagree());
        assert!(r.confidence_low > 0.0);
    }

    #[test]
    fn noisy_difference_is_not_significant() {
        let a = [1.0, 0.0, 1.0, 0.0, 0.5, 1.0, 0.0, 0.2];
        let b = [0.0, 1.0, 1.0, 0.0, 0.5, 0.0, 1.0, 0.3];
        let r = paired_test(&a, &b).unwrap();
        assert!(!r.is_significant());
        assert!(r.confidence_low < 0.0 && r.confidence_high > 0.0);
    }

    #[test]
    fn mean_difference_and_centred_interval() {
        let a = [1.0, 0.5, 0.2];
        let b = [0.5, 0.5, 0.1];
        let r = paired_test(&a, &b).unwrap();
        close(
            (1.0 + 0.5 + 0.2) / 3.0 - (0.5 + 0.5 + 0.1) / 3.0,
            r.mean_difference,
            1e-12,
        );
        close(
            r.mean_difference,
            (r.confidence_low + r.confidence_high) / 2.0,
            1e-12,
        );
    }

    #[test]
    fn randomization_p_value_has_a_floor() {
        // Varying but always positive differences: no flip reaches the observed mean.
        let a = [1.0; 60];
        let b: Vec<f64> = (0..60).map(|i| f64::from(i % 4) * 0.01).collect();
        let r = paired_test(&a, &b).unwrap();
        close(
            1.0 / (PERMUTATIONS as f64 + 1.0),
            r.p_value_randomization,
            1e-12,
        );
    }

    #[test]
    fn reproducible_and_antisymmetric() {
        let a = [1.0, 0.5, 0.33, 0.25, 0.6, 0.9];
        let b = [0.5, 0.5, 0.20, 0.25, 0.4, 0.3];
        let forward = paired_test(&a, &b).unwrap();
        assert_eq!(forward, paired_test(&a, &b).unwrap());
        let reversed = paired_test(&b, &a).unwrap();
        close(-forward.mean_difference, reversed.mean_difference, 1e-12);
        close(forward.p_value_t_test, reversed.p_value_t_test, 1e-12);
        close(
            forward.p_value_randomization,
            reversed.p_value_randomization,
            1e-12,
        );
    }

    #[test]
    fn degenerate_inputs() {
        assert_eq!(paired_test(&[1.0, 0.5], &[1.0]), Err(LengthMismatch));
        let one = paired_test(&[1.0], &[0.0]).unwrap();
        close(1.0, one.mean_difference, 1e-9);
        close(1.0, one.p_value_t_test, 1e-9);
        assert!(!one.is_significant());
        let constant = paired_test(&[1.0; 3], &[0.5; 3]).unwrap();
        close(0.5, constant.mean_difference, 1e-9);
        close(0.0, constant.p_value_t_test, 1e-9);
        assert!(constant.is_significant());
    }
}
