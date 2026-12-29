
//! TREC-style pooling: only the union of each configuration's top results is labelled by hand
//! (0 = not relevant, 1 = relevant, 2 = highly relevant).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::metrics::Qrels;
use crate::index::SearchIndex;
use crate::model::DocId;
use crate::text::{is_java_blank, java_trim, split_java_whitespace};

pub const POOL_DEPTH: usize = 5;
const SNIPPET_UNITS: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolEntry {
    pub url: String,
    pub title: Option<String>,
    #[serde(default)]
    pub snippet: String,
    pub relevance: Option<i32>,
    #[serde(rename = "foundBy", default)]
    pub found_by: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryPool {
    pub query: String,
    pub documents: Vec<PoolEntry>,
}

/// `search` gets the position of a label and a query. Documents keep the order in which the
/// systems first returned them, and labels given earlier are carried over.
pub fn build_pools(
    index: &dyn SearchIndex,
    queries: &[&str],
    labels: &[&str],
    labelled: &IndexMap<String, Qrels>,
    search: impl Fn(usize, &str) -> Vec<String>,
) -> Vec<QueryPool> {
    let by_url: HashMap<&str, DocId> = index
        .all_documents()
        .iter()
        .map(|(&id, doc)| (doc.url.as_str(), id))
        .collect();

    queries
        .iter()
        .map(|&query| {
            let mut entries: IndexMap<String, PoolEntry> = IndexMap::new();
            for (at, label) in labels.iter().enumerate() {
                for url in search(at, query).into_iter().take(POOL_DEPTH) {
                    let entry = entries.entry(url).or_insert_with_key(|url| {
                        let id = by_url.get(url.as_str()).copied();
                        let title = id
                            .and_then(|id| index.document(id))
                            .map_or_else(String::new, |d| d.title.clone());
                        PoolEntry {
                            url: url.clone(),
                            title: Some(title),
                            // Java reads the stored document, which has no body, and so always
                            // writes "". The labeller needs the text.
                            snippet: id
                                .map_or_else(String::new, |id| shorten(&index.body_text(id))),
                            relevance: labelled.get(query).and_then(|q| q.get(url)).copied(),
                            found_by: Vec::new(),
                        }
                    });
                    entry.found_by.push((*label).to_owned());
                }
            }
            QueryPool {
                query: query.to_owned(),
                documents: entries.into_values().collect(),
            }
        })
        .collect()
}

/// First 200 UTF-16 units of the whitespace-collapsed text.
fn shorten(text: &str) -> String {
    if is_java_blank(text) {
        return String::new();
    }
    let collapsed = split_java_whitespace(java_trim(text))
        .collect::<Vec<_>>()
        .join(" ");
    let units: Vec<u16> = collapsed.encode_utf16().take(SNIPPET_UNITS + 1).collect();
    if units.len() <= SNIPPET_UNITS {
        return collapsed;
    }
    format!("{}...", String::from_utf16_lossy(&units[..SNIPPET_UNITS]))
}

pub fn write_pools(pools: &[QueryPool], path: &Path) -> crate::Result<()> {
    crate::storage::write_atomic(path, |w| Ok(serde_json::to_writer_pretty(w, pools)?))
}

/// `query -> (url -> grade)`; an unlabelled entry counts as 0.
pub fn load_qrels(path: &Path) -> crate::Result<IndexMap<String, Qrels>> {
    let pools: Vec<QueryPool> = serde_json::from_slice(&std::fs::read(path)?)?;
    Ok(pools
        .into_iter()
        .map(|pool| {
            let judgments = pool
                .documents
                .into_iter()
                .map(|e| (e.url, e.relevance.unwrap_or(0)))
                .collect();
            (pool.query, judgments)
        })
        .collect())
}

/// How much labelling the pool asks for.
pub fn summarise(pools: &[QueryPool]) -> String {
    let total: usize = pools.iter().map(|p| p.documents.len()).sum();
    let max = pools.iter().map(|p| p.documents.len()).max().unwrap_or(0);
    let unique: HashSet<&str> = pools
        .iter()
        .flat_map(|p| &p.documents)
        .map(|e| e.url.as_str())
        .collect();
    let average = if pools.is_empty() {
        0.0
    } else {
        total as f64 / pools.len() as f64
    };
    format!(
        "Pool: {} truy van, {total} muc can gan nhan (trung binh {average:.1}/truy van, nhieu nhat {max}), {} URL phan biet.",
        pools.len(),
        unique.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_cut() {
        assert_eq!(shorten(" \n "), "");
        assert_eq!(shorten("  a \t\n b  "), "a b");
        assert_eq!(shorten(&"ệ".repeat(200)), "ệ".repeat(200));
        assert_eq!(shorten(&"ệ".repeat(201)), format!("{}...", "ệ".repeat(200)));
    }

    #[test]
    fn write_then_load_qrels() {
        let entry = |url: &str, relevance| PoolEntry {
            url: url.into(),
            title: None,
            snippet: String::new(),
            relevance,
            found_by: vec!["a".into()],
        };
        let pools = vec![QueryPool {
            query: "q".into(),
            documents: vec![entry("u1", Some(2)), entry("u2", None)],
        }];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("eval/pool.json");
        write_pools(&pools, &path).unwrap();
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("\"foundBy\"")
        );
        let qrels = load_qrels(&path).unwrap();
        assert_eq!((qrels["q"]["u1"], qrels["q"]["u2"]), (2, 0));
        assert_eq!(
            summarise(&pools),
            "Pool: 1 truy van, 2 muc can gan nhan (trung binh 2.0/truy van, nhieu nhat 2), 2 URL phan biet."
        );
    }
}
