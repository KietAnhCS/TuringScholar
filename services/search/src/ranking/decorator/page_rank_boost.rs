
use std::collections::HashMap;
use std::sync::Arc;

use crate::index::SearchIndex;
use crate::model::DocId;
use crate::ranking::{DocumentScorer, QueryTerms, RankingError, RelevanceScorer};

/// Multiplies the inner score by up to `1 + weight` on a log PageRank scale.
pub struct PageRankBoostScorer {
    inner: Box<dyn RelevanceScorer>,
    scores: Arc<HashMap<DocId, f64>>,
    weight: f64,
    min: f64,
    log_range: f64,
}

impl PageRankBoostScorer {
    pub fn new(
        inner: Box<dyn RelevanceScorer>,
        scores: Arc<HashMap<DocId, f64>>,
        weight: f64,
    ) -> Result<Self, RankingError> {
        if weight < 0.0 {
            return Err(RankingError::InvalidParameter(format!(
                "weight phai >= 0, nhan duoc: {weight}"
            )));
        }
        let min = scores
            .values()
            .copied()
            .filter(|&v| v > 0.0)
            .reduce(f64::min)
            .unwrap_or(1e-9);
        let max = scores.values().copied().reduce(f64::max).unwrap_or(min);
        let log_range = (max / min).ln_1p().max(1e-9);
        Ok(Self {
            inner,
            scores,
            weight,
            min,
            log_range,
        })
    }
}

impl RelevanceScorer for PageRankBoostScorer {
    fn name(&self) -> String {
        format!("{} + PR x{:.2}", self.inner.name(), self.weight)
    }

    fn prepare<'a>(&'a self, terms: &QueryTerms, index: &'a dyn SearchIndex) -> DocumentScorer<'a> {
        let base = self.inner.prepare(terms, index);
        if self.weight == 0.0 {
            return base;
        }
        Box::new(move |doc| {
            let score = base(doc);
            if score == 0.0 {
                return score;
            }
            let page_rank = self.scores.get(&doc).copied().unwrap_or(self.min);
            score * (1.0 + self.weight * ((page_rank / self.min).ln_1p() / self.log_range))
        })
    }
}
