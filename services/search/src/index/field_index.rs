//! Per-field positional syllable postings, exact and accent-folded. No stopword removal.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::compressed_postings::CompressedPostings;
use super::posting::{Posting, PostingList};
use super::vbyte::CodecError;
use crate::model::{DocId, WebDocument};
use crate::text::{fold, number_parts, syllables, url_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Title,
    Description,
    Body,
    Url,
}

impl Field {
    pub const ALL: [Field; 4] = [Field::Title, Field::Description, Field::Body, Field::Url];

    fn key(self, term: &str, folded: bool) -> String {
        let field = match self {
            Field::Title => "TITLE",
            Field::Description => "DESCRIPTION",
            Field::Body => "BODY",
            Field::Url => "URL",
        };
        let kind = if folded { "fold" } else { "exact" };
        format!("{field}|{kind}|{term}")
    }
}

/// Serialized form, inside the index file.
#[derive(Serialize, Deserialize)]
pub(super) struct FieldIndexData {
    postings: BTreeMap<String, CompressedPostings>,
    lengths: BTreeMap<DocId, [u32; 4]>,
}

pub struct FieldIndex {
    postings: HashMap<String, PostingList>,
    lengths: BTreeMap<DocId, [u32; 4]>,
    totals: [u64; 4],
}

impl FieldIndex {
    pub fn new() -> Self {
        Self {
            postings: HashMap::new(),
            lengths: BTreeMap::new(),
            totals: [0; 4],
        }
    }

    /// Documents must arrive in ascending doc id order, with the body text still present.
    pub fn add(&mut self, doc: &WebDocument) {
        let url = url_text(&doc.url);
        let texts = [
            doc.title.as_str(),
            doc.meta_description.as_deref().unwrap_or(""),
            doc.body_text.as_deref().unwrap_or(""),
            url.as_str(),
        ];
        let mut sizes = [0u32; 4];
        for (i, (field, text)) in Field::ALL.into_iter().zip(texts).enumerate() {
            let terms = syllables(text);
            sizes[i] = terms.len() as u32;
            self.totals[i] += terms.len() as u64;
            let mut positions: HashMap<String, Vec<u32>> = HashMap::new();
            for (position, term) in terms.iter().enumerate() {
                // "148" also finds "148,5", at the same position so that phrases still line up.
                for term in number_parts(term).into_iter().chain([term.as_str()]) {
                    for key in [field.key(term, false), field.key(&fold(term), true)] {
                        positions.entry(key).or_default().push(position as u32);
                    }
                }
            }
            for (key, values) in positions {
                Arc::make_mut(self.postings.entry(key).or_default()).push(Posting::new(doc.doc_id, values));
            }
        }
        self.lengths.insert(doc.doc_id, sizes);
    }

    pub fn postings(&self, field: Field, term: &str, folded: bool) -> PostingList {
        self.postings.get(&field.key(term, folded)).cloned().unwrap_or_default()
    }

    fn posting(&self, field: Field, term: &str, doc_id: DocId, folded: bool) -> Option<&Posting> {
        let list = self.postings.get(&field.key(term, folded))?;
        let at = list.binary_search_by_key(&doc_id, |p| p.doc_id).ok()?;
        Some(&list[at])
    }

    pub fn frequency(&self, field: Field, term: &str, doc_id: DocId, folded: bool) -> u32 {
        self.posting(field, term, doc_id, folded)
            .map_or(0, |p| p.term_frequency)
    }

    pub fn length(&self, field: Field, doc_id: DocId) -> u32 {
        self.lengths.get(&doc_id).map_or(0, |sizes| sizes[field as usize])
    }

    pub fn average_length(&self, field: Field) -> f64 {
        if self.lengths.is_empty() {
            return 0.0;
        }
        self.totals[field as usize] as f64 / self.lengths.len() as f64
    }

    /// True if any single field holds all syllables of `text` at consecutive positions.
    pub fn matches_phrase(&self, text: &str, doc_id: DocId, folded: bool) -> bool {
        let terms = if folded {
            syllables(&fold(text))
        } else {
            syllables(text)
        };
        if terms.is_empty() {
            return false;
        }
        Field::ALL.into_iter().any(|field| {
            let found: Option<Vec<&[u32]>> = terms
                .iter()
                .map(|term| {
                    self.posting(field, term, doc_id, folded)
                        .map(|p| p.positions.as_slice())
                })
                .collect();
            found.is_some_and(|positions| {
                positions[0]
                    .iter()
                    .any(|&start| (1..positions.len()).all(|i| positions[i].binary_search(&(start + i as u32)).is_ok()))
            })
        })
    }

    pub(super) fn export_data(&self) -> Result<FieldIndexData, CodecError> {
        let mut postings = BTreeMap::new();
        for (key, list) in &self.postings {
            postings.insert(key.clone(), CompressedPostings::of(list)?);
        }
        Ok(FieldIndexData {
            postings,
            lengths: self.lengths.clone(),
        })
    }

    pub(super) fn import_data(data: FieldIndexData) -> Result<Self, CodecError> {
        let mut index = Self::new();
        for (key, compressed) in data.postings {
            index.postings.insert(key, Arc::new(compressed.to_postings()?));
        }
        for sizes in data.lengths.values() {
            for (total, &size) in index.totals.iter_mut().zip(sizes) {
                *total += u64::from(size);
            }
        }
        index.lengths = data.lengths;
        Ok(index)
    }
}

impl Default for FieldIndex {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> FieldIndex {
        let mut index = FieldIndex::new();
        index.add(&WebDocument {
            doc_id: 3,
            url: "https://a.vn/tr%C3%AD-tu%E1%BB%87".into(),
            title: "Máy tính giá rẻ".into(),
            body_text: Some("giá của máy".into()),
            ..Default::default()
        });
        index
    }

    #[test]
    fn counts_lengths_and_url_field() {
        let index = sample();
        assert_eq!(index.frequency(Field::Title, "máy", 3, false), 1);
        assert_eq!(index.frequency(Field::Body, "may", 3, true), 1);
        assert_eq!(index.frequency(Field::Body, "may", 3, false), 0);
        assert_eq!(index.frequency(Field::Url, "trí", 3, false), 1);
        assert_eq!(
            (index.length(Field::Title, 3), index.length(Field::Description, 3)),
            (4, 0)
        );
        assert_eq!(index.length(Field::Title, 9), 0);
        assert_eq!(index.average_length(Field::Body), 3.0);
        assert_eq!(index.postings(Field::Title, "giá", false).len(), 1);
        assert_eq!(FieldIndex::new().average_length(Field::Body), 0.0);
    }

    #[test]
    fn phrases_exact_folded_and_within_one_field() {
        let index = sample();
        assert!(index.matches_phrase("tính giá", 3, false));
        assert!(!index.matches_phrase("tinh gia", 3, false));
        assert!(index.matches_phrase("tinh gia", 3, true) && index.matches_phrase("TÍNH_Giá", 3, true));
        // "rẻ" ends the title and "giá của" starts the body: not one field.
        assert!(!index.matches_phrase("rẻ giá", 3, false));
        assert!(!index.matches_phrase("", 3, false) && !index.matches_phrase("máy", 4, false));
    }

    #[test]
    fn numbers_are_found_whole_and_by_their_parts() {
        let mut index = FieldIndex::new();
        index.add(&WebDocument {
            title: "Giá vàng 148,5 triệu, tăng 1.1%".into(),
            ..Default::default()
        });
        for term in ["148.5", "148", "5", "1.1%", "1.1", "1"] {
            assert_eq!(index.frequency(Field::Title, term, 0, false), 1, "{term}");
        }
        assert_eq!(index.length(Field::Title, 0), 6);
        for phrase in ["vàng 148.5 triệu", "vàng 148 triệu tăng", "tăng 1,1 %"] {
            assert!(index.matches_phrase(phrase, 0, false), "{phrase}");
        }
        assert!(!index.matches_phrase("148,6 triệu", 0, false));
    }

    #[test]
    fn export_and_import() {
        let index = sample();
        let copy = FieldIndex::import_data(index.export_data().unwrap()).unwrap();
        assert_eq!(copy.average_length(Field::Title), 4.0);
        assert!(copy.matches_phrase("giá rẻ", 3, false));
    }
}
