//! Port of `BM25ScorerTest`, `TfIdfScorerTest` and `ScorerDecoratorTest`.

use std::collections::HashMap;
use std::sync::Arc;

use vnsearch::index::{InvertedIndex, SearchIndex, VietnameseTokenizer};
use vnsearch::ranking::decorator::{PageRankBoostScorer, TitleBoostScorer};
use vnsearch::ranking::{
    Bm25Scorer, QueryTerms, RankingError, RelevanceScorer, ScorerFactory, TfIdfScorer,
};
use vnsearch::{DocId, model::WebDocument};

fn doc(id: DocId, title: &str, body: &str) -> WebDocument {
    WebDocument {
        doc_id: id,
        url: format!("https://test.local/{id}"),
        title: title.into(),
        body_text: Some(body.into()),
        ..Default::default()
    }
}

fn index(docs: &[(&str, &str)]) -> InvertedIndex {
    let mut index = InvertedIndex::new(Arc::new(VietnameseTokenizer::new()));
    for (i, (title, body)) in docs.iter().enumerate() {
        index.add_document(&doc(i as DocId, title, body)).unwrap();
    }
    index
}

fn query(term: &str) -> QueryTerms {
    [(term.to_string(), 1)].into_iter().collect()
}

fn ranks(entries: &[(DocId, f64)]) -> Arc<HashMap<DocId, f64>> {
    Arc::new(entries.iter().copied().collect())
}

fn close(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} != {b}");
}

// BM25

#[test]
fn bm25_idf() {
    close(Bm25Scorer::idf(10, 5), std::f64::consts::LN_2, 1e-7);
    close(Bm25Scorer::idf(10, 10), 0.0465200, 1e-7);
    assert!(Bm25Scorer::idf(1000, 5) > Bm25Scorer::idf(1000, 500));
    assert_eq!(Bm25Scorer::idf(100, 0), 0.0);
}

#[test]
fn bm25_term_frequency_saturates() {
    let few = "máy tính ".repeat(3) + "tin tức hôm nay";
    let many = "máy tính ".repeat(30) + "tin tức hôm nay";
    let index = index(&[
        ("Máy tính", &few),
        ("Máy tính", &many),
        ("Khác", "nấu ăn công thức món ngon gia đình"),
    ]);
    let scorer = Bm25Scorer::default();
    let few = scorer.score(&query("máy_tính"), 0, &index);
    let many = scorer.score(&query("máy_tính"), 1, &index);
    assert!(many > few && many < few * 3.0, "{few} -> {many}");
}

#[test]
fn bm25_absent_term_and_empty_index_score_zero() {
    let index_ = index(&[
        ("Bóng đá", "bóng_đá thể thao"),
        ("Nấu ăn", "công thức món ngon"),
    ]);
    assert_eq!(
        Bm25Scorer::default().score(&query("bóng_đá"), 1, &index_),
        0.0
    );
    assert_eq!(
        Bm25Scorer::default().score(&query("abc"), 0, &index(&[])),
        0.0
    );
}

#[test]
fn bm25_length_normalisation() {
    let long = "máy tính ".to_string() + &"chữ đệm không liên quan gì cả ".repeat(30);
    let index = index(&[
        ("Ngắn", "máy tính rất tốt"),
        ("Dài", &long),
        ("Khác", "nấu ăn công thức"),
    ]);
    let q = query("máy_tính");
    let scorer = Bm25Scorer::default();
    assert!(scorer.score(&q, 0, &index) > scorer.score(&q, 1, &index));
    let flat = Bm25Scorer::new(1.2, 0.0).unwrap();
    close(flat.score(&q, 0, &index), flat.score(&q, 1, &index), 1e-9);
}

#[test]
fn bm25_and_tfidf_rank_on_topic_first() {
    let index = index(&[
        (
            "Máy tính xách tay",
            "máy tính xách tay giá rẻ cho sinh viên",
        ),
        ("Công thức nấu ăn", "công thức nấu ăn ngon mỗi ngày"),
    ]);
    let q = query("máy_tính");
    let scorers: [&dyn RelevanceScorer; 2] = [&Bm25Scorer::default(), &TfIdfScorer];
    for scorer in scorers {
        assert!(
            scorer.score(&q, 0, &index) > scorer.score(&q, 1, &index),
            "{}",
            scorer.name()
        );
    }
}

#[test]
fn average_doc_length_is_tracked_correctly() {
    assert_eq!(index(&[]).average_doc_length(), 0.0);
    let index = index(&[("A", "một hai ba"), ("B", "bốn năm sáu bảy tám chín")]);
    let expected = f64::from(index.doc_length(0) + index.doc_length(1)) / 2.0;
    close(index.average_doc_length(), expected, 1e-9);
}

#[test]
fn bm25_rejects_bad_parameters_and_names_itself() {
    assert!(Bm25Scorer::new(-1.0, 0.5).is_err());
    assert!(Bm25Scorer::new(1.2, 1.5).is_err());
    assert_eq!(Bm25Scorer::default().name(), "BM25(k1=1.2,b=0.75)");
}

// TF-IDF

#[test]
fn tfidf_tf_and_idf() {
    assert_eq!(TfIdfScorer::tf(0), 0.0);
    close(TfIdfScorer::tf(1), 1.0, 1e-9);
    close(TfIdfScorer::tf(4), 1.0 + 4f64.log10(), 1e-9);
    close(TfIdfScorer::idf(10, 10), 0.0, 1e-9);
    assert!(TfIdfScorer::idf(100, 1) > TfIdfScorer::idf(100, 50));
    assert_eq!(TfIdfScorer::idf(100, 0), 0.0);
}

#[test]
fn tfidf_scores() {
    let index_ = index(&[
        ("máy tính", "máy tính giá rẻ chất lượng tốt"),
        ("nấu ăn", "công thức nấu ăn ngon mỗi ngày"),
    ]);
    assert!(TfIdfScorer.score(&query("máy_tính"), 0, &index_) > 0.0);
    assert_eq!(TfIdfScorer.score(&query("máy_tính"), 1, &index_), 0.0);
    assert_eq!(TfIdfScorer.score(&query("khong_ton_tai"), 0, &index_), 0.0);

    let index = index(&[
        ("", "internet internet internet mạng"),
        ("", "internet mạng"),
        ("", "chủ đề khác không liên quan"),
    ]);
    let q = query("internet");
    assert!(TfIdfScorer.score(&q, 0, &index) > TfIdfScorer.score(&q, 1, &index));
}

// Decorators

fn decorator_index() -> InvertedIndex {
    // Docs 0 and 1 are identical; doc 3 also has the query in its title.
    index(&[
        ("Tin tức", "máy tính rất tốt"),
        ("Tin tức", "máy tính rất tốt"),
        ("Chủ đề khác", "nấu ăn ngon"),
        ("Máy tính giá tốt", "máy tính rất tốt"),
    ])
}

fn page_rank_boost(
    inner: impl RelevanceScorer + 'static,
    entries: &[(DocId, f64)],
    w: f64,
) -> PageRankBoostScorer {
    PageRankBoostScorer::new(Box::new(inner), ranks(entries), w).unwrap()
}

#[test]
fn page_rank_boost_raises_authoritative_doc_and_is_scale_invariant() {
    let index = decorator_index();
    let q = query("máy_tính");
    let entries = [(0, 0.0001), (1, 0.0100)];
    close(
        TfIdfScorer.score(&q, 0, &index),
        TfIdfScorer.score(&q, 1, &index),
        1e-9,
    );
    let tfidf = page_rank_boost(TfIdfScorer, &entries, 0.5);
    let bm25 = page_rank_boost(Bm25Scorer::default(), &entries, 0.5);
    let ratio = |s: &PageRankBoostScorer| s.score(&q, 1, &index) / s.score(&q, 0, &index);
    assert!(ratio(&tfidf) > 1.0);
    close(ratio(&tfidf), ratio(&bm25), 1e-9);
    assert_eq!(
        page_rank_boost(TfIdfScorer, &[(2, 0.9)], 1.0).score(&q, 2, &index),
        0.0
    );
}

#[test]
fn title_boost_raises_matching_title() {
    let index = decorator_index();
    let q = query("máy_tính");
    let boosted = TitleBoostScorer::new(Box::new(TfIdfScorer), 0.5).unwrap();
    let ratio = |d| boosted.score(&q, d, &index) / TfIdfScorer.score(&q, d, &index);
    assert!(ratio(3) > ratio(0));
    close(ratio(0), 1.0, 1e-12);
}

#[test]
fn zero_weight_is_identity() {
    let index = decorator_index();
    let q = query("máy_tính");
    let base = TfIdfScorer.score(&q, 1, &index);
    let title = TitleBoostScorer::new(Box::new(TfIdfScorer), 0.0).unwrap();
    close(base, title.score(&q, 1, &index), 1e-12);
    close(
        base,
        page_rank_boost(TfIdfScorer, &[(1, 0.5)], 0.0).score(&q, 1, &index),
        1e-12,
    );
}

#[test]
fn decorators_compose_and_names_chain() {
    let pr = page_rank_boost(Bm25Scorer::default(), &[(1, 0.5)], 0.30);
    let scorer = TitleBoostScorer::new(Box::new(pr), 0.10).unwrap();
    assert_eq!(
        scorer.name(),
        "BM25(k1=1.2,b=0.75) + PR x0.30 + title x0.10"
    );
}

#[test]
fn rejects_negative_weights() {
    assert!(TitleBoostScorer::new(Box::new(TfIdfScorer), -1.0).is_err());
    assert!(PageRankBoostScorer::new(Box::new(TfIdfScorer), ranks(&[]), -0.5).is_err());
}

#[test]
fn factory_builds_configured_chain_and_rejects_unknown_type() {
    let factory = ScorerFactory {
        scorer_type: " BM25 ".into(),
        ..Default::default()
    };
    let scorer = factory
        .create(ranks(&[(1, 0.5)]), Arc::new(HashMap::from([(1, 5)])))
        .unwrap();
    assert_eq!(
        scorer.name(),
        "BM25(k1=1.2,b=0.75) + PR x0.30 + title x0.10 + recency x0.20"
    );
    let unknown = ScorerFactory {
        scorer_type: "khong-ton-tai".into(),
        ..Default::default()
    };
    assert!(matches!(
        unknown.create_base(),
        Err(RankingError::UnknownScorer(_))
    ));
}
