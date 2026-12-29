
//! All inputs are sorted ascending without duplicates.

use std::cmp::Ordering;
use std::sync::Arc;

use crate::index::{ArrayPostingCursor, NO_MORE, Posting, PostingCursor, SearchIndex};
use crate::model::DocId;

pub fn doc_ids_of(postings: &[Posting]) -> Vec<DocId> {
    postings.iter().map(|p| p.doc_id).collect()
}

pub fn intersect(a: &[DocId], b: &[DocId]) -> Vec<DocId> {
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
        }
    }
    out
}

pub fn union(a: &[DocId], b: &[DocId]) -> Vec<DocId> {
    let (mut i, mut j, mut out) = (0, 0, Vec::with_capacity(a.len().max(b.len())));
    while i < a.len() && j < b.len() {
        let (x, y) = (a[i], b[j]);
        out.push(x.min(y));
        i += usize::from(x <= y);
        j += usize::from(y <= x);
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

/// `a` minus `b`.
pub fn difference(a: &[DocId], b: &[DocId]) -> Vec<DocId> {
    let mut j = 0;
    a.iter()
        .copied()
        .filter(|&id| {
            while j < b.len() && b[j] < id {
                j += 1;
            }
            b.get(j) != Some(&id)
        })
        .collect()
}

/// Leapfrog intersection using `skip_to`.
pub fn intersect_cursors<A, B>(a: &mut A, b: &mut B) -> Vec<DocId>
where
    A: PostingCursor + ?Sized,
    B: PostingCursor + ?Sized,
{
    let mut out = Vec::new();
    while a.doc_id() != NO_MORE && b.doc_id() != NO_MORE {
        let (x, y) = (a.doc_id(), b.doc_id());
        match x.cmp(&y) {
            Ordering::Equal => {
                out.push(x);
                a.advance();
                b.advance();
            }
            Ordering::Less => {
                a.skip_to(y);
            }
            Ordering::Greater => {
                b.skip_to(x);
            }
        }
    }
    out
}

/// Shortest list first. Java uses it from tests only, so copying into cursors is fine.
pub fn intersect_all(lists: &[&[Posting]]) -> Vec<DocId> {
    let mut sorted = lists.to_vec();
    sorted.sort_by_key(|l| l.len());
    let cursor = |l: &[Posting]| ArrayPostingCursor::new(Arc::new(l.to_vec()));
    let mut result = match sorted.as_slice() {
        [] => return Vec::new(),
        [only] => return doc_ids_of(only),
        [first, second, ..] => intersect_cursors(&mut cursor(first), &mut cursor(second)),
    };
    for list in &sorted[2..] {
        if result.is_empty() {
            break;
        }
        let mut c = cursor(list);
        result.retain(|&id| {
            c.skip_to(id);
            c.doc_id() == id
        });
    }
    result
}

/// True when the terms occur at consecutive positions of `doc_id`.
pub fn matches_phrase<S: SearchIndex + ?Sized>(index: &S, terms: &[String], doc_id: DocId) -> bool {
    let mut positions = Vec::with_capacity(terms.len());
    for term in terms {
        let p = index.positions(term, doc_id);
        if p.is_empty() {
            return false;
        }
        positions.push(p);
    }
    let Some((first, rest)) = positions.split_first() else {
        return true;
    };
    first.iter().any(|&start| {
        rest.iter()
            .zip(1u32..)
            .all(|(p, i)| p.binary_search(&start.saturating_add(i)).is_ok())
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::index::PostingList;
    use crate::model::WebDocument;

    /// Whitespace-tokenized in-memory index, so query tests do not depend on the real one.
    #[derive(Default)]
    pub(crate) struct MockIndex {
        postings: BTreeMap<String, PostingList>,
        documents: BTreeMap<DocId, WebDocument>,
    }

    impl MockIndex {
        pub(crate) fn new(bodies: &[&str]) -> Self {
            let mut index = Self::default();
            for (id, body) in bodies.iter().enumerate() {
                let id = id as DocId;
                let mut positions: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
                for (at, word) in body.split_whitespace().enumerate() {
                    positions.entry(word).or_default().push(at as u32);
                }
                for (word, at) in positions {
                    let list = index.postings.entry(word.to_owned()).or_default();
                    Arc::make_mut(list).push(Posting::new(id, at));
                }
                index.add_url(id, &format!("http://x.vn/{id}"));
            }
            index
        }

        pub(crate) fn add_url(&mut self, id: DocId, url: &str) {
            let doc = WebDocument {
                doc_id: id,
                url: url.to_owned(),
                ..Default::default()
            };
            self.documents.insert(id, doc);
        }
    }

    impl SearchIndex for MockIndex {
        fn get_postings(&self, term: &str) -> PostingList {
            self.postings.get(term).cloned().unwrap_or_default()
        }
        fn term_frequency(&self, term: &str, doc_id: DocId) -> u32 {
            self.positions(term, doc_id).len() as u32
        }
        fn positions<'a>(&'a self, term: &str, doc_id: DocId) -> &'a [u32] {
            self.postings
                .get(term)
                .and_then(|l| l.iter().find(|p| p.doc_id == doc_id))
                .map_or(&[], |p| &p.positions)
        }
        fn body_text(&self, _: DocId) -> String {
            String::new()
        }
        fn document(&self, doc_id: DocId) -> Option<&WebDocument> {
            self.documents.get(&doc_id)
        }
        fn term_count(&self) -> usize {
            self.postings.len()
        }
        fn doc_length(&self, _: DocId) -> u32 {
            0
        }
        fn average_doc_length(&self) -> f64 {
            0.0
        }
        fn total_docs(&self) -> usize {
            self.documents.len()
        }
        fn all_documents(&self) -> &BTreeMap<DocId, WebDocument> {
            &self.documents
        }
    }

    fn postings(ids: &[DocId]) -> Vec<Posting> {
        ids.iter().map(|&i| Posting::new(i, vec![0])).collect()
    }

    #[test]
    fn set_operations() {
        assert!(intersect(&[], &[]).is_empty() && intersect(&[1, 2], &[]).is_empty());
        assert_eq!(intersect(&[1, 3, 5, 7], &[2, 3, 5, 8]), [3, 5]);
        assert!(intersect(&[1, 2, 3], &[4, 5, 6]).is_empty());
        assert_eq!(union(&[1, 3, 5], &[2, 3, 5, 8]), [1, 2, 3, 5, 8]);
        assert_eq!(union(&[1, 2, 3], &[]), [1, 2, 3]);
        assert_eq!(union(&[], &[1, 2, 3]), [1, 2, 3]);
        assert_eq!(difference(&[1, 3, 5, 7], &[0, 3, 4, 7]), [1, 5]);
        assert_eq!(difference(&[1], &[]), [1]);
        assert_eq!(doc_ids_of(&postings(&[1, 4, 9])), [1, 4, 9]);
    }

    #[test]
    fn intersect_all_lists() {
        let (a, b, c) = (postings(&[1, 2, 3, 4, 5]), postings(&[2, 3, 5]), postings(&[3, 5, 9]));
        assert_eq!(intersect_all(&[&a, &b, &c]), [3, 5]);
        assert_eq!(intersect_all(&[&a]), [1, 2, 3, 4, 5]);
        assert!(intersect_all(&[]).is_empty());
        assert!(intersect_all(&[&a, &[]]).is_empty());
    }

    #[test]
    fn phrase_positions() {
        let index = MockIndex::new(&["a x a b c"]);
        let terms = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert!(matches_phrase(&index, &terms("a b c"), 0));
        assert!(!matches_phrase(&index, &terms("b a"), 0));
        assert!(!matches_phrase(&index, &terms("a z"), 0));
        assert!(matches_phrase(&index, &[], 0));
    }
}
