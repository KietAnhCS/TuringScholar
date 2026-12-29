
use super::relevance_scorer::{DocumentScorer, QueryTerms, RelevanceScorer};
use crate::index::SearchIndex;

#[derive(Debug, Clone, Default)]
pub struct TfIdfScorer;

impl TfIdfScorer {
    pub fn tf(f: u32) -> f64 {
        if f > 0 {
            1.0 + f64::from(f).log10()
        } else {
            0.0
        }
    }
    pub fn idf(total: usize, df: usize) -> f64 {
        if df == 0 || total == 0 {
            0.0
        } else {
            (total as f64 / df as f64).log10()
        }
    }
}

impl RelevanceScorer for TfIdfScorer {
    fn name(&self) -> String {
        "TF-IDF cosine".into()
    }

    fn prepare<'a>(&'a self, terms: &QueryTerms, index: &'a dyn SearchIndex) -> DocumentScorer<'a> {
        let total = index.total_docs();
        // (term, query weight, idf)
        let mut kept: Vec<(String, f64, f64)> = Vec::with_capacity(terms.len());
        let mut query_norm_sq = 0.0;
        for (term, &query_tf) in terms {
            let idf = Self::idf(total, index.document_frequency(term));
            if idf <= 0.0 {
                continue;
            }
            let weight = Self::tf(query_tf) * idf;
            query_norm_sq += weight * weight;
            kept.push((term.clone(), weight, idf));
        }
        let query_norm = f64::sqrt(query_norm_sq);
        if kept.is_empty() || query_norm == 0.0 {
            return Box::new(|_| 0.0);
        }
        Box::new(move |doc_id| {
            let mut dot = 0.0;
            for (term, weight, idf) in &kept {
                let tf = index.term_frequency(term, doc_id);
                if tf > 0 {
                    dot += weight * Self::tf(tf) * idf;
                }
            }
            if dot == 0.0 {
                return 0.0;
            }
            let doc_norm = f64::from(index.doc_length(doc_id).max(1)).sqrt();
            dot / (query_norm * doc_norm)
        })
    }
}
