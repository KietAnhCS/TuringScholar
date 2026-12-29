//! Differential check against the Java backend, on text where both tokenizers still agree. `index_java/` was produced by running the Java
//! `IndexBuilder` + `IndexPersistence.save` on `fixtures/test-crawled-documents.json`;
//! `tokens.txt` is `Tokenizer.name()` followed by one line of tokens per document.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use vnsearch::index::persistence::{IndexError, load, save};
use vnsearch::index::{IndexBuilder, InvertedIndex, SearchIndex, Tokenizer, VietnameseTokenizer, compressed_text};
use vnsearch::index::inverted_index::FORMAT_VERSION;
use vnsearch::storage::load_documents;

fn tests_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(name)
}

fn tokenizer() -> Arc<dyn Tokenizer> {
    Arc::new(VietnameseTokenizer::new())
}

fn build() -> InvertedIndex {
    IndexBuilder::new(tokenizer()).build(load_documents(&tests_dir("fixtures/test-crawled-documents.json")).unwrap())
}

fn json(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Body bytes differ between zlib implementations, so compare the text.
fn inflate_bodies(mut value: serde_json::Value) -> serde_json::Value {
    use base64::Engine;
    for body in value["bodyTexts"].as_object_mut().unwrap().values_mut() {
        let data = base64::engine::general_purpose::STANDARD
            .decode(body.as_str().unwrap())
            .unwrap();
        *body = compressed_text::decompress(&data).into();
    }
    value
}

#[test]
fn tokens_match_java() {
    let tokenizer = VietnameseTokenizer::new();
    let index = build();
    let mut out = String::new();
    for (id, doc) in index.all_documents() {
        let mut doc = doc.clone();
        doc.body_text = Some(index.body_text(*id));
        for token in tokenizer.tokenize(&InvertedIndex::indexable_text(&doc)) {
            out += &format!("{} {} {};", token.term, token.no_diacritic_term, token.position);
        }
        out.push('\n');
    }
    let java = std::fs::read_to_string(tests_dir("index_java/tokens.txt")).unwrap();
    let java = java.replace('\r', "");
    assert_eq!(out, java.split_once('\n').unwrap().1);
}

#[test]
fn saved_index_matches_java() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.json");
    save(&build(), &path).unwrap();
    let mut java = inflate_bodies(json(&tests_dir("index_java/java-index.json")));
    java["version"] = FORMAT_VERSION.into();
    java["tokenizer"] = tokenizer().name().into();
    assert_eq!(inflate_bodies(json(&path)), java);
}

#[test]
fn refuses_a_java_written_index() {
    // Version 4 splits numbers and joins words across punctuation, so it must be rebuilt.
    let old = load(&tests_dir("index_java/java-index.json"), tokenizer());
    assert!(matches!(old, Err(IndexError::Version(4))));
}
