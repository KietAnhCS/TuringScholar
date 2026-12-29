//! Filters and orders of the scholar search: kind, year, rank, free PDF; by relevance, rank, date or citations.

use chrono::Datelike;

use crate::model::{DocInfo, WebDocument};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Relevance,
    /// A* first, then Q1, A, Q2 and so on. Within a rank: a journal or conference before a preprint, then a
    /// paper with a PDF to read, then the higher score, then the more cited one.
    Rank,
    Date,
    Citations,
}

impl Sort {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "" | "relevance" => Some(Self::Relevance),
            "rank" => Some(Self::Rank),
            "date" => Some(Self::Date),
            "citations" => Some(Self::Citations),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters {
    /// "paper" or "event".
    pub kind: Option<String>,
    pub year_from: Option<i32>,
    /// Lowest tier shown, see `DocInfo::tier`.
    pub min_tier: Option<u8>,
    /// Exactly this rank: "Q1" does not bring A* with it.
    pub rank: Option<String>,
    /// Only what has a PDF to download.
    pub pdf: bool,
    pub sort: Sort,
}

impl Filters {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn accepts(&self, document: &WebDocument) -> bool {
        let info = document.info.as_deref();
        self.kind.as_deref().is_none_or(|kind| info.is_some_and(|i| i.kind == kind))
            && self.year_from.is_none_or(|year| document.date().is_some_and(|d| d.year() >= year))
            && self.min_tier.is_none_or(|tier| info.and_then(|i| i.tier).is_some_and(|t| t >= tier))
            && self.rank.as_deref().is_none_or(|rank| info.and_then(|i| i.rank.as_deref()) == Some(rank))
            && (!self.pdf || info.is_some_and(|i| i.pdf_url.is_some()))
    }

    /// Puts `items` in the chosen order. The sort is stable, so ties keep the order of relevance.
    pub fn sort<'a, T>(&self, items: &mut [T], document: impl Fn(&T) -> Option<&'a WebDocument>) {
        let info = |item: &T| -> Option<&'a DocInfo> { document(item).and_then(|d| d.info.as_deref()) };
        match self.sort {
            Sort::Relevance => {}
            Sort::Rank => {
                if mostly_papers(items, &document) {
                    items.sort_by_cached_key(|item| std::cmp::Reverse(rank_key(info(item))));
                }
            }
            Sort::Date => items.sort_by_key(|item| std::cmp::Reverse(document(item).and_then(WebDocument::date))),
            Sort::Citations => {
                items.sort_by_key(|item| std::cmp::Reverse(info(item).and_then(|i| i.citations).unwrap_or(0)));
            }
        }
    }
}

/// A question that finds mostly conferences is not a search for papers: by rank it keeps the order of relevance.
pub fn mostly_papers<'a, T>(items: &[T], document: impl Fn(&T) -> Option<&'a WebDocument>) -> bool {
    let top = &items[..items.len().min(10)];
    let paper = |item: &&T| document(item).and_then(|d| d.info.as_deref()).is_some_and(|i| i.kind == "paper");
    top.iter().filter(paper).count() * 2 >= top.len()
}

/// Larger is better: rank, is a paper, is published, has a PDF, score in thousandths, citations.
fn rank_key(info: Option<&DocInfo>) -> (u8, bool, bool, bool, u64, u32) {
    let Some(info) = info else {
        return Default::default();
    };
    let paper = info.kind == "paper";
    // arXiv and other repositories hold preprints: nobody has reviewed them.
    let published = paper
        && info.venue.as_deref().is_some_and(|venue| venue != "arXiv")
        && info.venue_type.as_deref() != Some("repository");
    (
        info.tier.unwrap_or(0),
        paper,
        published,
        info.pdf_url.is_some(),
        (info.score.unwrap_or(0.0).max(0.0) * 1000.0) as u64,
        info.citations.unwrap_or(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper(tier: Option<u8>, citations: u32, date: &str) -> WebDocument {
        WebDocument {
            published_at: date.parse().ok(),
            info: Some(Box::new(DocInfo { kind: "paper".into(), tier, citations: Some(citations), ..Default::default() })),
            ..Default::default()
        }
    }

    #[test]
    fn filters_and_orders() {
        let docs = [
            paper(None, 90, "2024-01-01T00:00:00Z"),
            paper(Some(8), 1, "2023-01-01T00:00:00Z"),
            paper(Some(7), 5, "2026-01-01T00:00:00Z"),
        ];
        let order = |sort| {
            let mut ids = vec![0usize, 1, 2];
            Filters { sort, ..Default::default() }.sort(&mut ids, |&i| docs.get(i));
            ids
        };
        assert_eq!(order(Sort::Rank), [1, 2, 0]);
        assert_eq!(order(Sort::Citations), [0, 2, 1]);
        assert_eq!(order(Sort::Date), [2, 0, 1]);
        let exact = Filters { rank: Some("Q1".into()), ..Default::default() };
        assert!(docs.iter().all(|doc| !exact.accepts(doc)));  // a tier without that name is not it
        let only = Filters { min_tier: Some(8), ..Default::default() };
        assert_eq!(docs.iter().filter(|d| only.accepts(d)).count(), 1);
        let recent = Filters { year_from: Some(2024), kind: Some("paper".into()), ..Default::default() };
        assert_eq!(docs.iter().filter(|d| recent.accepts(d)).count(), 2);
        assert!(!Filters { pdf: true, ..Default::default() }.accepts(&docs[0]));
        assert!(Sort::parse("rank") == Some(Sort::Rank) && Sort::parse("x").is_none());
    }

    #[test]
    fn rank_prefers_published_then_readable_then_score_then_citations() {
        let with = |venue: &str, pdf: bool, score: f64, citations: u32| {
            let mut doc = paper(Some(7), citations, "2025-01-01T00:00:00Z");
            let info = doc.info.as_mut().unwrap();
            info.venue = Some(venue.into());
            info.pdf_url = pdf.then(|| "https://example.org/a.pdf".into());
            info.score = Some(score);
            doc
        };
        let docs = [
            with("arXiv", true, 9.0, 900),
            with("TKDE", false, 9.0, 900),
            with("TKDE", true, 1.0, 900),
            with("TKDE", true, 2.0, 5),
            with("TKDE", true, 2.0, 50),
        ];
        let mut ids: Vec<usize> = (0..docs.len()).collect();
        Filters { sort: Sort::Rank, ..Default::default() }.sort(&mut ids, |&i| docs.get(i));
        assert_eq!(ids, [4, 3, 2, 1, 0]);
    }

    #[test]
    fn rank_leaves_a_search_for_conferences_alone() {
        let event = WebDocument {
            info: Some(Box::new(DocInfo { kind: "event".into(), ..Default::default() })),
            ..Default::default()
        };
        let docs = [event.clone(), event, paper(Some(8), 1, "2025-01-01T00:00:00Z")];
        let mut ids = vec![0usize, 1, 2];
        Filters { sort: Sort::Rank, ..Default::default() }.sort(&mut ids, |&i| docs.get(i));
        assert_eq!(ids, [0, 1, 2]);
    }
}
