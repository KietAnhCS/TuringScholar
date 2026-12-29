//! Query-local view that resolves dictionary terms through positional syllable postings, so
//! context-dependent segmentation or accent aliases do not drop metadata matches.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use parking_lot::Mutex;

use super::field_index::{Field, FieldIndex};
use super::posting::{Posting, PostingList};
use super::search_index::SearchIndex;
use crate::model::{DocId, WebDocument};
use crate::text::{fold, syllables};

/// Query-local view that resolves dictionary terms through syllable postings.
pub struct FieldCandidateIndex<'a> {
    source: &'a dyn SearchIndex,
    fields: &'a FieldIndex,
    accent_insensitive: bool,
    cache: Mutex<HashMap<String, PostingList>>,
}

/// `None` when the source has no field index: keep using the source.
pub fn for_candidates<'a>(index: &'a dyn SearchIndex, accent_insensitive: bool) -> Option<FieldCandidateIndex<'a>> {
    Some(FieldCandidateIndex {
        source: index,
        fields: index.field_index()?,
        accent_insensitive,
        cache: Mutex::new(HashMap::new()),
    })
}

impl FieldCandidateIndex<'_> {
    /// Documents holding every syllable of `term`, in any field.
    fn lookup(&self, term: &str) -> Vec<Posting> {
        let mut candidates: Option<Vec<DocId>> = None;
        for syllable in syllables(term) {
            let folded = fold(&syllable);
            let mut union: Vec<DocId> = Vec::new();
            for field in Field::ALL {
                union.extend(self.fields.postings(field, &syllable, false).iter().map(|p| p.doc_id));
                if self.accent_insensitive {
                    union.extend(self.fields.postings(field, &folded, true).iter().map(|p| p.doc_id));
                }
            }
            union.sort_unstable();
            union.dedup();
            if let Some(previous) = &candidates {
                union.retain(|id| previous.binary_search(id).is_ok());
            }
            let empty = union.is_empty();
            candidates = Some(union);
            if empty {
                break;
            }
        }
        // Synthetic postings: only the doc id is meaningful.
        candidates
            .unwrap_or_default()
            .into_iter()
            .map(|doc_id| Posting {
                doc_id,
                term_frequency: 1,
                positions: Vec::new(),
            })
            .collect()
    }
}

impl SearchIndex for FieldCandidateIndex<'_> {
    fn get_postings(&self, term: &str) -> PostingList {
        if let Some(list) = self.cache.lock().get(term) {
            return list.clone();
        }
        let list = Arc::new(self.lookup(term));
        self.cache.lock().insert(term.to_owned(), list.clone());
        list
    }
    fn term_frequency(&self, term: &str, doc_id: DocId) -> u32 {
        self.source.term_frequency(term, doc_id)
    }
    fn positions<'a>(&'a self, term: &str, doc_id: DocId) -> &'a [u32] {
        self.source.positions(term, doc_id)
    }
    fn body_text(&self, doc_id: DocId) -> String {
        self.source.body_text(doc_id)
    }
    fn document(&self, doc_id: DocId) -> Option<&WebDocument> {
        self.source.document(doc_id)
    }
    fn term_count(&self) -> usize {
        self.source.term_count()
    }
    fn doc_length(&self, doc_id: DocId) -> u32 {
        self.source.doc_length(doc_id)
    }
    fn average_doc_length(&self) -> f64 {
        self.source.average_doc_length()
    }
    fn total_docs(&self) -> usize {
        self.source.total_docs()
    }
    fn all_documents(&self) -> &BTreeMap<DocId, WebDocument> {
        self.source.all_documents()
    }
    fn field_index(&self) -> Option<&FieldIndex> {
        Some(self.fields)
    }
    fn matches_phrase(&self, terms: &[String], original: Option<&str>, doc_id: DocId) -> bool {
        let phrase = original.map_or_else(|| terms.join(" ").replace('_', " "), str::to_owned);
        self.fields.matches_phrase(&phrase, doc_id, false)
            || (self.accent_insensitive && self.fields.matches_phrase(&phrase, doc_id, true))
    }
}

#[cfg(test)]
mod tests {
    use super::super::inverted_index::InvertedIndex;
    use super::super::vietnamese_tokenizer::VietnameseTokenizer;
    use super::*;

    fn index() -> InvertedIndex {
        let mut index = InvertedIndex::new(Arc::new(VietnameseTokenizer::new()));
        for (id, title) in [(0, "Máy tính giá rẻ"), (1, "may tinh cu"), (2, "máy giặt")] {
            index
                .add_document(&WebDocument {
                    doc_id: id,
                    title: title.into(),
                    ..Default::default()
                })
                .unwrap();
        }
        index
    }

    fn ids(view: &FieldCandidateIndex, term: &str) -> Vec<DocId> {
        view.get_postings(term).iter().map(|p| p.doc_id).collect()
    }

    #[test]
    fn intersects_syllables_with_and_without_accents() {
        let index = index();
        let exact = for_candidates(&index, false).unwrap();
        assert_eq!(ids(&exact, "máy_tính"), [0]);
        assert_eq!(ids(&exact, "máy"), [0, 2]);
        assert!(ids(&exact, "máy_zzz").is_empty() && ids(&exact, "").is_empty());
        let loose = for_candidates(&index, true).unwrap();
        assert_eq!(ids(&loose, "máy_tính"), [0, 1]);
        assert_eq!(loose.document_frequency("máy_tính"), 2);
        assert_eq!(loose.total_docs(), 3);
        assert!(for_candidates(&loose, true).is_some());
    }

    #[test]
    fn phrase_uses_the_original_text() {
        let index = index();
        let terms = ["máy_tính".to_owned()];
        let exact = for_candidates(&index, false).unwrap();
        assert!(exact.matches_phrase(&terms, None, 0));
        assert!(!exact.matches_phrase(&terms, None, 1));
        assert!(!exact.matches_phrase(&terms, Some("giá máy"), 0));
        assert!(for_candidates(&index, true).unwrap().matches_phrase(&terms, None, 1));
    }
}
