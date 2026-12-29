//! Corpus → index.

use std::sync::Arc;

use rayon::prelude::*;

use super::inverted_index::InvertedIndex;
use super::tokenizer::{Token, Tokenizer};
use crate::model::{DocId, WebDocument};

const BATCH_SIZE: usize = 512;
const PARALLEL_THRESHOLD: usize = 2_000;

/// Stable sort by input doc id, reassign ids 0..n-1, add in order.
pub struct IndexBuilder {
    tokenizer: Arc<dyn Tokenizer>,
}

impl IndexBuilder {
    pub fn new(tokenizer: Arc<dyn Tokenizer>) -> Self {
        Self { tokenizer }
    }

    pub fn build(&self, mut documents: Vec<WebDocument>) -> InvertedIndex {
        let start = std::time::Instant::now();
        documents.sort_by_key(|doc| doc.doc_id);
        for (id, doc) in documents.iter_mut().enumerate() {
            doc.doc_id = id as DocId;
        }
        let mut index = InvertedIndex::new(self.tokenizer.clone());
        let parallel = documents.len() >= PARALLEL_THRESHOLD;
        let tokenize = |doc: &WebDocument| self.tokenizer.tokenize(&InvertedIndex::indexable_text(doc));
        for batch in documents.chunks(BATCH_SIZE) {
            // Tokenizing dominates the build; only the appends must be sequential.
            let tokens: Vec<Vec<Token>> = if parallel {
                batch.par_iter().map(tokenize).collect()
            } else {
                batch.iter().map(tokenize).collect()
            };
            for (doc, tokens) in batch.iter().zip(&tokens) {
                index
                    .add_document_with_tokens(doc, tokens)
                    .expect("ids were reassigned in ascending order");
            }
        }
        tracing::info!(
            "built index: {} documents, {} terms, {} ms",
            documents.len(),
            index.all_terms().count(),
            start.elapsed().as_millis()
        );
        index
    }
}

#[cfg(test)]
mod tests {
    use super::super::search_index::SearchIndex;
    use super::super::vietnamese_tokenizer::VietnameseTokenizer;
    use super::*;

    fn doc(doc_id: DocId, title: String) -> WebDocument {
        WebDocument {
            doc_id,
            title,
            ..Default::default()
        }
    }

    #[test]
    fn sorts_and_renumbers() {
        let builder = IndexBuilder::new(Arc::new(VietnameseTokenizer::new()));
        let index = builder.build(vec![doc(9, "chó".into()), doc(4, "mèo".into()), doc(4, "gà".into())]);
        let titles: Vec<&str> = index.all_documents().values().map(|d| d.title.as_str()).collect();
        assert_eq!(titles, ["mèo", "gà", "chó"]);
        assert_eq!(index.all_documents().keys().copied().collect::<Vec<_>>(), [0, 1, 2]);
    }

    #[test]
    fn parallel_path_keeps_order() {
        let builder = IndexBuilder::new(Arc::new(VietnameseTokenizer::new()));
        let n = PARALLEL_THRESHOLD as u32 + 7;
        let index = builder.build((0..n).map(|i| doc(i, format!("mèo {i}"))).collect());
        assert_eq!(index.total_docs(), n as usize);
        for i in [0, 511, 512, n - 1] {
            assert_eq!(index.term_frequency(&i.to_string(), i), 1);
        }
    }
}
