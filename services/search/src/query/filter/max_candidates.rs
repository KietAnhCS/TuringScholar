
use super::{CandidateFilter, FilterContext};
use crate::model::DocId;

pub struct MaxCandidatesFilter {
    max_candidates: usize,
}

impl MaxCandidatesFilter {
    pub const DEFAULT_MAX_CANDIDATES: usize = 10_000;

    /// `None` for 0.
    pub fn new(max_candidates: usize) -> Option<Self> {
        (max_candidates > 0).then_some(Self { max_candidates })
    }
}

impl CandidateFilter for MaxCandidatesFilter {
    fn apply(&self, mut candidates: Vec<DocId>, ctx: &FilterContext<'_>) -> Vec<DocId> {
        candidates.truncate(self.max_candidates);
        candidates
    }
    fn name(&self) -> &'static str {
        "max-candidates"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::parser::ParsedQuery;
    use crate::query::posting_list_merger::tests::MockIndex;

    #[test]
    fn truncates() {
        assert!(MaxCandidatesFilter::new(0).is_none());
        let filter = MaxCandidatesFilter::new(2).unwrap();
        let (index, parsed) = (MockIndex::default(), ParsedQuery::default());
        let ctx = FilterContext {
            index: &index,
            parsed: &parsed,
        };
        assert_eq!(filter.apply(vec![1, 2, 3], &ctx), [1, 2]);
        assert_eq!(filter.apply(vec![1], &ctx), [1]);
    }
}
