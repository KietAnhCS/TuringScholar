
use std::collections::HashMap;
use std::sync::Arc;

use crate::index::SearchIndex;
use crate::model::DocId;
use crate::ranking::{DocumentScorer, QueryTerms, RankingError, RelevanceScorer};

/// Multiplies the inner score by up to `1 + weight`, linear in crawl time.
pub struct RecencyBoostScorer {
    inner: Box<dyn RelevanceScorer>,
    crawled_at: Arc<HashMap<DocId, i64>>,
    weight: f64,
    min: i64,
    range: i64,
}

impl RecencyBoostScorer {
    pub fn new(
        inner: Box<dyn RelevanceScorer>,
        crawled_at: Arc<HashMap<DocId, i64>>,
        weight: f64,
    ) -> Result<Self, RankingError> {
        if weight < 0.0 {
            return Err(RankingError::InvalidParameter(format!(
                "weight phai >= 0, nhan duoc: {weight}"
            )));
        }
        let min = crawled_at.values().copied().min().unwrap_or(0);
        let max = crawled_at.values().copied().max().unwrap_or(min);
        let range = max.saturating_sub(min).max(1);
        Ok(Self {
            inner,
            crawled_at,
            weight,
            min,
            range,
        })
    }
}

impl RelevanceScorer for RecencyBoostScorer {
    fn name(&self) -> String {
        format!("{} + recency x{:.2}", self.inner.name(), self.weight)
    }

    fn prepare<'a>(&'a self, terms: &QueryTerms, index: &'a dyn SearchIndex) -> DocumentScorer<'a> {
        let base = self.inner.prepare(terms, index);
        if self.weight == 0.0 || self.crawled_at.is_empty() {
            return base;
        }
        Box::new(move |doc| {
            let score = base(doc);
            if score == 0.0 {
                return score;
            }
            let Some(&millis) = self.crawled_at.get(&doc) else {
                return score;
            };
            let position = millis.saturating_sub(self.min) as f64 / self.range as f64;
            score * (1.0 + self.weight * position.clamp(0.0, 1.0))
        })
    }
}
