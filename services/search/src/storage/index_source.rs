//! `<index>.source` records which corpus (path, size, mtime) an index was built from.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub fn fingerprint(corpus: &Path) -> io::Result<String> {
    let path = std::path::absolute(corpus)?;
    let meta = std::fs::metadata(&path)?;
    let millis = meta.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    Ok(format!("{}|{}|{millis}", path.display(), meta.len()))
}

fn manifest_path(index: &Path) -> PathBuf {
    let mut name = OsString::from(index);
    name.push(".source");
    name.into()
}

pub fn matches(index: &Path, corpus: &Path) -> io::Result<bool> {
    let manifest = manifest_path(index);
    if !manifest.is_file() {
        return Ok(false);
    }
    let text = std::fs::read_to_string(manifest)?;
    let current = fingerprint(corpus)?;
    Ok(text.lines().any(|l| l.strip_prefix("corpus=") == Some(current.as_str())))
}

pub fn save(index: &Path, fingerprint: &str) -> io::Result<()> {
    std::fs::write(manifest_path(index), format!("corpus={fingerprint}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_change() {
        let dir = tempfile::tempdir().unwrap();
        let (index, corpus) = (dir.path().join("index-rs.json"), dir.path().join("c.json"));
        std::fs::write(&corpus, "[]").unwrap();
        assert!(!matches(&index, &corpus).unwrap());
        save(&index, &fingerprint(&corpus).unwrap()).unwrap();
        assert!(dir.path().join("index-rs.json.source").is_file());
        assert!(matches(&index, &corpus).unwrap());
        std::fs::write(&corpus, "[ ]").unwrap();
        assert!(!matches(&index, &corpus).unwrap());
    }
}
