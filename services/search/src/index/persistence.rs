//! Index file: one compact JSON object, the layout of the Java backend with a newer version.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::compressed_postings::{CompressedPostings, b64};
use super::field_index::{FieldIndex, FieldIndexData};
use super::inverted_index::{FORMAT_VERSION, InvertedIndex};
use super::tokenizer::Tokenizer;
use super::vbyte::CodecError;
use crate::model::{DocId, WebDocument};
use crate::storage::write_atomic;

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("doc id {got} added after {previous}")]
    OutOfOrder { previous: DocId, got: DocId },
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Codec(#[from] CodecError),
    #[error("index format version {0} is not supported; delete the index file and rebuild")]
    Version(i64),
    #[error("index has no field postings; delete the index file and rebuild")]
    MissingFields,
    #[error("tokenizer KHÁC: index was built with {found}, current is {expected}")]
    TokenizerMismatch { found: String, expected: String },
}

#[derive(Serialize, Deserialize)]
struct Body(#[serde(with = "b64")] Vec<u8>);

#[derive(Serialize)]
struct BodyRef<'a>(#[serde(serialize_with = "b64::serialize")] &'a [u8]);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedIndex<'a> {
    version: i32,
    tokenizer: String,
    index: BTreeMap<&'a str, CompressedPostings>,
    documents: &'a BTreeMap<DocId, WebDocument>,
    body_texts: BTreeMap<DocId, BodyRef<'a>>,
    doc_length: &'a BTreeMap<DocId, u32>,
    fields: FieldIndexData,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoadedIndex {
    tokenizer: Option<String>,
    index: HashMap<String, CompressedPostings>,
    documents: BTreeMap<DocId, WebDocument>,
    body_texts: Option<BTreeMap<DocId, Body>>,
    doc_length: BTreeMap<DocId, u32>,
    fields: Option<FieldIndexData>,
}

/// Read on its own first, so that an old format reports its version, not a type mismatch.
#[derive(Deserialize)]
struct Header {
    #[serde(default)]
    version: i64,
}

/// Atomic write (see `storage::write_atomic`).
pub fn save(index: &InvertedIndex, path: &Path) -> Result<(), IndexError> {
    let mut terms = BTreeMap::new();
    for (term, list) in &index.postings {
        terms.insert(term.as_str(), CompressedPostings::of(list)?);
    }
    let data = SavedIndex {
        version: FORMAT_VERSION,
        tokenizer: index.tokenizer.name(),
        index: terms,
        documents: &index.documents,
        body_texts: index.bodies.iter().map(|(&id, bytes)| (id, BodyRef(bytes))).collect(),
        doc_length: &index.doc_lengths,
        fields: index.fields.export_data()?,
    };
    write_atomic(path, |out| Ok(serde_json::to_writer(out, &data)?)).map_err(|error| match error {
        crate::Error::Io(e) => IndexError::Io(e),
        crate::Error::Json(e) => IndexError::Json(e),
        other => IndexError::Io(std::io::Error::other(other.to_string())),
    })
}

pub fn load(path: &Path, tokenizer: Arc<dyn Tokenizer>) -> Result<InvertedIndex, IndexError> {
    let bytes = std::fs::read(path)?;
    let header: Header = serde_json::from_slice(&bytes)?;
    if header.version != i64::from(FORMAT_VERSION) {
        return Err(IndexError::Version(header.version));
    }
    let data: LoadedIndex = serde_json::from_slice(&bytes)?;
    drop(bytes);
    let fields = data.fields.ok_or(IndexError::MissingFields)?;
    match data.tokenizer {
        None => tracing::warn!(
            "index {} records no tokenizer; delete it if searches come back empty",
            path.display()
        ),
        Some(found) => {
            let expected = tokenizer.name();
            if found != expected {
                return Err(IndexError::TokenizerMismatch { found, expected });
            }
        }
    }
    let mut index = InvertedIndex::new(tokenizer);
    index.postings.reserve(data.index.len());
    for (term, compressed) in data.index {
        index.postings.insert(term, Arc::new(compressed.to_postings()?));
    }
    index.documents = data.documents;
    index.bodies = data
        .body_texts
        .unwrap_or_default()
        .into_iter()
        .map(|(id, body)| (id, body.0))
        .collect();
    index.doc_lengths = data.doc_length;
    index.fields = FieldIndex::import_data(fields)?;
    index.recompute_derived_state();
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::super::field_index::Field;
    use super::super::search_index::SearchIndex;
    use super::super::tokenizer::Token;
    use super::super::vietnamese_tokenizer::VietnameseTokenizer;
    use super::*;

    struct Renamed(VietnameseTokenizer);

    impl Tokenizer for Renamed {
        fn tokenize(&self, text: &str) -> Vec<Token> {
            self.0.tokenize(text)
        }
        fn name(&self) -> String {
            "VietnameseTokenizer(MaxWeightDP, tu dien khac)".into()
        }
    }

    fn tokenizer() -> Arc<dyn Tokenizer> {
        Arc::new(VietnameseTokenizer::new())
    }

    fn sample() -> InvertedIndex {
        let mut index = InvertedIndex::new(tokenizer());
        index
            .add_document(&WebDocument {
                doc_id: 0,
                url: "https://vnexpress.net/bai-viet".into(),
                title: "Công nghệ mới".into(),
                body_text: Some("Công nghệ trí tuệ nhân tạo đang phát triển".into()),
                outlinks: vec!["https://vnexpress.net/khac".into()],
                crawled_at: "2026-01-01T00:00:00Z".parse().ok(),
                ..Default::default()
            })
            .unwrap();
        index
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/index.json");
        let index = sample();
        save(&index, &path).unwrap();
        save(&index, &path).unwrap();
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let mut loaded = load(&path, tokenizer()).unwrap();
        assert_eq!(loaded.total_docs(), 1);
        assert_eq!(loaded.term_count(), index.term_count());
        assert_eq!(loaded.get_postings("công_nghệ"), index.get_postings("công_nghệ"));
        assert_eq!(loaded.document(0), index.document(0));
        assert_eq!(loaded.body_text(0), index.body_text(0));
        assert_eq!(loaded.average_doc_length(), index.average_doc_length());
        assert_eq!(loaded.field_index().unwrap().average_length(Field::Title), 3.0);
        let again = WebDocument {
            doc_id: 0,
            ..Default::default()
        };
        assert!(matches!(
            loaded.add_document(&again),
            Err(IndexError::OutOfOrder { .. })
        ));
    }

    #[test]
    fn rejects_other_tokenizers_and_formats() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.json");
        save(&sample(), &path).unwrap();
        let renamed = Arc::new(Renamed(VietnameseTokenizer::new()));
        let message = load(&path, renamed).err().unwrap().to_string();
        assert!(message.contains("KHÁC") && message.contains("tu dien khac") && message.contains("dict="));

        let json = std::fs::read_to_string(&path).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value["tokenizer"] = serde_json::Value::Null;
        std::fs::write(&path, value.to_string()).unwrap();
        assert!(load(&path, tokenizer()).is_ok());
        value["index"]["công_nghệ"]["count"] = 1000.into();
        std::fs::write(&path, value.to_string()).unwrap();
        assert!(matches!(load(&path, tokenizer()), Err(IndexError::Codec(_))));
        value.as_object_mut().unwrap().remove("fields");
        std::fs::write(&path, value.to_string()).unwrap();
        assert!(matches!(load(&path, tokenizer()), Err(IndexError::MissingFields)));
        std::fs::write(&path, r#"{"index":{"a":[1]}}"#).unwrap();
        assert!(matches!(load(&path, tokenizer()), Err(IndexError::Version(0))));
        assert!(matches!(
            load(&dir.path().join("none"), tokenizer()),
            Err(IndexError::Io(_))
        ));
    }
}
