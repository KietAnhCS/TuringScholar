//! Look up the rank of journals and conferences. The table is written by `python -m ml.scholar`.

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use super::AppState;
use super::error::{blocking, error_response, int_param};

const PATH: &str = "/api/venues";
const CONFERENCES_PATH: &str = "/api/conferences";
const MAX_LIMIT: i32 = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Venue {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acronym: Option<String>,
    /// "journal" or "conference".
    #[serde(rename = "type")]
    pub kind: String,
    pub rank: String,
    pub rank_by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_name: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Body {
    results: Vec<Venue>,
    total_results: usize,
}

pub async fn handler(State(state): State<AppState>, Query(params): Query<HashMap<String, String>>) -> Response {
    let Some(limit) = int_param(&params, "limit", 50) else {
        return error_response(StatusCode::BAD_REQUEST, PATH);
    };
    let limit = limit.clamp(1, MAX_LIMIT) as usize;
    let query = params.get("q").cloned().unwrap_or_default();
    let rank = params.get("rank").cloned().unwrap_or_default();
    blocking(PATH, move || {
        // The file is already in order: A* first.
        let table: Vec<Venue> = std::fs::read(state.engine.venues_path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let found = find(table, &query, &rank);
        let total_results = found.len();
        Body { results: found.into_iter().take(limit).collect(), total_results }
    })
    .await
}

/// The conferences the team follows, nearest deadline first, as `python -m ml.scholar` wrote them.
pub async fn conferences(State(state): State<AppState>) -> Response {
    blocking(CONFERENCES_PATH, move || {
        let list: Vec<serde_json::Value> = std::fs::read(state.engine.venues_path().with_file_name("conferences.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        serde_json::json!({ "results": list })
    })
    .await
}

/// Every word of the query is a word of the name (the start of one is enough), or the query is the acronym.
fn find(table: Vec<Venue>, query: &str, rank: &str) -> Vec<Venue> {
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
    };
    let wanted = words(query);
    let acronym = query.trim();
    let mut found: Vec<Venue> = table
        .into_iter()
        .filter(|v| rank.is_empty() || v.rank == rank)
        .filter(|v| {
            let have = words(&v.name);
            v.acronym.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(acronym))
                || wanted.iter().all(|w| have.iter().any(|h| h.starts_with(w.as_str())))
        })
        .collect();
    // The venue whose acronym was typed comes first.
    found.sort_by_key(|v| !v.acronym.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(acronym)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_acronym_and_words() {
        let venue = |name: &str, acronym: Option<&str>, rank: &str| Venue {
            name: name.into(),
            acronym: acronym.map(str::to_owned),
            kind: "conference".into(),
            rank: rank.into(),
            rank_by: "CORE".into(),
            score: None,
            score_name: None,
        };
        let table = || vec![venue("Computer Vision and Pattern Recognition", Some("CVPR"), "A*"),
                            venue("Pattern Recognition Letters", None, "Q1")];
        assert_eq!(find(table(), "cvpr", "")[0].rank, "A*");
        assert_eq!(find(table(), "pattern recog", "").len(), 2);
        assert_eq!(find(table(), "pattern", "Q1").len(), 1);
        assert_eq!(find(table(), "", "").len(), 2);
        assert!(find(table(), "biology", "").is_empty());
    }
}
