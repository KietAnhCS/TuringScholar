
//! Known-item queries: pick a document, build a query from its most distinctive terms; that
//! document is the one correct answer.
//!
//! As in Java, the index's stored documents carry no body text, so terms come from the title
//! and meta description; `df` still counts the whole indexed text.

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;

use crate::index::{InvertedIndex, SearchIndex, Tokenizer, VietnameseTokenizer};
use crate::java_random::{JavaRandom, java_shuffle};
use crate::model::{DocId, WebDocument};
use crate::ranking::TfIdfScorer;

pub const MIN_DF: usize = 3;
pub const MAX_DF_RATIO: f64 = 0.10;
const TITLE_BOOST: f64 = 2.0;

#[derive(Debug, Clone, PartialEq)]
pub struct KnownItemQuery {
    pub query_text: String,
    pub target_url: String,
    pub target_doc_id: DocId,
    pub terms: Vec<String>,
}

pub struct KnownItemQueryGenerator {
    tokenizer: Arc<VietnameseTokenizer>,
}

impl KnownItemQueryGenerator {
    pub fn new(tokenizer: Arc<VietnameseTokenizer>) -> Self {
        Self { tokenizer }
    }
    /// Shuffles with `crate::java_random`.
    pub fn generate(
        &self,
        index: &InvertedIndex,
        num_queries: usize,
        terms_per_query: usize,
        seed: i64,
    ) -> Vec<KnownItemQuery> {
        // BTreeMap keys are already ascending, so one seed gives one order.
        let mut doc_ids: Vec<DocId> = index.all_documents().keys().copied().collect();
        java_shuffle(&mut doc_ids, &mut JavaRandom::new(seed));

        let total = index.total_docs();
        let max_df = MIN_DF.max((total as f64 * MAX_DF_RATIO).round() as usize);

        let mut queries = Vec::new();
        let mut used = HashSet::new();
        for doc_id in doc_ids {
            if queries.len() >= num_queries {
                break;
            }
            let Some(doc) = index.document(doc_id) else {
                continue;
            };
            if doc.url.is_empty() {
                continue;
            }
            let terms = self.distinctive_terms(doc, index, total, max_df, terms_per_query);
            if terms.len() < terms_per_query {
                continue;
            }
            // The query parser joins the syllables of a compound again.
            let query_text = terms.join(" ").replace('_', " ");
            // Two documents with one query would make the ground truth ambiguous.
            if !used.insert(query_text.clone()) {
                continue;
            }
            queries.push(KnownItemQuery {
                query_text,
                target_url: doc.url.clone(),
                target_doc_id: doc_id,
                terms,
            });
        }
        queries
    }

    /// Highest TF-IDF terms with `MIN_DF <= df <= max_df`, title terms doubled.
    fn distinctive_terms(
        &self,
        doc: &WebDocument,
        index: &InvertedIndex,
        total: usize,
        max_df: usize,
        limit: usize,
    ) -> Vec<String> {
        let title_terms: HashSet<String> = self
            .tokenizer
            .tokenize(&doc.title)
            .into_iter()
            .map(|t| t.term)
            .collect();
        let text = InvertedIndex::indexable_text(doc);

        // Only the accented form: the no-diacritic twin would repeat the word.
        let mut frequency: IndexMap<String, u32> = IndexMap::new();
        for token in self.tokenizer.tokenize(&text) {
            *frequency.entry(token.term).or_insert(0) += 1;
        }

        let mut scored: Vec<(String, f64)> = Vec::new();
        for (term, tf) in frequency {
            let df = index.get_postings(&term).len();
            if df < MIN_DF || df > max_df {
                continue;
            }
            let mut score = TfIdfScorer::tf(tf) * TfIdfScorer::idf(total, df);
            if title_terms.contains(&term) {
                score *= TITLE_BOOST;
            }
            scored.push((term, score));
        }
        // Stable: ties keep first-occurrence order.
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        scored
            .into_iter()
            .take(limit)
            .map(|(term, _)| term)
            .collect()
    }
}
