use serde::{Deserialize, Serialize};

use super::SearchResult;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub query: String,
    pub total_results: usize,
    pub page: u32,
    pub page_size: u32,
    pub time_taken_ms: u64,
    pub results: Vec<SearchResult>,
    pub dropped_terms: Vec<String>,
    /// Set when the assistant checked the results against the question: "matched", or "none" if nothing was on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_check: Option<String>,
    /// The English keywords a query in another language was searched with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub searched_as: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<serde_json::Map<String, serde_json::Value>>,
}
