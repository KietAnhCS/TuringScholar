use chrono::{DateTime, Utc};
use serde::Serialize;

/// Part of an article, cut at sentence ends.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Passage {
    pub url: String,
    pub title: String,
    pub text: String,
    /// 0 is the opening of the article.
    pub position: usize,
    /// How many passages the article has.
    pub passage_count: usize,
    /// How much of the question the passage and its title cover, 0 to 1.
    pub score: f64,
    /// Cosine with the question; missing when search by meaning did not take part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub similarity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_at: Option<DateTime<Utc>>,
    pub crawled_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PassageResponse {
    pub query: String,
    pub time_taken_ms: u64,
    pub passages: Vec<Passage>,
}
