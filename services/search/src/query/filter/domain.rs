
use super::{CandidateFilter, FilterContext};
use crate::model::DocId;

pub struct DomainFilter;

impl CandidateFilter for DomainFilter {
    /// Keeps the wanted host and its subdomains. Hosts are read as Java's `URI` does.
    fn apply(&self, mut candidates: Vec<DocId>, ctx: &FilterContext<'_>) -> Vec<DocId> {
        let Some(wanted) = ctx.parsed.site_filter.as_deref() else {
            return candidates;
        };
        let suffix = format!(".{wanted}");
        candidates.retain(|&id| {
            let host = ctx.index.document(id).and_then(|doc| crate::jurl::host_of(&doc.url));
            host.is_some_and(|host| {
                let host = host.to_lowercase();
                let host = host.strip_prefix("www.").unwrap_or(&host);
                host == wanted || host.ends_with(&suffix)
            })
        });
        candidates
    }
    fn name(&self) -> &'static str {
        "site"
    }
    fn is_applicable(&self, ctx: &FilterContext<'_>) -> bool {
        ctx.parsed.site_filter.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::parser::ParsedQuery;
    use crate::query::posting_list_merger::tests::MockIndex;

    #[test]
    fn matches_host_and_subdomains() {
        let urls = [
            "https://VnExpress.net/a",
            "https://www.vnexpress.net/b",
            "http://sport.vnexpress.net/c",
            "http://notvnexpress.net/d",
            "http://vnexpress.net/bad url",
            "http://a_b.vnexpress.net/e",
        ];
        let mut index = MockIndex::default();
        for (id, url) in urls.iter().enumerate() {
            index.add_url(id as DocId, url);
        }
        let parsed = ParsedQuery {
            site_filter: Some("vnexpress.net".into()),
            ..Default::default()
        };
        let ctx = FilterContext {
            index: &index,
            parsed: &parsed,
        };
        assert!(DomainFilter.is_applicable(&ctx));
        assert_eq!(DomainFilter.apply(vec![0, 1, 2, 3, 4, 5, 99], &ctx), [0, 1, 2]);
        assert!(!DomainFilter.is_applicable(&FilterContext {
            index: &index,
            parsed: &ParsedQuery::default()
        }));
    }
}
