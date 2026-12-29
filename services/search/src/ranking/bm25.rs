
use super::relevance_scorer::{DocumentScorer, QueryTerms, RankingError, RelevanceScorer};
use crate::index::SearchIndex;

pub const DEFAULT_K1: f64 = 1.2;
pub const DEFAULT_B: f64 = 0.75;

#[derive(Debug, Clone)]
pub struct Bm25Scorer {
    k1: f64,
    b: f64,
}

impl Bm25Scorer {
    pub fn new(k1: f64, b: f64) -> Result<Self, RankingError> {
        if k1 < 0.0 {
            return Err(RankingError::InvalidParameter(format!(
                "k1 phai >= 0, nhan duoc: {k1}"
            )));
        }
        if !(0.0..=1.0).contains(&b) {
            return Err(RankingError::InvalidParameter(format!(
                "b phai trong [0, 1], nhan duoc: {b}"
            )));
        }
        Ok(Self { k1, b })
    }

    pub fn idf(total: usize, df: usize) -> f64 {
        if df == 0 || total == 0 {
            return 0.0;
        }
        let (n, df) = (total as f64, df as f64);
        (1.0 + (n - df + 0.5) / (df + 0.5)).ln()
    }
}

impl Default for Bm25Scorer {
    fn default() -> Self {
        Self {
            k1: DEFAULT_K1,
            b: DEFAULT_B,
        }
    }
}

impl RelevanceScorer for Bm25Scorer {
    fn name(&self) -> String {
        format!("BM25(k1={:.1},b={:.2})", self.k1, self.b)
    }

    fn prepare<'a>(&'a self, terms: &QueryTerms, index: &'a dyn SearchIndex) -> DocumentScorer<'a> {
        let total = index.total_docs();
        let average = index.average_doc_length();
        if total == 0 || average <= 0.0 {
            return Box::new(|_| 0.0);
        }
        let kept: Vec<(String, f64)> = terms
            .keys()
            .filter_map(|term| {
                let df = index.document_frequency(term);
                (df != 0).then(|| (term.clone(), Self::idf(total, df)))
            })
            .collect();
        if kept.is_empty() {
            return Box::new(|_| 0.0);
        }
        let (k1, b) = (self.k1, self.b);
        Box::new(move |doc_id| {
            let length_norm = k1 * (1.0 - b + b * (f64::from(index.doc_length(doc_id)) / average));
            let mut sum = 0.0;
            for (term, idf) in &kept {
                let tf = index.term_frequency(term, doc_id);
                if tf == 0 {
                    continue;
                }
                let tf = f64::from(tf);
                sum += idf * (tf * (k1 + 1.0)) / (tf + length_norm);
            }
            sum
        })
    }
}
