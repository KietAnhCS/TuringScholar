
//! `SearchDiagnostics`: builds `SearchResponse::diagnostics`. Internal to the facade.
//! Uses only query postings and candidate metadata, never body text.

use std::collections::HashSet;

use indexmap::IndexSet;
use serde_json::{Map, Value, json};

use crate::index::{Field, SearchIndex, for_candidates};
use crate::model::DocId;
use crate::query::filter::{CandidateFilter, DomainFilter, FilterContext};
use crate::query::posting_list_merger::{doc_ids_of, union};
use crate::query::{ParsedQuery, ResolvedQuery};
use crate::ranking::RelevanceScorer;
use crate::text::{fold, syllables};

#[allow(clippy::too_many_arguments)]
pub(crate) fn explain(
    original: &str,
    parsed: &ParsedQuery,
    resolved: &ResolvedQuery,
    index: &dyn SearchIndex,
    scorer: &dyn RelevanceScorer,
    folded: bool,
    page_ids: &[DocId],
    page: u32,
    size: u32,
) -> Map<String, Value> {
    let terms: IndexSet<String> = resolved
        .query_term_frequency
        .keys()
        .flat_map(|t| syllables(t))
        .collect();
    let mut matches = Map::new();
    let mut counts = Map::new();
    let mut before: Vec<DocId> = Vec::new();
    if let Some(fields) = index.field_index() {
        for field in Field::ALL {
            let mut ids: Vec<DocId> = Vec::new();
            for term in &terms {
                ids = union(&ids, &doc_ids_of(&fields.postings(field, term, false)));
                if folded {
                    ids = union(
                        &ids,
                        &doc_ids_of(&fields.postings(field, &fold(term), true)),
                    );
                }
            }
            let name = match field {
                Field::Title => "title",
                Field::Description => "description",
                Field::Body => "body",
                Field::Url => "url",
            };
            before = union(&before, &ids);
            counts.insert(name.into(), ids.len().into());
            matches.insert(name.into(), json!(ids));
        }
    }

    let eligible: HashSet<DocId> = resolved.candidate_doc_ids.iter().copied().collect();
    let shown: HashSet<DocId> = page_ids.iter().copied().collect();
    let context = FilterContext { index, parsed };
    let view = for_candidates(index, folded);
    let candidates: &dyn SearchIndex = match &view {
        Some(v) => v,
        None => index,
    };
    let prepared = scorer.as_bm25f().and_then(|s| {
        s.prepare_details(
            &parsed.normalized_text,
            &resolved.query_term_frequency,
            index,
        )
        .ok()
    });
    let documents: Vec<Value> = before
        .iter()
        .map(|&id| {
            let doc = index.document(id);
            let reason = if doc.is_none() {
                Some("missing document metadata".to_owned())
            } else if !eligible.contains(&id) {
                if DomainFilter.is_applicable(&context)
                    && DomainFilter.apply(vec![id], &context).is_empty()
                {
                    Some("site filter".to_owned())
                } else {
                    let excluded = parsed.excluded_terms.iter().find(|t| {
                        doc_ids_of(&candidates.get_postings(t))
                            .binary_search(&id)
                            .is_ok()
                    });
                    Some(match excluded {
                        Some(term) => format!("excluded query term: {term}"),
                        None => "does not satisfy required boolean terms or quoted phrase".into(),
                    })
                }
            } else {
                (!shown.contains(&id)).then(|| "outside requested page after ranking".to_owned())
            };
            let mut entry = json!({
                "docId": id,
                "title": doc.map_or("", |d| d.title.as_str()),
                "url": doc.map_or("", |d| d.url.as_str()),
                "eligible": eligible.contains(&id),
                "returned": shown.contains(&id),
                "excludedReason": reason,
            });
            if let Some(p) = &prepared {
                entry["scores"] = json!(p.explain(id));
            }
            entry
        })
        .collect();

    let report = json!({
        "originalQuery": original,
        "normalizedQuery": parsed.normalized_text,
        "queryTokens": resolved.query_term_frequency.keys().collect::<Vec<_>>(),
        "dictionaryTokens": parsed.must_terms,
        "scorer": scorer.name(),
        "indexedDocuments": index.total_docs(),
        "fieldIndexMatches": matches,
        "fieldIndexMatchCounts": counts,
        "candidateCountBeforeFiltering": before.len(),
        "candidateCountAfterFiltering": resolved.candidate_doc_ids.len(),
        "candidateLimit": "none; top-K is applied after scoring every candidate",
        "minimumScoreThreshold": "none",
        "droppedTerms": resolved.dropped_terms,
        "page": page,
        "pageSize": size,
        "documents": documents,
    });
    match report {
        Value::Object(map) => map,
        _ => unreachable!("json! object literal"),
    }
}
