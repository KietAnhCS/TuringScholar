use std::sync::Arc;

use crate::model::DocId;

/// Cursor position after the last posting.
pub const NO_MORE: DocId = u32::MAX;

pub type PostingList = Arc<Vec<Posting>>;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Posting {
    pub doc_id: DocId,
    pub term_frequency: u32,
    pub positions: Vec<u32>,
}

impl Posting {
    /// `term_frequency` is the number of positions.
    pub fn new(doc_id: DocId, positions: Vec<u32>) -> Self {
        Self { doc_id, term_frequency: positions.len() as u32, positions }
    }
}

/// Iterator over a posting list sorted by strictly ascending doc id.
pub trait PostingCursor {
    /// `NO_MORE` when exhausted.
    fn doc_id(&self) -> DocId;
    /// 0 when exhausted.
    fn term_frequency(&self) -> u32;
    fn positions(&self) -> &[u32];
    /// Java `next()`.
    fn advance(&mut self) -> bool;
    /// Moves to the first posting `>= target`; never moves backwards.
    fn skip_to(&mut self, target: DocId) -> bool;
    fn size(&self) -> usize;
}
