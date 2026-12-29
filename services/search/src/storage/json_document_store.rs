use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use super::{DocumentStore, load_documents};
use crate::Result;
use crate::model::WebDocument;

#[derive(Debug, Clone)]
pub struct JsonDocumentStore {
    path: PathBuf,
    label: &'static str,
}

impl JsonDocumentStore {
    pub fn new(path: impl Into<PathBuf>, label: &'static str) -> Self {
        Self { path: path.into(), label }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Peeks only: the file starts with `[` then `{`.
    pub fn has_documents(&self) -> Result<bool> {
        if !self.is_available() {
            return Ok(false);
        }
        let mut tokens = Vec::with_capacity(2);
        for byte in BufReader::new(std::fs::File::open(&self.path)?).bytes() {
            let byte = byte?;
            // Skips whitespace and a UTF-8 BOM.
            if byte.is_ascii_whitespace() || matches!(byte, 0xEF | 0xBB | 0xBF) {
                continue;
            }
            tokens.push(byte);
            if tokens.len() == 2 {
                break;
            }
        }
        Ok(tokens == b"[{")
    }
}

impl DocumentStore for JsonDocumentStore {
    fn is_available(&self) -> bool {
        self.path.is_file()
    }

    fn load_all(&self) -> Result<Vec<WebDocument>> {
        load_documents(&self.path)
    }

    fn describe(&self) -> String {
        format!("{} @ {}", self.label, self.path.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_documents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        let store = JsonDocumentStore::new(&path, "crawled");
        assert!(!store.is_available() && !store.has_documents().unwrap());
        std::fs::write(&path, " [ ]").unwrap();
        assert!(!store.has_documents().unwrap());
        std::fs::write(&path, "[\n {\"url\":\"u\"}]").unwrap();
        assert!(store.has_documents().unwrap());
        assert_eq!(store.load_all().unwrap().len(), 1);
    }
}
