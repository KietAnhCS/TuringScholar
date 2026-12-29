
use std::collections::{BTreeMap, HashMap};

use crate::datastructure::SparseMatrix;
use crate::model::{DocId, WebDocument};

const DAMPING: f64 = 0.85;
const EPSILON: f64 = 1e-6;
const MAX_ITERATIONS: usize = 100;

#[derive(Debug, Clone, Default)]
pub struct PageRankResult {
    pub scores: HashMap<DocId, f64>,
    pub iterations: usize,
}

/// Power iteration over the in-corpus link graph. Dangling mass is spread evenly.
pub fn compute_page_rank(documents: &BTreeMap<DocId, WebDocument>) -> PageRankResult {
    let n = documents.len();
    if n == 0 {
        return PageRankResult::default();
    }
    // A duplicate URL keeps the last index.
    let url_to_index: HashMap<&str, usize> = documents
        .values()
        .enumerate()
        .map(|(i, d)| (d.url.as_str(), i))
        .collect();

    let mut incoming = SparseMatrix::new(n, n);
    let mut dangling = vec![false; n];
    for (idx, doc) in documents.values().enumerate() {
        let targets: Vec<usize> = doc
            .outlinks
            .iter()
            .filter_map(|link| url_to_index.get(link.as_str()).copied())
            .filter(|&target| target != idx)
            .collect();
        if targets.is_empty() {
            dangling[idx] = true;
            continue;
        }
        let weight = 1.0 / targets.len() as f64;
        for target in targets {
            incoming
                .set(target, idx, weight)
                .expect("indices are below n");
        }
    }
    incoming.freeze();

    let mut pr = vec![1.0 / n as f64; n];
    let teleport = (1.0 - DAMPING) / n as f64;
    let mut iterations = 0;
    let mut diff;
    loop {
        let dangling_sum = pr
            .iter()
            .zip(&dangling)
            .filter(|&(_, &d)| d)
            .fold(0.0, |sum, (p, _)| sum + p);
        let dangling_share = DAMPING * dangling_sum / n as f64;
        let links = incoming.multiply(&pr).expect("vector length is n");
        diff = 0.0;
        let mut next = Vec::with_capacity(n);
        for (link, old) in links.iter().zip(&pr) {
            let value = teleport + DAMPING * link + dangling_share;
            diff += f64::abs(value - old);
            next.push(value);
        }
        pr = next;
        iterations += 1;
        if !(diff >= EPSILON && iterations < MAX_ITERATIONS) {
            break;
        }
    }

    tracing::info!(
        "PageRank hoi tu sau {iterations} vong lap (diff cuoi = {diff:.2e}, nnz = {}, do thua = {:.4}%)",
        incoming.nnz(),
        incoming.density() * 100.0
    );
    PageRankResult {
        scores: documents.keys().copied().zip(pr).collect(),
        iterations,
    }
}
