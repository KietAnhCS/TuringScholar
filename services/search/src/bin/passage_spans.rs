//! Writes where `/api/passages` cuts each article, one JSON object per line:
//! `{"url", "bodySha256", "spans": [[start, end], ..]}`, in UTF-8 bytes of `bodyText`.
//!
//! `cargo run --release --bin passage_spans -- data/crawled-documents.json passage-spans.jsonl`

use std::path::Path;

use sha2::{Digest, Sha256};
use vnsearch::ranking::passages::spans;
use vnsearch::storage::{load_documents, write_atomic};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [corpus, output] = args.as_slice() else {
        anyhow::bail!("usage: passage_spans <corpus.json> <output.jsonl>");
    };
    let documents = load_documents(Path::new(corpus))?;
    let mut total = 0;
    write_atomic(Path::new(output), |out| {
        for document in &documents {
            let body = document.body_text.as_deref().unwrap_or("");
            let spans = spans(body);
            total += spans.len();
            let hash = format!("{:x}", Sha256::digest(body));
            let line = serde_json::json!({ "url": document.url, "bodySha256": hash, "spans": spans });
            writeln!(out, "{line}")?;
        }
        Ok(())
    })?;
    println!("{} articles, {total} passages -> {output}", documents.len());
    Ok(())
}
