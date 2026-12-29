use super::posting::{NO_MORE, PostingCursor, PostingList};
use crate::model::DocId;

pub struct ArrayPostingCursor {
    list: PostingList,
    index: usize,
}

impl ArrayPostingCursor {
    pub fn new(list: PostingList) -> Self {
        Self { list, index: 0 }
    }
}

impl PostingCursor for ArrayPostingCursor {
    fn doc_id(&self) -> DocId {
        self.list.get(self.index).map_or(NO_MORE, |p| p.doc_id)
    }

    fn term_frequency(&self) -> u32 {
        self.list.get(self.index).map_or(0, |p| p.term_frequency)
    }

    fn positions(&self) -> &[u32] {
        self.list.get(self.index).map_or(&[], |p| &p.positions)
    }

    fn advance(&mut self) -> bool {
        if self.index < self.list.len() {
            self.index += 1;
        }
        self.index < self.list.len()
    }

    /// Galloping (1, 2, 4, ...) followed by binary search.
    fn skip_to(&mut self, target: DocId) -> bool {
        let n = self.list.len();
        if self.index >= n {
            return false;
        }
        if self.list[self.index].doc_id >= target {
            return true;
        }
        let (mut step, mut low, mut high) = (1, self.index, self.index + 1);
        while high < n && self.list[high].doc_id < target {
            low = high;
            step <<= 1;
            high = self.index + step;
        }
        let high = high.min(n - 1);
        let at = low + self.list[low..high].partition_point(|p| p.doc_id < target);
        self.index = if self.list[at].doc_id >= target { at } else { n };
        self.index < n
    }

    fn size(&self) -> usize {
        self.list.len()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::posting::Posting;
    use super::*;

    fn cursor(ids: impl IntoIterator<Item = u32>) -> ArrayPostingCursor {
        ArrayPostingCursor::new(Arc::new(ids.into_iter().map(|i| Posting::new(i, vec![i])).collect()))
    }

    #[test]
    fn empty_and_iteration() {
        let mut c = cursor([]);
        assert_eq!((c.doc_id(), c.term_frequency(), c.size()), (NO_MORE, 0, 0));
        assert!(!c.advance() && !c.skip_to(1) && c.positions().is_empty());
        let mut c = cursor([2, 5]);
        assert_eq!((c.doc_id(), c.term_frequency(), c.positions()), (2, 1, &[2u32][..]));
        assert!(c.advance() && !c.advance());
        assert_eq!(c.doc_id(), NO_MORE);
    }

    #[test]
    fn skip_to_matches_linear_scan() {
        let ids: Vec<u32> = (0..300).map(|i| i * 3 + 1).collect();
        for target in 0..=1100 {
            let mut c = cursor(ids.iter().copied());
            let expected = ids.iter().copied().find(|&i| i >= target);
            assert_eq!(c.skip_to(target), expected.is_some());
            assert_eq!(c.doc_id(), expected.unwrap_or(NO_MORE));
            c.skip_to(0);
            assert_eq!(c.doc_id(), expected.unwrap_or(NO_MORE));
        }
    }
}
