//! Search by meaning: vectors of passages or articles made by `ml/semantic/embed.py`, live query vectors from
//! `ml/semantic/serve.py`, and the merge with the keyword ranking.
//!
//! Everything here is optional. Without a vector file or the service, search is keyword only.

use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rayon::prelude::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::datastructure::top_k;
use crate::model::DocId;
use crate::{Error, Result};

/// Neighbours taken from the vector index for one query.
pub const DEPTH: usize = 50;
/// Keyword results that take part in the merge; the rest follow in keyword order.
pub const LEXICAL_DEPTH: usize = 1000;
/// Reciprocal rank fusion constant from Cormack et al. (2009).
const RRF_K: f64 = 60.0;

/// The model runs on the CPU: its first answer after a quiet spell can take more than a second and a half.
const TIMEOUT: Duration = Duration::from_millis(3000);
/// How long keyword search runs alone after the service failed to answer.
const RETRY_AFTER: Duration = Duration::from_secs(15);

#[derive(Deserialize)]
struct Header {
    model: String,
    dim: usize,
    urls: Vec<String>,
}

/// Exact nearest neighbours over unit vectors. Ten thousand articles need about four million
/// multiplications, so an approximate index would not pay off yet.
pub struct VectorIndex {
    model: String,
    dim: usize,
    vectors: Vec<f32>,
    doc_ids: Vec<DocId>,
}

impl VectorIndex {
    /// Reads `<name>.json` and the `<name>.bin` beside it. Vectors are matched to documents by
    /// URL, so a file made before the last crawl still serves the articles it knows.
    pub fn load<'a>(
        header_path: &Path,
        documents: impl Iterator<Item = (DocId, &'a str)>,
    ) -> Result<Self> {
        let header: Header = serde_json::from_slice(&std::fs::read(header_path)?)?;
        let bytes = std::fs::read(header_path.with_extension("bin"))?;
        let row = header.dim * 4;
        if row == 0 || bytes.len() != header.urls.len() * row {
            return Err(Error::Other(format!(
                "{} does not match its vector file",
                header_path.display()
            )));
        }
        let ids: HashMap<&str, DocId> = documents.map(|(id, url)| (url, id)).collect();
        let (mut vectors, mut doc_ids) = (Vec::new(), Vec::new());
        for (url, chunk) in header.urls.iter().zip(bytes.chunks_exact(row)) {
            if let Some(&id) = ids.get(url.as_str()) {
                doc_ids.push(id);
                vectors.extend(
                    chunk
                        .chunks_exact(4)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                );
            }
        }
        Ok(Self {
            model: header.model,
            dim: header.dim,
            vectors,
            doc_ids,
        })
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn len(&self) -> usize {
        self.doc_ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.doc_ids.is_empty()
    }

    /// Most similar first; ties go to the lower doc id. Empty for a vector of the wrong size.
    pub fn nearest(&self, query: &[f32], depth: usize, min_similarity: f32) -> Vec<(DocId, f32)> {
        if query.len() != self.dim {
            return Vec::new();
        }
        let scored = self
            .vectors
            .chunks_exact(self.dim)
            .zip(&self.doc_ids)
            .map(|(row, &id)| (id, row.iter().zip(query).map(|(a, b)| a * b).sum::<f32>()))
            .filter(|&(_, similarity)| similarity >= min_similarity);
        top_k(scored, depth, |a: &(DocId, f32), b: &(DocId, f32)| {
            a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0))
        })
    }
}

#[derive(Deserialize)]
struct PassageHeader {
    model: String,
    dim: usize,
    articles: Vec<PassageRows>,
}

#[derive(Deserialize)]
struct PassageRows {
    url: String,
    #[serde(rename = "bodySha256")]
    body_sha256: String,
    /// Rows of the vector file that belong to the article, in reading order.
    passages: usize,
}

/// One 8-bit vector per passage of `ranking::passages::spans`: 1 KB each instead of 4, for a
/// rounding error far below the differences that matter.
pub struct PassageVectors {
    model: String,
    dim: usize,
    vectors: Vec<i8>,
    /// Document and the rows that are its passages.
    articles: Vec<(DocId, std::ops::Range<usize>)>,
    by_doc: HashMap<DocId, usize>,
}

impl PassageVectors {
    /// Like `VectorIndex::load`. `body` gives the stored text: an article whose text is not the one
    /// that was cut and embedded is left out, because its rows would point at other passages.
    pub fn load<'a>(
        header_path: &Path,
        documents: impl Iterator<Item = (DocId, &'a str)>,
        body: impl Fn(DocId) -> String + Sync,
    ) -> Result<Self> {
        let header: PassageHeader = serde_json::from_slice(&std::fs::read(header_path)?)?;
        let bytes = std::fs::read(header_path.with_extension("bin"))?;
        let rows: usize = header.articles.iter().map(|a| a.passages).sum();
        if header.dim == 0 || bytes.len() != rows * header.dim {
            return Err(Error::Other(format!("{} does not match its vector file", header_path.display())));
        }
        let ids: HashMap<&str, DocId> = documents.map(|(id, url)| (url, id)).collect();
        let mut first = 0;
        let known: Vec<(DocId, &str, std::ops::Range<usize>)> = header
            .articles
            .iter()
            .filter_map(|article| {
                let range = first..first + article.passages;
                first = range.end;
                Some((*ids.get(article.url.as_str())?, article.body_sha256.as_str(), range))
            })
            .collect();
        let articles: Vec<_> = known
            .into_par_iter()
            .filter(|(id, hash, rows)| !rows.is_empty() && format!("{:x}", Sha256::digest(body(*id))) == *hash)
            .map(|(id, _, rows)| (id, rows))
            .collect();
        Ok(Self {
            model: header.model,
            dim: header.dim,
            vectors: bytes.into_iter().map(|b| b as i8).collect(),
            by_doc: articles.iter().enumerate().map(|(at, (id, _))| (*id, at)).collect(),
            articles,
        })
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// Articles that have vectors.
    pub fn len(&self) -> usize {
        self.articles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.articles.is_empty()
    }

    fn similarities(&self, query: &[i32], scale: f32, rows: &std::ops::Range<usize>) -> impl Iterator<Item = f32> {
        self.vectors[rows.start * self.dim..rows.end * self.dim]
            .chunks_exact(self.dim)
            .map(move |row| row.iter().zip(query).map(|(&a, &b)| i32::from(a) * b).sum::<i32>() as f32 * scale)
    }

    /// Articles by their most similar passage, best first; ties go to the lower doc id.
    pub fn nearest(&self, query: &[f32], depth: usize, min_similarity: f32) -> Vec<(DocId, f32)> {
        let Some((query, scale)) = self.quantized(query) else {
            return Vec::new();
        };
        let best: Vec<(DocId, f32)> = self
            .articles
            .par_iter()
            .map(|(id, rows)| (*id, self.similarities(&query, scale, rows).fold(f32::MIN, f32::max)))
            .filter(|&(_, similarity)| similarity >= min_similarity)
            .collect();
        top_k(best.into_iter(), depth, |a: &(DocId, f32), b: &(DocId, f32)| {
            a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0))
        })
    }

    /// The similarity of every passage of an article, in reading order; empty when it has no vectors.
    pub fn of_article(&self, query: &[f32], doc_id: DocId) -> Vec<f32> {
        match (self.quantized(query), self.by_doc.get(&doc_id)) {
            (Some((query, scale)), Some(&at)) => self.similarities(&query, scale, &self.articles[at].1).collect(),
            _ => Vec::new(),
        }
    }

    /// The query in 11 bits, so that a sum over 1024 dimensions fits in 32, and what one step is worth.
    fn quantized(&self, query: &[f32]) -> Option<(Vec<i32>, f32)> {
        const STEPS: f32 = 1023.0;
        (query.len() == self.dim)
            .then(|| (query.iter().map(|v| (v * STEPS).round() as i32).collect(), 1.0 / (STEPS * 127.0)))
    }
}

/// What the engine searches. Articles are ranked by the vector of their opening: on the written queries
/// that beats their best passage, which is often a teaser of another article below the text. The passage
/// vectors find and order passages.
#[derive(Default)]
pub struct Vectors {
    pub articles: Option<VectorIndex>,
    pub passages: Option<PassageVectors>,
}

impl Vectors {
    /// The model of both files; `None` without vectors.
    pub fn model(&self) -> Option<&str> {
        let articles = self.articles.as_ref().map(VectorIndex::model);
        articles.or(self.passages.as_ref().map(PassageVectors::model))
    }

    /// Articles close to the question, by their passages when their openings were not embedded.
    pub fn nearest(&self, query: &[f32], depth: usize, min_similarity: f32) -> Vec<(DocId, f32)> {
        match (&self.articles, &self.passages) {
            (Some(v), _) => v.nearest(query, depth, min_similarity),
            (None, Some(v)) => v.nearest(query, depth, min_similarity),
            (None, None) => Vec::new(),
        }
    }
}

/// Reciprocal rank fusion: `1 / (60 + rank)` from each list, the semantic one times `weight`.
/// Ranks need no calibration, unlike BM25F scores and cosines. Keyword order breaks ties.
pub fn fuse(lexical: &[DocId], semantic: &[DocId], weight: f64) -> Vec<DocId> {
    let mut scores: HashMap<DocId, f64> = HashMap::new();
    let mut order = Vec::with_capacity(lexical.len() + semantic.len());
    for (list, weight) in [(lexical, 1.0), (semantic, weight)] {
        for (rank, &id) in list.iter().enumerate() {
            let score = scores.entry(id).or_insert_with(|| {
                order.push(id);
                0.0
            });
            *score += weight / (RRF_K + rank as f64 + 1.0);
        }
    }
    // Stable sort: equal scores stay in order of first appearance.
    order.sort_by(|a, b| scores[b].total_cmp(&scores[a]));
    order
}

#[derive(Deserialize)]
struct Embedded {
    model: String,
    vector: Vec<f32>,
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

/// Client of `ml/semantic/serve.py`. Blocking: call it from `spawn_blocking`.
pub struct Embedder {
    endpoint: String,
    failed_at: Mutex<Option<Instant>>,
}

impl Embedder {
    pub fn new(base_url: &str) -> Self {
        Self {
            endpoint: format!("{}/embed", base_url.trim_end_matches('/')),
            failed_at: Mutex::new(None),
        }
    }

    /// `None` when the service is down, slow, or runs another model than the article vectors.
    pub fn embed(&self, text: &str, model: &str) -> Option<Vec<f32>> {
        if self
            .failed_at
            .lock()
            .is_some_and(|at| at.elapsed() < RETRY_AFTER)
        {
            return None;
        }
        let answer = self.request(text).and_then(|e| {
            if e.model == model {
                Ok(e.vector)
            } else {
                Err(format!("service runs {}, vectors use {model}", e.model))
            }
        });
        let mut failed_at = self.failed_at.lock();
        match answer {
            Ok(vector) => {
                *failed_at = None;
                Some(vector)
            }
            Err(reason) => {
                tracing::warn!("semantic search is off, keyword search only: {reason}");
                *failed_at = Some(Instant::now());
                None
            }
        }
    }

    fn request(&self, text: &str) -> std::result::Result<Embedded, String> {
        let client = CLIENT.as_ref().ok_or("no HTTP client")?;
        let body = serde_json::json!({ "text": text }).to_string();
        let answer = client
            .post(&self.endpoint)
            .header("Content-Type", "application/json")
            .body(body)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.bytes())
            .map_err(|e| e.to_string())?;
        serde_json::from_slice(&answer).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(dir: &Path) -> VectorIndex {
        let header = dir.join("v.json");
        std::fs::write(
            &header,
            r#"{"model":"m","dim":2,"hashes":[],"urls":["a","gone","b"]}"#,
        )
        .unwrap();
        let bytes: Vec<u8> = [1.0f32, 0.0, 0.0, 1.0, 0.6, 0.8]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        std::fs::write(dir.join("v.bin"), bytes).unwrap();
        VectorIndex::load(&header, [(7, "a"), (9, "b")].into_iter()).unwrap()
    }

    #[test]
    fn matches_vectors_to_documents_by_url() {
        let dir = tempfile::tempdir().unwrap();
        let index = index(dir.path());
        assert_eq!((index.len(), index.model()), (2, "m"));
        let ids = |query: &[f32], depth, min| -> Vec<DocId> {
            index
                .nearest(query, depth, min)
                .iter()
                .map(|n| n.0)
                .collect()
        };
        assert_eq!(ids(&[1.0, 0.0], 5, 0.0), [7, 9]);
        assert_eq!(ids(&[0.0, 1.0], 1, 0.0), [9]);
        assert_eq!(ids(&[1.0, 0.0], 5, 0.9), [7]);
        assert!(ids(&[1.0], 5, 0.0).is_empty());
    }

    #[test]
    fn rejects_a_truncated_vector_file() {
        let dir = tempfile::tempdir().unwrap();
        index(dir.path());
        std::fs::write(dir.path().join("v.bin"), [0u8; 8]).unwrap();
        assert!(VectorIndex::load(&dir.path().join("v.json"), std::iter::empty()).is_err());
    }

    #[test]
    fn an_article_is_as_near_as_its_best_passage() {
        let dir = tempfile::tempdir().unwrap();
        let header = dir.path().join("p.json");
        let hash = |text: &str| format!("{:x}", Sha256::digest(text));
        let articles = serde_json::json!([
            { "url": "a", "bodySha256": hash("A"), "passages": 2 },
            { "url": "gone", "bodySha256": hash("G"), "passages": 1 },
            { "url": "edited", "bodySha256": hash("old text"), "passages": 1 },
            { "url": "b", "bodySha256": hash("B"), "passages": 1 },
        ]);
        std::fs::write(&header, serde_json::json!({ "model": "m", "dim": 2, "articles": articles }).to_string()).unwrap();
        let rows = [127i8, 0, 0, 127, 127, 0, 127, 0, 76, 102].map(|v| v as u8);
        std::fs::write(dir.path().join("p.bin"), rows).unwrap();
        let body = |id: DocId| ["A", "new text", "B"][id as usize].to_owned();
        let documents = || [(0, "a"), (1, "edited"), (2, "b")].into_iter();
        let index = PassageVectors::load(&header, documents(), body).unwrap();
        assert_eq!(index.len(), 2);

        let near = index.nearest(&[0.0, 1.0], 5, 0.5);
        assert_eq!(near.iter().map(|n| n.0).collect::<Vec<_>>(), [0, 2]);
        assert!((near[0].1 - 1.0).abs() < 0.01 && (near[1].1 - 0.8).abs() < 0.01, "{near:?}");
        assert_eq!(index.of_article(&[0.0, 1.0], 0).len(), 2);
        assert!(index.of_article(&[0.0, 1.0], 1).is_empty() && index.of_article(&[1.0], 0).is_empty());

        std::fs::write(dir.path().join("p.bin"), [0u8; 3]).unwrap();
        assert!(PassageVectors::load(&header, documents(), body).is_err());
    }

    #[test]
    fn fusion_rewards_agreement() {
        assert_eq!(fuse(&[1, 2, 3], &[3, 4], 1.0), [3, 1, 2, 4]);
        assert_eq!(fuse(&[1, 2], &[], 1.0), [1, 2]);
        assert_eq!(fuse(&[], &[5], 1.0), [5]);
        assert_eq!(fuse(&[1, 2], &[2, 1], 0.0), [1, 2]);
    }

    #[test]
    fn a_missing_service_is_not_an_error() {
        // Port 9 (discard) is closed on a normal machine.
        let embedder = Embedder::new("http://127.0.0.1:9/");
        assert_eq!(embedder.embed("x", "m"), None);
        let start = Instant::now();
        assert_eq!(embedder.embed("x", "m"), None);
        assert!(start.elapsed() < Duration::from_millis(50), "no second attempt");
    }
}
