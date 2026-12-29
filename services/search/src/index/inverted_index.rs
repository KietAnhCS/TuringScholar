//! In-memory inverted index. Posting lists stay strictly ascending by doc id because documents are
//! only accepted in ascending order and only appended.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::compressed_text::{compress, decompress};
use super::field_index::FieldIndex;
use super::persistence::IndexError;
use super::posting::{Posting, PostingList};
use super::search_index::SearchIndex;
use super::tokenizer::{Token, Tokenizer};
use crate::model::{DocId, WebDocument};

/// 5: numbers kept whole, one tone placement, no compound across punctuation, `publishedAt`.
pub const FORMAT_VERSION: i32 = 5;

pub struct InvertedIndex {
    pub(super) tokenizer: Arc<dyn Tokenizer>,
    pub(super) postings: HashMap<String, PostingList>,
    /// Stored without body text.
    pub(super) documents: BTreeMap<DocId, WebDocument>,
    pub(super) bodies: BTreeMap<DocId, Vec<u8>>,
    pub(super) doc_lengths: BTreeMap<DocId, u32>,
    pub(super) fields: FieldIndex,
    total_tokens: u64,
    last_doc_id: Option<DocId>,
}

impl InvertedIndex {
    pub fn new(tokenizer: Arc<dyn Tokenizer>) -> Self {
        Self {
            tokenizer,
            postings: HashMap::new(),
            documents: BTreeMap::new(),
            bodies: BTreeMap::new(),
            doc_lengths: BTreeMap::new(),
            fields: FieldIndex::new(),
            total_tokens: 0,
            last_doc_id: None,
        }
    }

    /// One field per line, so that no compound word spans two fields.
    pub fn indexable_text(doc: &WebDocument) -> String {
        [
            doc.title.as_str(),
            doc.meta_description.as_deref().unwrap_or(""),
            doc.body_text.as_deref().unwrap_or(""),
        ]
        .join("\n")
    }

    /// `doc.doc_id` must be greater than every id already added.
    pub fn add_document(&mut self, doc: &WebDocument) -> Result<(), IndexError> {
        let tokens = self.tokenizer.tokenize(&Self::indexable_text(doc));
        self.add_document_with_tokens(doc, &tokens)
    }

    /// `tokens` must come from this index's tokenizer.
    pub fn add_document_with_tokens(&mut self, doc: &WebDocument, tokens: &[Token]) -> Result<(), IndexError> {
        let doc_id = doc.doc_id;
        if let Some(previous) = self.last_doc_id.filter(|&previous| doc_id <= previous) {
            return Err(IndexError::OutOfOrder { previous, got: doc_id });
        }
        self.last_doc_id = Some(doc_id);
        self.fields.add(doc);
        self.bodies
            .insert(doc_id, compress(doc.body_text.as_deref().unwrap_or("")));
        self.documents.insert(doc_id, doc.without_body_text());
        self.doc_lengths.insert(doc_id, tokens.len() as u32);
        self.total_tokens += tokens.len() as u64;

        // One posting per (key, doc): gather positions first. Accent variants share the folded key.
        let mut positions: HashMap<&str, Vec<u32>> = HashMap::new();
        for token in tokens {
            positions.entry(&token.term).or_default().push(token.position);
            if token.no_diacritic_term != token.term {
                positions
                    .entry(&token.no_diacritic_term)
                    .or_default()
                    .push(token.position);
            }
        }
        for (term, list) in positions {
            let posting = Posting::new(doc_id, list);
            match self.postings.get_mut(term) {
                Some(existing) => Arc::make_mut(existing).push(posting),
                None => {
                    self.postings.insert(term.to_owned(), Arc::new(vec![posting]));
                }
            }
        }
        Ok(())
    }

    pub fn all_terms(&self) -> impl Iterator<Item = &str> {
        self.postings.keys().map(String::as_str)
    }

    pub fn interned_term_count(&self) -> usize {
        self.term_count()
    }

    /// Recomputes the state that is not stored in the index file.
    pub(super) fn recompute_derived_state(&mut self) {
        self.total_tokens = self.doc_lengths.values().map(|&n| u64::from(n)).sum();
        self.last_doc_id = self.documents.keys().next_back().copied();
    }

    fn posting(&self, term: &str, doc_id: DocId) -> Option<&Posting> {
        let list = self.postings.get(term)?;
        let at = list.binary_search_by_key(&doc_id, |p| p.doc_id).ok()?;
        Some(&list[at])
    }
}

impl SearchIndex for InvertedIndex {
    fn get_postings(&self, term: &str) -> PostingList {
        self.postings.get(term).cloned().unwrap_or_default()
    }
    fn document_frequency(&self, term: &str) -> usize {
        self.postings.get(term).map_or(0, |list| list.len())
    }
    fn term_frequency(&self, term: &str, doc_id: DocId) -> u32 {
        self.posting(term, doc_id).map_or(0, |p| p.term_frequency)
    }
    fn positions<'a>(&'a self, term: &str, doc_id: DocId) -> &'a [u32] {
        self.posting(term, doc_id).map_or(&[], |p| &p.positions)
    }
    fn body_text(&self, doc_id: DocId) -> String {
        self.bodies
            .get(&doc_id)
            .map_or_else(String::new, |data| decompress(data))
    }
    fn document(&self, doc_id: DocId) -> Option<&WebDocument> {
        self.documents.get(&doc_id)
    }
    fn term_count(&self) -> usize {
        self.postings.len()
    }
    fn doc_length(&self, doc_id: DocId) -> u32 {
        self.doc_lengths.get(&doc_id).copied().unwrap_or(0)
    }
    fn average_doc_length(&self) -> f64 {
        if self.doc_lengths.is_empty() {
            return 0.0;
        }
        self.total_tokens as f64 / self.doc_lengths.len() as f64
    }
    fn total_docs(&self) -> usize {
        self.documents.len()
    }
    fn all_documents(&self) -> &BTreeMap<DocId, WebDocument> {
        &self.documents
    }
    fn field_index(&self) -> Option<&FieldIndex> {
        Some(&self.fields)
    }
}

#[cfg(test)]
mod tests {
    use super::super::vietnamese_tokenizer::VietnameseTokenizer;
    use super::*;

    fn empty() -> InvertedIndex {
        InvertedIndex::new(Arc::new(VietnameseTokenizer::new()))
    }

    fn doc(doc_id: DocId, title: &str, body: &str) -> WebDocument {
        WebDocument {
            doc_id,
            title: title.into(),
            body_text: Some(body.into()),
            ..Default::default()
        }
    }

    fn index(docs: &[(&str, &str)]) -> InvertedIndex {
        let mut index = empty();
        for (id, (title, body)) in docs.iter().enumerate() {
            index.add_document(&doc(id as DocId, title, body)).unwrap();
        }
        index
    }

    #[test]
    fn empty_index() {
        let index = empty();
        assert!(index.get_postings("khong-ton-tai").is_empty());
        assert!(index.positions("x", 0).is_empty());
        assert_eq!(
            (
                index.document_frequency("x"),
                index.term_frequency("x", 0),
                index.total_docs()
            ),
            (0, 0, 0)
        );
        assert_eq!(
            (index.doc_length(0), index.average_doc_length(), index.body_text(0)),
            (0, 0.0, String::new())
        );
    }

    #[test]
    fn single_document() {
        let index = index(&[("Máy tính", "Máy tính rất hữu ích")]);
        let postings = index.get_postings("máy_tính");
        assert_eq!(
            (postings.len(), postings[0].doc_id, postings[0].term_frequency),
            (1, 0, 2)
        );
        assert_eq!(index.term_frequency("máy_tính", 0), 2);
        assert_eq!(index.positions("máy_tính", 0).len(), 2);
        assert_eq!(index.interned_term_count(), index.all_terms().count());
    }

    #[test]
    fn postings_are_ordered_and_count_documents() {
        let index = index(&[
            ("tin tuc", "công nghệ hôm nay"),
            ("tin tuc", "công nghệ ngày mai công nghệ"),
            ("tin tuc", "công nghệ tuần này"),
        ]);
        let ids: Vec<DocId> = index.get_postings("công_nghệ").iter().map(|p| p.doc_id).collect();
        assert_eq!(ids, [0, 1, 2]);
        assert_eq!(index.document_frequency("công_nghệ"), 3);
    }

    #[test]
    fn folded_key_shares_the_posting() {
        let index = index(&[("Trình duyệt web", "Trình duyệt web rất nhanh")]);
        let accented = index.get_postings("trình_duyệt_web");
        assert_eq!(accented.len(), 1);
        assert_eq!(accented, index.get_postings("trinh_duyet_web"));
    }

    #[test]
    fn stopwords_only_document_has_length_zero() {
        assert_eq!(index(&[("", "và của là")]).doc_length(0), 0);
    }

    #[test]
    fn body_is_kept_compressed_outside_the_document() {
        let original = doc(0, "Máy tính", "Máy tính xách tay cấu hình mạnh.");
        let mut index = empty();
        index.add_document(&original).unwrap();
        assert_eq!(index.document(0).unwrap().body_text, None);
        assert_eq!(index.body_text(0), "Máy tính xách tay cấu hình mạnh.");
        assert!(original.body_text.is_some());
    }

    #[test]
    fn out_of_order_is_rejected_without_changes() {
        let mut index = empty();
        index.add_document(&doc(5, "mèo", "")).unwrap();
        for id in [5, 2] {
            let error = index.add_document(&doc(id, "chó", "")).unwrap_err();
            assert!(matches!(error, IndexError::OutOfOrder { previous: 5, .. }));
        }
        assert_eq!(
            (
                index.total_docs(),
                index.document_frequency("chó"),
                index.average_doc_length()
            ),
            (1, 0, 1.0)
        );
        assert_eq!(
            index
                .field_index()
                .unwrap()
                .length(super::super::field_index::Field::Title, 2),
            0
        );
    }
}
