
//! Runs a query through the real search path (parse, resolve candidates, rank) with a
//! swappable ranking configuration, so an experiment changes exactly one thing.

use std::collections::HashMap;
use std::sync::Arc;

use crate::index::{SearchIndex, Tokenizer};
use crate::model::DocId;
use crate::query::{MatchRule, QueryParser, resolve, resolve_with};
use crate::ranking::decorator::{PageRankBoostScorer, TitleBoostScorer};
use crate::ranking::{RelevanceScorer, ResultRanker, ScorerFactory};

pub struct RankingConfig {
    pub label: String,
    pub scorer: Arc<dyn RelevanceScorer>,
}

impl RankingConfig {
    /// What the server runs with its default settings: BM25F, PageRank and recency.
    pub fn production(
        label: &str,
        index: &dyn SearchIndex,
        page_rank: &Arc<HashMap<DocId, f64>>,
    ) -> Self {
        let crawled_at = index
            .all_documents()
            .iter()
            .filter_map(|(&id, d)| d.date().map(|t| (id, t.timestamp_millis())))
            .collect();
        let scorer = ScorerFactory::default()
            .create(page_rank.clone(), Arc::new(crawled_at))
            .expect("default parameters are valid");
        Self {
            label: label.to_owned(),
            scorer: Arc::from(scorer),
        }
    }

    /// Wraps `base` in the PageRank and title decorators; a weight of 0 leaves one out.
    ///
    /// Panics if a decorator rejects its (positive) weight.
    pub fn of(
        label: &str,
        base: Box<dyn RelevanceScorer>,
        page_rank: Arc<HashMap<DocId, f64>>,
        page_rank_weight: f64,
        title_weight: f64,
    ) -> Self {
        let mut scorer = base;
        if page_rank_weight > 0.0 && !page_rank.is_empty() {
            scorer = Box::new(
                PageRankBoostScorer::new(scorer, page_rank, page_rank_weight)
                    .expect("valid PageRank weight"),
            );
        }
        if title_weight > 0.0 {
            scorer =
                Box::new(TitleBoostScorer::new(scorer, title_weight).expect("valid title weight"));
        }
        Self {
            label: label.to_owned(),
            scorer: Arc::from(scorer),
        }
    }
}

pub struct EvaluationHarness<'a> {
    index: &'a dyn SearchIndex,
    page_rank: &'a HashMap<DocId, f64>,
    query_parser: QueryParser,
    ranker: ResultRanker,
}

impl<'a> EvaluationHarness<'a> {
    pub fn new(index: &'a dyn SearchIndex, page_rank: &'a HashMap<DocId, f64>) -> Self {
        Self {
            index,
            page_rank,
            query_parser: QueryParser::default(),
            ranker: ResultRanker::default(),
        }
    }
    /// `tokenizer` must be the one the index was built with.
    pub fn with_tokenizer(
        index: &'a dyn SearchIndex,
        page_rank: &'a HashMap<DocId, f64>,
        tokenizer: Arc<dyn Tokenizer>,
    ) -> Self {
        Self {
            index,
            page_rank,
            query_parser: QueryParser::new(tokenizer),
            ranker: ResultRanker::default(),
        }
    }
    /// Ranked URLs. URLs, not doc ids, because qrels must survive a re-crawl.
    pub fn search(&self, query: &str, config: &RankingConfig, top_n: usize) -> Vec<String> {
        let parsed = self.query_parser.parse(query);
        let resolved = resolve(self.index, &parsed, true);
        if resolved.candidate_doc_ids.is_empty() {
            return Vec::new();
        }
        self.ranker
            .rank(
                &resolved.candidate_doc_ids,
                &resolved.query_term_frequency,
                self.index,
                config.scorer.as_ref(),
                self.page_rank,
                top_n,
                &parsed.normalized_text,
            )
            .into_iter()
            .map(|result| result.document.url)
            .collect()
    }
    /// Ranked doc ids under a given match rule.
    pub fn search_ids(
        &self,
        query: &str,
        config: &RankingConfig,
        rule: MatchRule,
        top_n: usize,
    ) -> Vec<DocId> {
        let parsed = self.query_parser.parse(query);
        let resolved = resolve_with(self.index, &parsed, true, rule);
        if resolved.candidate_doc_ids.is_empty() {
            return Vec::new();
        }
        self.ranker
            .order(
                &resolved.candidate_doc_ids,
                &resolved.query_term_frequency,
                self.index,
                config.scorer.as_ref(),
                self.page_rank,
                top_n,
                &parsed.normalized_text,
            )
            .into_iter()
            .map(|r| r.doc_id)
            .collect()
    }
    /// Matching documents before the top-N cut.
    pub fn candidate_count(&self, query: &str) -> usize {
        let parsed = self.query_parser.parse(query);
        resolve(self.index, &parsed, true).candidate_doc_ids.len()
    }
}
