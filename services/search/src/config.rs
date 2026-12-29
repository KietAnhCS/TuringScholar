//! Every key of `application.properties`, same environment names and defaults.

use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::{Error, Result};

/// Always allowed, whatever `APP_CORS_ALLOWED_ORIGINS` says (Tauri webview).
pub const TAURI_ORIGINS: [&str; 2] = ["http://tauri.localhost", "tauri://localhost"];
pub const DEFAULT_CORS_ORIGIN: &str = "http://localhost:5173";

#[derive(Debug, Clone, PartialEq)]
pub struct AppConfig {
    pub port: u16,
    pub cors_origins: Vec<String>,
    pub index_path: PathBuf,
    pub crawled_path: PathBuf,
    pub fallback_path: PathBuf,
    pub seed_path: PathBuf,
    pub cache_size: usize,
    pub ranking: RankingProps,
    pub semantic: SemanticProps,
    /// Header of the passage vectors, used by `/api/passages`.
    pub passage_vectors_path: PathBuf,
    /// Header of the article vectors, which rank search results. Without either file search is keyword only.
    pub vectors_path: PathBuf,
    pub embedder_url: String,
    /// `services/assistant/laptop/judge.py`.
    pub judge_url: String,
}

/// How far semantic neighbours may change the keyword ranking.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SemanticProps {
    /// Cosine below which a neighbour is ignored. The scale belongs to the embedding model.
    pub min_similarity: f32,
    /// Weight of the semantic list in the merge; the keyword list has 1.
    pub weight: f64,
    /// What similarity counts when passages are put in order; the words they share with the question have 1.
    pub passage_weight: f64,
}

/// Tuned for `BAAI/bge-m3` on the dev half of `data/eval/queries.json`.
impl Default for SemanticProps {
    fn default() -> Self {
        Self {
            min_similarity: 0.52,
            weight: 1.5,
            passage_weight: 1.0,
        }
    }
}

/// Raw `app.ranking.*` values. Validation belongs to `ranking::ScorerFactory` / `RankingSettings`.
#[derive(Debug, Clone, PartialEq)]
pub struct RankingProps {
    pub scorer: String,
    pub k1: f64,
    pub b: f64,
    pub beta: f64,
    pub gamma: f64,
    pub delta: f64,
    pub title: f64,
    pub description: f64,
    pub body: f64,
    pub url: f64,
    pub accent_insensitive: bool,
    pub accent_discount: f64,
    pub debug: bool,
}

impl Default for RankingProps {
    fn default() -> Self {
        Self {
            scorer: "bm25f".into(),
            k1: 1.2,
            b: 0.75,
            beta: 0.30,
            gamma: 0.10,
            delta: 0.20,
            title: 0.60,
            description: 0.20,
            body: 0.15,
            url: 0.05,
            accent_insensitive: true,
            accent_discount: 0.50,
            debug: false,
        }
    }
}

impl AppConfig {
    pub fn from_env() -> Result<Self> {
        // Deviation: when started outside services/search/, fall back to ../search for the default paths.
        let base = if !Path::new("data").exists() && Path::new("../search/data").exists() {
            "../search/"
        } else {
            ""
        };
        Self::from_lookup(|key| std::env::var(key).ok(), base)
    }

    /// `base` is prefixed to default data paths only.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>, base: &str) -> Result<Self> {
        let path = |key: &str, default: &str| -> PathBuf {
            get(key).map_or_else(|| PathBuf::from(format!("{base}{default}")), PathBuf::from)
        };
        let s = SemanticProps::default();
        let d = RankingProps::default();
        let ranking = RankingProps {
            scorer: get("APP_RANKING_SCORER").unwrap_or(d.scorer),
            k1: parse(&get, "APP_RANKING_BM25_K1", d.k1)?,
            b: parse(&get, "APP_RANKING_BM25_B", d.b)?,
            beta: parse(&get, "APP_RANKING_BETA", d.beta)?,
            gamma: parse(&get, "APP_RANKING_GAMMA", d.gamma)?,
            delta: parse(&get, "APP_RANKING_DELTA", d.delta)?,
            title: parse(&get, "APP_RANKING_FIELDS_TITLE", d.title)?,
            description: parse(&get, "APP_RANKING_FIELDS_DESCRIPTION", d.description)?,
            body: parse(&get, "APP_RANKING_FIELDS_BODY", d.body)?,
            url: parse(&get, "APP_RANKING_FIELDS_URL", d.url)?,
            accent_insensitive: parse(&get, "APP_RANKING_ACCENT_INSENSITIVE", d.accent_insensitive)?,
            accent_discount: parse(&get, "APP_RANKING_ACCENT_DISCOUNT", d.accent_discount)?,
            debug: parse(&get, "APP_RANKING_DEBUG", d.debug)?,
        };
        let cache_size = parse(&get, "APP_SEARCH_CACHE", 200usize)?;
        if cache_size == 0 {
            return Err(Error::InvalidArgument("APP_SEARCH_CACHE must be > 0".into()));
        }
        let mut cors_origins: Vec<String> = get("APP_CORS_ALLOWED_ORIGINS")
            .unwrap_or_else(|| DEFAULT_CORS_ORIGIN.into())
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        for origin in TAURI_ORIGINS {
            if !cors_origins.iter().any(|o| o == origin) {
                cors_origins.push(origin.into());
            }
        }
        Ok(Self {
            port: parse(&get, "SERVER_PORT", 8080u16)?,
            cors_origins,
            // Deviation: never overwrite the Java index.
            index_path: path("APP_INDEX_PATH", "data/index-rs.json"),
            crawled_path: path("APP_CRAWLER_DATA_PATH", "data/crawled-documents.json"),
            fallback_path: path("APP_CRAWLER_FALLBACK_DATA_PATH", "data/crawled-multi.json"),
            seed_path: path("APP_SEED_PATH", "data/seed-documents.json"),
            cache_size,
            ranking,
            semantic: SemanticProps {
                min_similarity: parse(&get, "APP_SEMANTIC_MIN_SIMILARITY", s.min_similarity)?,
                weight: parse(&get, "APP_SEMANTIC_WEIGHT", s.weight)?,
                passage_weight: parse(&get, "APP_SEMANTIC_PASSAGE_WEIGHT", s.passage_weight)?,
            },
            passage_vectors_path: path("APP_PASSAGE_VECTORS_PATH", "data/passages-bge-m3.json"),
            vectors_path: path("APP_VECTORS_PATH", "data/vectors-bge-m3.json"),
            embedder_url: get("APP_SEMANTIC_URL").unwrap_or_else(|| "http://127.0.0.1:8091".into()),
            judge_url: get("APP_JUDGE_URL").unwrap_or_else(|| "http://127.0.0.1:8094".into()),
        })
    }
}

fn parse<T: FromStr>(get: &impl Fn(&str) -> Option<String>, key: &str, default: T) -> Result<T> {
    match get(key) {
        None => Ok(default),
        Some(v) => v
            .trim()
            .parse()
            .map_err(|_| Error::InvalidArgument(format!("invalid value for {key}: {v:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_tauri_origins() {
        let c = AppConfig::from_lookup(|_| None, "").unwrap();
        assert_eq!(c.port, 8080);
        assert_eq!(c.index_path, PathBuf::from("data/index-rs.json"));
        assert_eq!(
            c.cors_origins,
            ["http://localhost:5173", "http://tauri.localhost", "tauri://localhost"]
        );
        let c = AppConfig::from_lookup(
            |k| (k == "APP_CORS_ALLOWED_ORIGINS").then(|| "http://a, tauri://localhost".into()),
            "",
        )
        .unwrap();
        assert_eq!(c.cors_origins, ["http://a", "tauri://localhost", "http://tauri.localhost"]);
    }

    #[test]
    fn rejects_bad_values() {
        assert!(AppConfig::from_lookup(|k| (k == "APP_SEARCH_CACHE").then(|| "0".into()), "").is_err());
        assert!(AppConfig::from_lookup(|k| (k == "SERVER_PORT").then(|| "x".into()), "").is_err());
    }
}
