use std::collections::BTreeMap;

use super::array_posting_cursor::ArrayPostingCursor;
use super::field_index::FieldIndex;
use super::posting::PostingList;
use crate::model::{DocId, WebDocument};

/// Read side of an index. Posting lists are strictly ascending by doc id.
///
/// Java's `forCandidates` is the free function `index::for_candidates`.
pub trait SearchIndex: Send + Sync {
    fn get_postings(&self, term: &str) -> PostingList;

    fn document_frequency(&self, term: &str) -> usize {
        self.get_postings(term).len()
    }

    /// 0 if absent.
    fn term_frequency(&self, term: &str, doc_id: DocId) -> u32;

    /// Empty if absent.
    fn positions<'a>(&'a self, term: &str, doc_id: DocId) -> &'a [u32];

    /// Empty if absent.
    fn body_text(&self, doc_id: DocId) -> String;

    fn cursor(&self, term: &str) -> ArrayPostingCursor {
        ArrayPostingCursor::new(self.get_postings(term))
    }

    /// The stored document, without body text.
    fn document(&self, doc_id: DocId) -> Option<&WebDocument>;

    fn term_count(&self) -> usize;

    /// 0 if absent.
    fn doc_length(&self, doc_id: DocId) -> u32;

    fn average_doc_length(&self) -> f64;

    fn total_docs(&self) -> usize;

    fn all_documents(&self) -> &BTreeMap<DocId, WebDocument>;

    fn field_index(&self) -> Option<&FieldIndex> {
        None
    }

    fn matches_phrase(&self, terms: &[String], original: Option<&str>, doc_id: DocId) -> bool {
        crate::query::posting_list_merger::matches_phrase(self, terms, doc_id)
    }
}
