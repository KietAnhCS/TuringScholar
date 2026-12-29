
//! IR quality metrics over ranked URL lists. An unlabelled URL has grade 0; grade >= 1 is
//! relevant for the binary metrics, only nDCG uses the levels.

use indexmap::IndexMap;

pub const RELEVANT_THRESHOLD: i32 = 1;
pub type Qrels = IndexMap<String, i32>;

fn grade_of(qrels: &Qrels, url: &str) -> i32 {
    qrels.get(url).copied().unwrap_or(0)
}

fn is_relevant(qrels: &Qrels, url: &str) -> bool {
    grade_of(qrels, url) >= RELEVANT_THRESHOLD
}

fn hits_at_k(ranked: &[String], qrels: &Qrels, k: usize) -> usize {
    ranked
        .iter()
        .take(k)
        .filter(|url| is_relevant(qrels, url))
        .count()
}

/// The denominator is always `k`, so returning too few results is penalised.
pub fn precision_at_k(ranked: &[String], qrels: &Qrels, k: usize) -> f64 {
    if k == 0 {
        return 0.0;
    }
    hits_at_k(ranked, qrels, k) as f64 / k as f64
}

pub fn recall_at_k(ranked: &[String], qrels: &Qrels, k: usize) -> f64 {
    let total = count_relevant(qrels);
    if total == 0 || k == 0 {
        return 0.0;
    }
    hits_at_k(ranked, qrels, k) as f64 / total as f64
}

pub fn count_relevant(qrels: &Qrels) -> usize {
    qrels.values().filter(|&&g| g >= RELEVANT_THRESHOLD).count()
}

pub fn average_precision(ranked: &[String], qrels: &Qrels) -> f64 {
    let total = count_relevant(qrels);
    if total == 0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut hits = 0usize;
    for (i, url) in ranked.iter().enumerate() {
        if is_relevant(qrels, url) {
            hits += 1;
            sum += hits as f64 / (i + 1) as f64;
        }
    }
    sum / total as f64
}

pub fn mean_average_precision(values: &[f64]) -> f64 {
    mean(values)
}

fn gain(grade: i32) -> f64 {
    2f64.powi(grade) - 1.0
}

/// `log2(rank + 1)`, computed as Java does (`ln / ln 2`) to match the last bit.
fn discount(zero_based: usize) -> f64 {
    ((zero_based + 2) as f64).ln() / 2f64.ln()
}

fn dcg(grades: impl Iterator<Item = i32>) -> f64 {
    grades
        .enumerate()
        .fold(0.0, |sum, (i, g)| sum + gain(g) / discount(i))
}

/// `DCG@k / IDCG@k`; the ideal ordering uses every judged grade.
pub fn ndcg_at_k(ranked: &[String], qrels: &Qrels, k: usize) -> f64 {
    if k == 0 {
        return 0.0;
    }
    let actual = dcg(ranked.iter().take(k).map(|url| grade_of(qrels, url)));
    let mut ideal: Vec<i32> = qrels.values().copied().collect();
    ideal.sort_unstable_by(|a, b| b.cmp(a));
    let idcg = dcg(ideal.into_iter().take(k));
    if idcg == 0.0 { 0.0 } else { actual / idcg }
}

/// `1 / rank` of the first relevant result, 0 if none.
pub fn reciprocal_rank(ranked: &[String], qrels: &Qrels) -> f64 {
    ranked
        .iter()
        .position(|url| is_relevant(qrels, url))
        .map_or(0.0, |i| 1.0 / (i + 1) as f64)
}

/// `1 / rank` of the single target document, 0 if absent.
pub fn reciprocal_rank_of(ranked: &[String], target_url: &str) -> f64 {
    ranked
        .iter()
        .position(|url| url == target_url)
        .map_or(0.0, |i| 1.0 / (i + 1) as f64)
}

pub fn mean_reciprocal_rank(values: &[f64]) -> f64 {
    mean(values)
}

/// 1 if the target is in the top `k`, else 0.
pub fn success_at_k(ranked: &[String], target_url: &str, k: usize) -> f64 {
    if ranked.iter().take(k).any(|url| url == target_url) {
        1.0
    } else {
        0.0
    }
}

pub fn f1_at_k(ranked: &[String], qrels: &Qrels, k: usize) -> f64 {
    let p = precision_at_k(ranked, qrels, k);
    let r = recall_at_k(ranked, qrels, k);
    if p + r == 0.0 {
        0.0
    } else {
        2.0 * p * r / (p + r)
    }
}

/// Summed in order; 0 for an empty slice.
pub fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().fold(0.0, |sum, v| sum + v) / values.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(urls: &[&str]) -> Vec<String> {
        urls.iter().map(|s| s.to_string()).collect()
    }

    fn qrels(pairs: &[(&str, i32)]) -> Qrels {
        pairs.iter().map(|&(u, g)| (u.to_string(), g)).collect()
    }

    fn close(expected: f64, actual: f64) {
        assert!(
            (expected - actual).abs() <= 1e-9,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn precision_at_k_values() {
        let ranked = list(&["d1", "d2", "d3", "d4", "d5"]);
        let q = qrels(&[("d1", 1), ("d3", 1), ("d5", 2)]);
        close(1.0, precision_at_k(&ranked, &q, 1));
        close(2.0 / 3.0, precision_at_k(&ranked, &q, 3));
        close(0.6, precision_at_k(&ranked, &q, 5));
        close(0.0, precision_at_k(&ranked, &q, 0));
        // Divides by k, not by the result count.
        close(
            0.4,
            precision_at_k(&list(&["d1", "d2"]), &qrels(&[("d1", 1), ("d2", 1)]), 5),
        );
        close(0.0, precision_at_k(&list(&["a", "b"]), &qrels(&[]), 2));
    }

    #[test]
    fn recall_values() {
        let q = qrels(&[("d1", 1), ("d3", 1), ("d5", 1), ("d9", 1)]);
        close(0.5, recall_at_k(&list(&["d1", "d2", "d3"]), &q, 3));
        close(0.0, recall_at_k(&list(&["d1"]), &qrels(&[("d1", 0)]), 5));
    }

    #[test]
    fn average_precision_values() {
        let ranked = list(&["d1", "d2", "d3", "d4", "d5"]);
        close(
            0.7555555555,
            average_precision(&ranked, &qrels(&[("d1", 1), ("d3", 1), ("d5", 1)])),
        );
        let perfect = qrels(&[("d1", 1), ("d2", 1), ("d3", 1)]);
        close(
            1.0,
            average_precision(&list(&["d1", "d2", "d3", "d4"]), &perfect),
        );
        let missed = qrels(&[("d1", 1), ("d3", 1), ("d7", 1), ("d8", 1)]);
        close(
            0.4166666666,
            average_precision(&list(&["d1", "d2", "d3"]), &missed),
        );
    }

    #[test]
    fn average_precision_is_order_sensitive() {
        let q = qrels(&[("d1", 1), ("d2", 1)]);
        let good = list(&["d1", "d2", "x", "x2"]);
        let bad = list(&["x", "x2", "d1", "d2"]);
        close(precision_at_k(&good, &q, 4), precision_at_k(&bad, &q, 4));
        assert!(average_precision(&good, &q) > average_precision(&bad, &q));
    }

    #[test]
    fn ndcg_values() {
        let ranked = list(&["d1", "d2", "d3"]);
        close(
            0.9639404333,
            ndcg_at_k(&ranked, &qrels(&[("d1", 2), ("d2", 0), ("d3", 1)]), 3),
        );
        close(
            1.0,
            ndcg_at_k(&ranked, &qrels(&[("d1", 2), ("d2", 1), ("d3", 0)]), 3),
        );
        let q = qrels(&[("hi", 2), ("lo", 1)]);
        assert!(ndcg_at_k(&list(&["hi", "lo"]), &q, 2) > ndcg_at_k(&list(&["lo", "hi"]), &q, 2));
        close(0.0, ndcg_at_k(&list(&["d1"]), &qrels(&[]), 10));
        let q = qrels(&[("d1", 2), ("d2", 1), ("d3", 0), ("d4", 2)]);
        let n = ndcg_at_k(&list(&["d3", "d1", "d2", "d4"]), &q, 4);
        assert!((0.0..=1.0).contains(&n), "{n}");
    }

    #[test]
    fn reciprocal_rank_and_success() {
        close(
            1.0 / 3.0,
            reciprocal_rank(&list(&["x", "y", "d3"]), &qrels(&[("d3", 1)])),
        );
        close(1.0, reciprocal_rank_of(&list(&["d1", "d2"]), "d1"));
        close(0.0, reciprocal_rank_of(&list(&["a", "b"]), "missing"));
        let ranked = list(&["a", "b", "c", "d", "target", "e"]);
        close(1.0, success_at_k(&ranked, "target", 5));
        close(0.0, success_at_k(&ranked, "target", 4));
    }

    #[test]
    fn means_and_f1() {
        close(0.75, mean_average_precision(&[1.0, 0.5]));
        close(0.5, mean_reciprocal_rank(&[1.0, 0.5, 0.0]));
        close(0.0, mean(&[]));
        let q = qrels(&[("d1", 1), ("d2", 1), ("d3", 1), ("d4", 1)]);
        close(0.6666666666, f1_at_k(&list(&["d1", "d2"]), &q, 2));
    }
}
