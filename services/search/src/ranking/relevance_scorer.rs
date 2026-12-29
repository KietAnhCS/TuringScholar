use indexmap::IndexMap;

use super::bm25f::Bm25fScorer;
use crate::index::SearchIndex;
use crate::model::DocId;

/// Query term -> frequency, in first-seen order (deterministic summation).
pub type QueryTerms = IndexMap<String, u32>;

pub type DocumentScorer<'a> = Box<dyn Fn(DocId) -> f64 + 'a>;

pub trait RelevanceScorer: Send + Sync {
    fn name(&self) -> String;

    /// Does the per-query work once; the closure scores one document.
    fn prepare<'a>(&'a self, terms: &QueryTerms, index: &'a dyn SearchIndex) -> DocumentScorer<'a>;

    fn prepare_with_query<'a>(
        &'a self,
        original: &str,
        terms: &QueryTerms,
        index: &'a dyn SearchIndex,
    ) -> DocumentScorer<'a> {
        self.prepare(terms, index)
    }

    fn score(&self, terms: &QueryTerms, doc: DocId, index: &dyn SearchIndex) -> f64 {
        self.prepare(terms, index)(doc)
    }

    /// `Some` only for an unwrapped BM25F scorer (the ranker's tiered path).
    fn as_bm25f(&self) -> Option<&Bm25fScorer> {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RankingError {
    #[error("{0}")]
    InvalidParameter(String),
    #[error("unknown scorer type: {0}")]
    UnknownScorer(String),
    #[error("BM25F requires field postings; rebuild the index")]
    MissingFieldIndex,
}
