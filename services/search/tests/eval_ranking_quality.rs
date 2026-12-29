//! Ranking regression gate (Java `RankingQualityTest`): known-item search on 40 papers.
//! The corpus is tiny, so this detects breakage, not small quality changes.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use vnsearch::eval::harness::{EvaluationHarness, RankingConfig};
use vnsearch::eval::known_item::KnownItemQueryGenerator;
use vnsearch::eval::metrics;
use vnsearch::index::{InvertedIndex, SearchIndex, VietnameseTokenizer};
use vnsearch::ranking::{ScorerFactory, compute_page_rank};

const MIN_MRR: f64 = 0.90;
const MIN_SUCCESS_AT_5: f64 = 0.95;

#[test]
fn ranking_quality_stays_above_threshold() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/papers.json"
    ));
    let mut docs = vnsearch::storage::load_documents(path).expect("paper fixture");
    assert!(!docs.is_empty());
    docs.sort_by_key(|d| d.doc_id);

    let tokenizer = Arc::new(VietnameseTokenizer::new());
    let mut index = InvertedIndex::new(tokenizer.clone());
    for doc in &docs {
        index.add_document(doc).unwrap();
    }
    let page_rank = Arc::new(compute_page_rank(index.all_documents()).scores);

    let queries = KnownItemQueryGenerator::new(tokenizer).generate(&index, 40, 3, 42);
    assert!(
        !queries.is_empty(),
        "no known-item query could be generated"
    );

    let harness = EvaluationHarness::new(&index, &page_rank);
    let config = RankingConfig {
        label: "BM25F (default)".into(),
        scorer: Arc::from(
            ScorerFactory::default()
                .create(page_rank.clone(), Arc::new(HashMap::new()))
                .unwrap(),
        ),
    };

    let mut reciprocal_ranks = Vec::new();
    let mut hits_at_five = 0.0;
    for query in &queries {
        let ranked = harness.search(&query.query_text, &config, 10);
        reciprocal_ranks.push(metrics::reciprocal_rank_of(&ranked, &query.target_url));
        hits_at_five += metrics::success_at_k(&ranked, &query.target_url, 5);
    }
    let mrr = metrics::mean_reciprocal_rank(&reciprocal_ranks);
    let success_at_five = hits_at_five / queries.len() as f64;
    println!(
        "{} queries on {} documents: MRR = {mrr:.4}, Success@5 = {success_at_five:.4}",
        queries.len(),
        docs.len()
    );
    assert!(mrr >= MIN_MRR, "MRR fell to {mrr:.4}");
    assert!(
        success_at_five >= MIN_SUCCESS_AT_5,
        "Success@5 fell to {success_at_five:.4}"
    );
}
