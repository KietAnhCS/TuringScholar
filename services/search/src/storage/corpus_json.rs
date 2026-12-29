//! Corpus files: a pretty-printed JSON array of `WebDocument`, shared with the Java backend.

use std::io::{BufWriter, Write};
use std::path::Path;

use crate::Result;
use crate::model::WebDocument;

pub fn load_documents(path: &Path) -> Result<Vec<WebDocument>> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

/// Writes in the order given.
pub fn save_documents(docs: &[WebDocument], path: &Path) -> Result<()> {
    write_atomic(path, |w| Ok(serde_json::to_writer_pretty(w, docs)?))
}

/// Temp file in the target directory, then rename over the target. Creates parent directories.
pub fn write_atomic(
    path: &Path,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent)?;
    let mut tmp = tempfile::Builder::new().suffix(".tmp").tempfile_in(parent)?;
    {
        let mut out = BufWriter::new(tmp.as_file_mut());
        write(&mut out)?;
        out.flush()?;
    }
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/corpus.json");
        let doc = WebDocument { doc_id: 1, url: "http://a/".into(), title: "Tiêu đề".into(), ..Default::default() };
        save_documents(&[], &path).unwrap();
        save_documents(std::slice::from_ref(&doc), &path).unwrap();
        assert_eq!(load_documents(&path).unwrap(), [doc]);
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn loads_the_java_fixture() {
        let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/test-crawled-documents.json"));
        assert!(!load_documents(path).unwrap().is_empty());
    }
}
