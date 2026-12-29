
use std::collections::HashMap;
use std::sync::Arc;

use super::bm25::Bm25Scorer;
use super::bm25f::Bm25fScorer;
use super::decorator::{PageRankBoostScorer, RecencyBoostScorer, TitleBoostScorer};
use super::relevance_scorer::{RankingError, RelevanceScorer};
use super::settings::RankingSettings;
use super::tfidf::TfIdfScorer;
use crate::model::DocId;

#[derive(Debug, Clone)]
pub struct ScorerFactory {
    pub scorer_type: String,
    pub k1: f64,
    pub b: f64,
    pub page_rank_weight: f64,
    pub title_weight: f64,
    pub recency_weight: f64,
    pub settings: RankingSettings,
}

impl Default for ScorerFactory {
    fn default() -> Self {
        Self {
            scorer_type: "bm25f".into(),
            k1: 1.2,
            b: 0.75,
            page_rank_weight: 0.30,
            title_weight: 0.10,
            recency_weight: 0.20,
            settings: RankingSettings::default(),
        }
    }
}

impl ScorerFactory {
    pub fn accent_insensitive(&self) -> bool {
        self.settings.accent_insensitive
    }

    pub fn create_base(&self) -> Result<Box<dyn RelevanceScorer>, RankingError> {
        Ok(match self.scorer_type.trim().to_lowercase().as_str() {
            "bm25f" => Box::new(Bm25fScorer::new(self.settings.clone(), self.k1, self.b)?),
            "bm25" => Box::new(Bm25Scorer::new(self.k1, self.b)?),
            "tfidf" | "tf-idf" => Box::new(TfIdfScorer),
            _ => return Err(RankingError::UnknownScorer(self.scorer_type.clone())),
        })
    }

    /// BM25F takes PageRank and recency as tie-break signals; the others get boost decorators.
    pub fn create(
        &self,
        page_rank: Arc<HashMap<DocId, f64>>,
        crawled_at: Arc<HashMap<DocId, i64>>,
    ) -> Result<Box<dyn RelevanceScorer>, RankingError> {
        let mut scorer = self.create_base()?;
        if scorer.as_bm25f().is_some() {
            return Ok(Box::new(Bm25fScorer::with_signals(
                self.settings.clone(),
                self.k1,
                self.b,
                page_rank,
                crawled_at,
                self.page_rank_weight,
                self.recency_weight,
            )?));
        }
        if self.page_rank_weight > 0.0 && !page_rank.is_empty() {
            scorer = Box::new(PageRankBoostScorer::new(
                scorer,
                page_rank,
                self.page_rank_weight,
            )?);
        }
        if self.title_weight > 0.0 {
            scorer = Box::new(TitleBoostScorer::new(scorer, self.title_weight)?);
        }
        if self.recency_weight > 0.0 && !crawled_at.is_empty() {
            scorer = Box::new(RecencyBoostScorer::new(
                scorer,
                crawled_at,
                self.recency_weight,
            )?);
        }
        Ok(scorer)
    }
}
