
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use super::{Bm25fScorer, RelevanceScorer, ResultRanker, ScorerFactory, compute_page_rank};
use crate::index::{IndexBuilder, InvertedIndex, SearchIndex, VietnameseTokenizer, persistence};
use crate::model::DocId;
use crate::query::{ParsedQuery, QueryParser, resolve};
use crate::{Error, Result};

/// Offline rebuild: `<corpus.json> <output-index.json>`.
pub fn run(args: &[String]) -> Result<()> {
    let [corpus, output] = args else {
        return Err(Error::InvalidArgument(
            "Usage: IndexRebuild <corpus.json> <output-index.json>".into(),
        ));
    };
    let tokenizer = Arc::new(VietnameseTokenizer::new());
    let documents = crate::storage::load_documents(Path::new(corpus))?;
    let index = IndexBuilder::new(tokenizer.clone()).build(documents);
    persistence::save(&index, Path::new(output)).map_err(Error::other)?;
    println!(
        "Rebuilt v{}: {} documents -> {output}",
        crate::index::inverted_index::FORMAT_VERSION,
        index.total_docs()
    );

    let parser = QueryParser::new(tokenizer);
    let query = parser.parse("bóng đá");
    let legacy = ScorerFactory {
        scorer_type: "tfidf".into(),
        recency_weight: 0.0,
        ..ScorerFactory::default()
    };
    let old_scorer = legacy
        .create(
            Arc::new(compute_page_rank(index.all_documents()).scores),
            Arc::default(),
        )
        .map_err(Error::other)?;
    let old_candidates = match parser.build_ast(&query) {
        Some(ast) => ast.evaluate(&index).map_err(Error::other)?,
        None => Vec::new(),
    };
    print(
        "BEFORE (legacy retrieval + TF-IDF/title/PageRank; recency omitted)",
        &old_candidates,
        &query,
        &index,
        old_scorer.as_ref(),
    );
    let candidates = resolve(&index, &query, true).candidate_doc_ids;
    print(
        "AFTER (field retrieval + BM25F)",
        &candidates,
        &query,
        &index,
        &Bm25fScorer::default(),
    );
    Ok(())
}

fn print(
    label: &str,
    candidates: &[DocId],
    query: &ParsedQuery,
    index: &InvertedIndex,
    scorer: &dyn RelevanceScorer,
) {
    let resolved = resolve(index, query, true);
    println!("{label}; candidates={}", candidates.len());
    for result in ResultRanker::default().rank(
        candidates,
        &resolved.query_term_frequency,
        index,
        scorer,
        &HashMap::new(),
        5,
        &query.normalized_text,
    ) {
        println!(
            "  {:.6} | {} | {}",
            result.final_score, result.document.title, result.document.url
        );
    }
}
