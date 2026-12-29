
use std::cmp::Ordering;
use std::collections::HashMap;

use super::query_syllables::QuerySyllables;
use super::relevance_scorer::{QueryTerms, RelevanceScorer};
use super::snippet::SnippetBuilder;
use crate::datastructure::top_k;
use crate::index::SearchIndex;
use crate::model::{DocId, WebDocument};

#[derive(Debug, Clone, PartialEq)]
pub struct RankedResult {
    pub document: WebDocument,
    pub final_score: f64,
    pub page_rank_score: f64,
    pub snippet: String,
}

/// A ranked document before its text is copied and its snippet built.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ordered {
    pub doc_id: DocId,
    pub final_score: f64,
    pub page_rank_score: f64,
}

struct Scored<'a> {
    document: &'a WebDocument,
    final_score: f64,
    page_rank_score: f64,
    tier: u8,
    field_score: f64,
    quality_score: f64,
}

/// Greater is better; a lower doc id wins ties.
fn compare(a: &Scored<'_>, b: &Scored<'_>) -> Ordering {
    a.tier
        .cmp(&b.tier)
        .then_with(|| a.field_score.total_cmp(&b.field_score))
        .then_with(|| a.quality_score.total_cmp(&b.quality_score))
        .then_with(|| b.document.doc_id.cmp(&a.document.doc_id))
}

#[derive(Default)]
pub struct ResultRanker {
    snippet_builder: SnippetBuilder,
}

impl ResultRanker {
    pub fn new(snippet_builder: SnippetBuilder) -> Self {
        Self { snippet_builder }
    }

    /// Panics, like `prepare`, if the scorer is BM25F and the index has no field index.
    #[allow(clippy::too_many_arguments)]
    pub fn rank(
        &self,
        candidates: &[DocId],
        terms: &QueryTerms,
        index: &dyn SearchIndex,
        scorer: &dyn RelevanceScorer,
        page_rank: &HashMap<DocId, f64>,
        top_n: usize,
        original_query: &str,
    ) -> Vec<RankedResult> {
        let ordered = self.order(
            candidates,
            terms,
            index,
            scorer,
            page_rank,
            top_n,
            original_query,
        );
        self.present(&ordered, terms, index)
    }

    /// The ranking alone, cheap enough for a deep list. Panics like `rank`.
    #[allow(clippy::too_many_arguments)]
    pub fn order(
        &self,
        candidates: &[DocId],
        terms: &QueryTerms,
        index: &dyn SearchIndex,
        scorer: &dyn RelevanceScorer,
        page_rank: &HashMap<DocId, f64>,
        top_n: usize,
        original_query: &str,
    ) -> Vec<Ordered> {
        let fields = scorer.as_bm25f().map(|bm25f| {
            bm25f
                .prepare_details(original_query, terms, index)
                .unwrap_or_else(|e| panic!("{e}"))
        });
        let prepared = match fields {
            Some(_) => None,
            None => Some(scorer.prepare_with_query(original_query, terms, index)),
        };

        let scored = candidates.iter().filter_map(|&doc_id| {
            let document = index.document(doc_id)?;
            let page_rank_score = page_rank.get(&doc_id).copied().unwrap_or(0.0);
            Some(if let Some(fields) = &fields {
                let detail = fields.explain(doc_id);
                Scored {
                    document,
                    final_score: detail.final_score,
                    page_rank_score,
                    tier: detail.tier,
                    field_score: detail.field_score,
                    quality_score: detail.quality_score,
                }
            } else {
                let score = prepared.as_ref().map_or(0.0, |score| score(doc_id));
                Scored {
                    document,
                    final_score: score,
                    page_rank_score,
                    tier: 0,
                    field_score: score,
                    quality_score: page_rank_score,
                }
            })
        });

        top_k(scored, top_n, compare)
            .into_iter()
            .map(|c| Ordered {
                doc_id: c.document.doc_id,
                final_score: c.final_score,
                page_rank_score: c.page_rank_score,
            })
            .collect()
    }

    /// Adds the document and the snippet, in the given order.
    pub fn present(
        &self,
        ordered: &[Ordered],
        terms: &QueryTerms,
        index: &dyn SearchIndex,
    ) -> Vec<RankedResult> {
        let syllables = QuerySyllables::from_terms(terms.keys().map(String::as_str));
        ordered
            .iter()
            .filter_map(|c| {
                Some(RankedResult {
                    document: index.document(c.doc_id)?.clone(),
                    final_score: c.final_score,
                    page_rank_score: c.page_rank_score,
                    snippet: self
                        .snippet_builder
                        .build(&index.body_text(c.doc_id), &syllables),
                })
            })
            .collect()
    }
}
