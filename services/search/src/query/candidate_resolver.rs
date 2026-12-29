
use std::cmp::Reverse;

use super::ast::build_ast;
use super::filter::{CandidateFilter, DomainFilter, FilterContext};
use super::parser::ParsedQuery;
use crate::index::{Field, PostingList, SearchIndex, for_candidates};
use crate::model::DocId;
use crate::ranking::{Bm25Scorer, QueryTerms};
use crate::text::fold;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedQuery {
    pub candidate_doc_ids: Vec<DocId>,
    pub query_term_frequency: QueryTerms,
    pub dropped_terms: Vec<String>,
}

impl ResolvedQuery {
    pub fn was_relaxed(&self) -> bool {
        !self.dropped_terms.is_empty()
    }
}

/// How much of a plain keyword query a document must contain.
///
/// A document always needs more than half of the known syllables. On top of that, the IDF of the
/// syllables it contains must reach a share of the total IDF, so a page cannot qualify on common
/// words while missing the rare one ("đất ... Trung Quốc" without "hiếm").
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchRule {
    pub min_weight: f64,
    /// Used only when nothing reaches `min_weight`.
    pub relaxed_weight: f64,
}

impl MatchRule {
    pub const DEFAULT: MatchRule = MatchRule {
        min_weight: 0.70,
        relaxed_weight: 0.60,
    };
    /// Every known syllable.
    pub const ALL: MatchRule = MatchRule {
        min_weight: 1.0,
        relaxed_weight: 1.0,
    };
    /// Any shared syllable is enough: the behaviour before the rule existed, kept as a baseline.
    pub const ANY: MatchRule = MatchRule {
        min_weight: 0.0,
        relaxed_weight: 0.0,
    };
}

impl Default for MatchRule {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Plain keywords follow `MatchRule::DEFAULT`; explicit syntax goes to `resolve_conjunctive`.
pub fn resolve(index: &dyn SearchIndex, parsed: &ParsedQuery, accent_insensitive: bool) -> ResolvedQuery {
    resolve_with(index, parsed, accent_insensitive, MatchRule::DEFAULT)
}

pub fn resolve_with(
    index: &dyn SearchIndex,
    parsed: &ParsedQuery,
    accent_insensitive: bool,
    rule: MatchRule,
) -> ResolvedQuery {
    if !parsed.is_plain_keywords() {
        return resolve_conjunctive(index, parsed, accent_insensitive);
    }
    let mut resolved = ResolvedQuery::default();
    for syllable in crate::text::syllables(&parsed.normalized_text) {
        *resolved.query_term_frequency.entry(syllable).or_insert(0) += 1;
    }

    // Dense per-document counters: doc ids are small and nearly contiguous.
    let mut coverage: Vec<Coverage> = vec![Coverage::default(); index.total_docs()];
    let (mut known, mut total_weight) = (0u32, 0.0f64);
    for syllable in resolved.query_term_frequency.keys() {
        let lists = syllable_postings(index, syllable, accent_insensitive);
        let mut touched = Vec::new();
        for posting in lists.iter().flat_map(|list| list.iter()) {
            let at = posting.doc_id as usize;
            if at >= coverage.len() {
                coverage.resize(at + 1, Coverage::default());
            }
            let slot = &mut coverage[at];
            // Each syllable counts once, however many fields hold it.
            if slot.last_term != known + 1 {
                slot.last_term = known + 1;
                touched.push(posting.doc_id);
            }
        }
        if touched.is_empty() {
            resolved.dropped_terms.push(syllable.clone());
            continue;
        }
        known += 1;
        let weight = Bm25Scorer::idf(index.total_docs(), touched.len());
        total_weight += weight;
        for id in touched {
            let slot = &mut coverage[id as usize];
            slot.count += 1;
            slot.weight += weight;
        }
    }
    if known == 0 {
        // Nothing was relaxed: there is simply no match.
        resolved.dropped_terms.clear();
        return resolved;
    }

    let select = |min_weight: f64| -> Vec<DocId> {
        // The epsilon absorbs rounding when every syllable matches.
        let needed = min_weight * total_weight - 1e-9;
        let majority = if rule == MatchRule::ANY { 1 } else { known / 2 + 1 };
        coverage
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.count >= majority && slot.weight >= needed)
            .map(|(id, _)| id as DocId)
            .collect()
    };
    resolved.candidate_doc_ids = select(rule.min_weight);
    if resolved.candidate_doc_ids.is_empty() && rule.relaxed_weight < rule.min_weight {
        resolved.candidate_doc_ids = select(rule.relaxed_weight);
    }
    resolved
}

#[derive(Clone, Default)]
struct Coverage {
    /// 1-based number of the last syllable seen here.
    last_term: u32,
    count: u32,
    weight: f64,
}

/// Postings that count as "contains this syllable".
///
/// A syllable typed with accents matches itself or the same letters written without any accent,
/// but not a different word: "đất" does not match "đạt". Only when that finds nothing does it
/// fall back to ignoring accents, which rescues a wrongly placed tone mark.
fn syllable_postings(index: &dyn SearchIndex, syllable: &str, accent_insensitive: bool) -> Vec<PostingList> {
    let Some(fields) = index.field_index() else {
        return vec![index.get_postings(syllable)];
    };
    let collect = |term: &str, folded: bool| {
        Field::ALL
            .into_iter()
            .map(|field| fields.postings(field, term, folded))
            .filter(|list| !list.is_empty())
            .collect::<Vec<_>>()
    };
    let mut lists = collect(syllable, false);
    if !accent_insensitive {
        return lists;
    }
    let bare = fold(syllable);
    if bare != syllable {
        lists.extend(collect(&bare, false));
        if !lists.is_empty() {
            return lists;
        }
    }
    collect(&bare, true)
}

/// AND of all clauses; when nothing matches, implicit AND terms are dropped one step at a time.
pub fn resolve_conjunctive(index: &dyn SearchIndex, parsed: &ParsedQuery, accent_insensitive: bool) -> ResolvedQuery {
    let fields = for_candidates(index, accent_insensitive);
    let view: &dyn SearchIndex = match &fields {
        Some(fields) => fields,
        None => index,
    };

    let mut frequency = QueryTerms::default();
    let terms = parsed
        .must_terms
        .iter()
        .chain(parsed.phrases.iter().flatten())
        .chain(parsed.or_groups.iter().flatten());
    for term in terms {
        *frequency.entry(term.clone()).or_insert(0) += 1;
    }

    let (candidate_doc_ids, dropped_terms) = match evaluate(view, parsed) {
        Some(ids) if ids.is_empty() => relax(view, parsed).unwrap_or_default(),
        Some(ids) => (ids, Vec::new()),
        None => Default::default(),
    };
    ResolvedQuery {
        candidate_doc_ids,
        query_term_frequency: frequency,
        dropped_terms,
    }
}

/// Boolean retrieval followed by the post-retrieval filters. `None` without a positive clause.
fn evaluate(index: &dyn SearchIndex, parsed: &ParsedQuery) -> Option<Vec<DocId>> {
    let ast = build_ast(parsed)?;
    let mut candidates = ast.evaluate(index).expect("build_ast always has a positive clause");
    let context = FilterContext { index, parsed };
    let filters: [&dyn CandidateFilter; 1] = [&DomainFilter];
    for filter in filters {
        if !candidates.is_empty() && filter.is_applicable(&context) {
            candidates = filter.apply(candidates, &context);
        }
    }
    Some(candidates)
}

/// The non-empty candidates and the dropped terms, or `None`.
fn relax(index: &dyn SearchIndex, parsed: &ParsedQuery) -> Option<(Vec<DocId>, Vec<String>)> {
    let missing = |term: &String| index.document_frequency(term) == 0;
    let unmatchable =
        parsed.phrases.iter().flatten().any(missing) || parsed.or_groups.iter().any(|group| group.iter().all(missing));
    if parsed.must_terms.is_empty() || unmatchable {
        return None;
    }
    let attempt = |remaining: &[String]| {
        let relaxed = ParsedQuery {
            must_terms: remaining.to_vec(),
            ..parsed.clone()
        };
        evaluate(index, &relaxed).filter(|ids| !ids.is_empty())
    };

    let (mut dropped, mut remaining): (Vec<String>, Vec<String>) = parsed.must_terms.iter().cloned().partition(missing);
    if !dropped.is_empty()
        && let Some(ids) = attempt(&remaining)
    {
        return Some((ids, dropped));
    }
    // Most common first: rarer terms carry more information.
    remaining.sort_by_cached_key(|term| Reverse(index.document_frequency(term)));
    while remaining.len() > 1 {
        dropped.push(remaining.remove(0));
        if let Some(ids) = attempt(&remaining) {
            return Some((ids, dropped));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::posting_list_merger::tests::MockIndex;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    fn must(s: &str) -> ParsedQuery {
        ParsedQuery {
            must_terms: words(s),
            ..Default::default()
        }
    }

    fn index() -> MockIndex {
        MockIndex::new(&["sách xe", "sách", "sách", "hoa"])
    }

    fn conjunctive(parsed: &ParsedQuery) -> ResolvedQuery {
        resolve_conjunctive(&index(), parsed, true)
    }

    #[test]
    fn full_match_is_not_relaxed() {
        let r = conjunctive(&must("sách xe"));
        assert_eq!(r.candidate_doc_ids, [0]);
        assert!(!r.was_relaxed());
    }

    #[test]
    fn unknown_terms_are_dropped_together() {
        let r = conjunctive(&must("sách khongtontai lalala"));
        assert_eq!(r.candidate_doc_ids, [0, 1, 2]);
        assert_eq!(r.dropped_terms, ["khongtontai", "lalala"]);
    }

    #[test]
    fn drops_the_most_common_term_first_but_still_scores_it() {
        let r = conjunctive(&must("sách hoa"));
        assert_eq!((r.candidate_doc_ids, r.dropped_terms), (vec![3], words("sách")));
        assert!(r.query_term_frequency.contains_key("sách") && r.query_term_frequency.contains_key("hoa"));
    }

    #[test]
    fn nothing_to_relax() {
        for parsed in [must("khongtontai"), ParsedQuery::default()] {
            let r = conjunctive(&parsed);
            assert!(r.candidate_doc_ids.is_empty() && !r.was_relaxed());
        }
    }

    #[test]
    fn phrases_exclusions_and_or_groups_are_never_dropped() {
        let phrase = ParsedQuery {
            phrases: vec![words("khongtontai")],
            ..must("sách")
        };
        let exclusion = ParsedQuery {
            excluded_terms: words("hoa"),
            ..must("sách hoa")
        };
        let group = ParsedQuery {
            or_groups: vec![words("khonga khongb")],
            ..must("sách")
        };
        for parsed in [phrase, exclusion, group] {
            let r = conjunctive(&parsed);
            assert!(r.candidate_doc_ids.is_empty() && !r.was_relaxed(), "{parsed:?}");
        }
    }

    #[test]
    fn keyword_path_needs_most_of_the_query() {
        let keyword = |text: &str| ParsedQuery {
            normalized_text: text.into(),
            ..must(text)
        };
        let ids = |text: &str| resolve(&index(), &keyword(text), true).candidate_doc_ids;
        assert_eq!(ids("sách"), [0, 1, 2]);
        assert_eq!(ids("sách xe"), [0]);
        // Two words that never occur together: no result rather than a page about one of them.
        assert!(ids("hoa xe").is_empty());
        // Two of three words are a majority, but here they carry only 56 % of the weight.
        assert!(ids("sách xe hoa").is_empty());
        let relaxed = MatchRule {
            relaxed_weight: 0.50,
            ..MatchRule::DEFAULT
        };
        let r = resolve_with(&index(), &keyword("sách xe hoa"), true, relaxed);
        assert_eq!(r.candidate_doc_ids, [0]);
        assert!(ids("khongtontai").is_empty());

        let unknown = resolve(&index(), &keyword("sách khongtontai"), true);
        assert_eq!(unknown.candidate_doc_ids, [0, 1, 2]);
        assert_eq!(unknown.dropped_terms, ["khongtontai"]);

        let parsed = keyword("hoa xe hoa");
        let r = resolve_with(&index(), &parsed, true, MatchRule::ANY);
        assert_eq!(r.candidate_doc_ids, [0, 3]);
        let frequency: Vec<_> = r.query_term_frequency.iter().map(|(k, &v)| (k.as_str(), v)).collect();
        assert_eq!(frequency, [("hoa", 2), ("xe", 1)]);
        assert!(!r.was_relaxed());
    }

    #[test]
    fn explicit_syntax_uses_the_conjunctive_path() {
        let parsed = ParsedQuery {
            normalized_text: "sách xe".into(),
            excluded_terms: words("hoa"),
            ..must("sách xe")
        };
        assert_eq!(resolve(&index(), &parsed, true).candidate_doc_ids, [0]);
    }
}
