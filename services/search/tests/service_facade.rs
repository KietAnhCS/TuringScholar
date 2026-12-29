//! Ports of `CorpusSelectionTest` and `EmptyCorpusFallbackTest`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use vnsearch::config::AppConfig;
use vnsearch::index::{IndexBuilder, Tokenizer, VietnameseTokenizer, persistence};
use vnsearch::model::WebDocument;
use vnsearch::service::SearchEngineFacade;
use vnsearch::storage::{index_source, save_documents};

fn doc(title: &str, url: &str) -> WebDocument {
    WebDocument {
        title: title.into(),
        url: url.into(),
        body_text: Some(String::new()),
        ..Default::default()
    }
}

fn config(dir: &Path) -> Arc<AppConfig> {
    let file = |name: &str| dir.join(name).display().to_string();
    let env = HashMap::from([
        ("APP_INDEX_PATH", file("index.json")),
        ("APP_CRAWLER_DATA_PATH", file("crawled-documents.json")),
        ("APP_CRAWLER_FALLBACK_DATA_PATH", file("crawled-multi.json")),
        ("APP_SEED_PATH", file("seed.json")),
        ("APP_SEARCH_CACHE", "10".into()),
    ]);
    Arc::new(AppConfig::from_lookup(|k| env.get(k).cloned(), "").unwrap())
}

fn tokenizer() -> Arc<dyn Tokenizer> {
    Arc::new(VietnameseTokenizer::new())
}

fn facade(dir: &Path) -> SearchEngineFacade {
    SearchEngineFacade::init(config(dir), tokenizer())
}

#[test]
fn multi_domain_corpus_replaces_seed_index_and_fresh_index_is_reused() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    let seed = vec![doc("Old seed", "https://seed.local/")];
    save_documents(&seed, &path("seed.json")).unwrap();
    persistence::save(
        &IndexBuilder::new(tokenizer()).build(seed),
        &path("index.json"),
    )
    .unwrap();
    let corpus = [
        doc("Bóng đá", "https://a.local/"),
        doc("Tin bóng đá", "https://b.local/"),
    ];
    std::fs::write(path("crawled-documents.json"), "[  ]\n").unwrap();
    save_documents(&corpus, &path("crawled-multi.json")).unwrap();

    let first = facade(dir.path());
    assert_eq!(first.document_count(), 2);
    assert_eq!(
        first.search("bóng đá", 1, 10, false).results[0].title,
        "Bóng đá"
    );
    assert!(index_source::matches(&path("index.json"), &path("crawled-multi.json")).unwrap());

    let written = std::fs::metadata(path("index.json"))
        .unwrap()
        .modified()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(facade(dir.path()).document_count(), 2);
    assert_eq!(
        std::fs::metadata(path("index.json"))
            .unwrap()
            .modified()
            .unwrap(),
        written
    );

    // Changing the same source invalidates an otherwise valid index.
    save_documents(
        &[doc("Thời tiết", "https://c.local/")],
        &path("crawled-multi.json"),
    )
    .unwrap();
    let third = facade(dir.path());
    assert_eq!(third.document_count(), 1);
    assert_eq!(
        third.search("thời tiết", 1, 10, false).results[0].title,
        "Thời tiết"
    );
}

#[test]
fn reindex_uses_the_same_fallback_and_clears_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let multi = dir.path().join("crawled-multi.json");
    save_documents(&[doc("Bóng đá", "https://a.local/")], &multi).unwrap();
    let facade = facade(dir.path());
    assert_eq!(facade.search("bóng đá", 1, 10, false).total_results, 1);
    save_documents(&[doc("Thời tiết", "https://b.local/")], &multi).unwrap();
    facade.reindex().unwrap();
    assert_eq!(facade.search("bóng đá", 1, 10, false).total_results, 0);
    assert_eq!(facade.search("thời tiết", 1, 10, false).total_results, 1);
}

#[test]
fn empty_and_broken_data_never_stop_startup() {
    let dir = tempfile::tempdir().unwrap();
    let none = facade(dir.path());
    assert_eq!(none.document_count(), 0);
    assert_eq!(none.search("gì đó", 1, 10, false).total_results, 0);

    // An empty corpus does not shadow the seed; a corrupt index is rebuilt.
    std::fs::write(dir.path().join("crawled-documents.json"), "[]").unwrap();
    std::fs::write(dir.path().join("index.json"), "not json").unwrap();
    save_documents(
        &[doc("Mẫu", "https://s.local/")],
        &dir.path().join("seed.json"),
    )
    .unwrap();
    assert_eq!(facade(dir.path()).document_count(), 1);

    std::fs::write(dir.path().join("crawled-documents.json"), "[{ broken").unwrap();
    std::fs::remove_file(dir.path().join("index.json")).unwrap();
    assert_eq!(facade(dir.path()).document_count(), 0);
}

#[test]
fn newest_first_puts_missing_dates_last() {
    let dir = tempfile::tempdir().unwrap();
    let mut docs = [
        doc("a", "u0"),
        doc("b", "u1"),
        doc("c", "u2"),
        doc("d", "u3"),
    ];
    for (i, d) in docs.iter_mut().enumerate() {
        d.doc_id = i as u32;
    }
    docs[1].crawled_at = Some("2026-01-01T00:00:00Z".parse().unwrap());
    docs[3].crawled_at = Some("2026-02-01T00:00:00Z".parse().unwrap());
    save_documents(&docs, &dir.path().join("seed.json")).unwrap();
    let urls: Vec<String> = facade(dir.path())
        .documents_newest_first()
        .into_iter()
        .map(|d| d.url)
        .collect();
    assert_eq!(urls, ["u3", "u1", "u0", "u2"]);
}
