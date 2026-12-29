use crate::index::SearchIndex;
use crate::model::DocId;
use crate::query::parser::ParsedQuery;

pub struct FilterContext<'a> {
    pub index: &'a dyn SearchIndex,
    pub parsed: &'a ParsedQuery,
}

pub trait CandidateFilter: Send + Sync {
    fn apply(&self, candidates: Vec<DocId>, ctx: &FilterContext<'_>) -> Vec<DocId>;
    /// "site", "max-candidates"
    fn name(&self) -> &'static str;
    fn is_applicable(&self, ctx: &FilterContext<'_>) -> bool {
        true
    }
}
