//! The two places where the assistant's model helps the search: it turns a Vietnamese query into the English
//! keywords the papers are written in, and it says which candidates are about the whole question before they are
//! ordered by rank.
//!
//! A candidate only needs most of the words, so ordering by rank alone lifts an A* paper about computer vision
//! above the papers about computer vision in medicine that were asked for. `services/assistant/laptop/judge.py`
//! answers. Optional: without it, the engine orders by the words alone.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Candidates judged for one query, the most relevant ones. About two seconds on the 8 GB card.
pub const POOL: usize = 40;

/// The app gives a search eight seconds.
const TIMEOUT: Duration = Duration::from_secs(6);
/// How long the engine goes without the judge after it failed to answer.
const RETRY_AFTER: Duration = Duration::from_secs(15);

#[derive(Serialize)]
pub struct Candidate<'a> {
    pub title: &'a str,
    #[serde(rename = "abstract")]
    pub summary: &'a str,
}

#[derive(Serialize)]
struct Question<'a> {
    query: &'a str,
    papers: &'a [Candidate<'a>],
}

#[derive(Deserialize)]
struct Verdict {
    keep: Vec<usize>,
}

#[derive(Serialize)]
struct Query<'a> {
    query: &'a str,
}

#[derive(Deserialize)]
struct English {
    english: String,
}

/// Never dropped, because a blocking client must not be dropped inside an async context.
static CLIENT: LazyLock<Option<reqwest::blocking::Client>> = LazyLock::new(|| {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_millis(250))
        .timeout(TIMEOUT)
        .no_proxy()
        .build()
        .ok()
});

/// Client of the judge. Blocking: call it from `spawn_blocking`.
pub struct Judge {
    base: String,
    failed_at: Mutex<Option<Instant>>,
}

impl Judge {
    pub fn new(base_url: &str) -> Self {
        Self {
            base: base_url.trim_end_matches('/').to_owned(),
            failed_at: Mutex::new(None),
        }
    }

    /// Positions in `papers` of those that are on the topic; `None` when the service is down or slow.
    pub fn keep(&self, query: &str, papers: &[Candidate]) -> Option<Vec<usize>> {
        let mut keep = self.ask::<Verdict>("judge", &Question { query, papers })?.keep;
        keep.retain(|&at| at < papers.len());
        Some(keep)
    }

    /// The query as English keywords; `None` when the service is down, slow or has nothing to say.
    pub fn english(&self, query: &str) -> Option<String> {
        let english = self.ask::<English>("query", &Query { query })?.english;
        Some(english.trim().to_owned()).filter(|e| !e.is_empty())
    }

    fn ask<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Option<T> {
        if self.failed_at.lock().is_some_and(|at| at.elapsed() < RETRY_AFTER) {
            return None;
        }
        let answer = self.request(path, body);
        let mut failed_at = self.failed_at.lock();
        match answer {
            Ok(answer) => {
                *failed_at = None;
                Some(answer)
            }
            Err(reason) => {
                tracing::warn!("searching without the assistant: {reason}");
                *failed_at = Some(Instant::now());
                None
            }
        }
    }

    fn request<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T, String> {
        let body = serde_json::to_vec(body).map_err(|e| e.to_string())?;
        let response = CLIENT
            .as_ref()
            .ok_or("no HTTP client")?
            .post(format!("{}/{path}", self.base))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(|e| format!("{e:?}"))?;
        let bytes = response.bytes().map_err(|e| e.to_string())?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())
    }
}
