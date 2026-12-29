//! Port of `BM25FScorerTest`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use unicode_normalization::UnicodeNormalization;
use vnsearch::index::{
    Field, FieldIndex, InvertedIndex, PostingList, SearchIndex, VietnameseTokenizer, persistence,
};
use vnsearch::query::{QueryParser, resolve, resolve_conjunctive};
use vnsearch::ranking::{
    Bm25fScorer, Breakdown, QueryTerms, RankedResult, RankingSettings, RelevanceScorer,
    ResultRanker, ScorerFactory,
};
use vnsearch::{DocId, model::WebDocument};

fn doc(id: DocId, title: &str, description: &str, body: &str) -> WebDocument {
    WebDocument {
        doc_id: id,
        url: format!("https://test.local/{id}"),
        title: title.into(),
        meta_description: Some(description.into()),
        body_text: Some(body.into()),
        ..Default::default()
    }
}

fn index(docs: &[WebDocument]) -> InvertedIndex {
    let mut index = InvertedIndex::new(Arc::new(VietnameseTokenizer::new()));
    for d in docs {
        index.add_document(d).unwrap();
    }
    index
}

fn scorer() -> Bm25fScorer {
    Bm25fScorer::default()
}

fn rank(index: &dyn SearchIndex, raw: &str, scorer: &dyn RelevanceScorer) -> Vec<RankedResult> {
    let query = QueryParser::default().parse(raw);
    let resolved = resolve(index, &query, true);
    ResultRanker::default().rank(
        &resolved.candidate_doc_ids,
        &resolved.query_term_frequency,
        index,
        scorer,
        &HashMap::new(),
        20,
        &query.normalized_text,
    )
}

fn ids(results: &[RankedResult]) -> Vec<DocId> {
    results.iter().map(|r| r.document.doc_id).collect()
}

fn explain(index: &dyn SearchIndex, raw: &str, id: DocId) -> Breakdown {
    let query = QueryParser::default().parse(raw);
    let terms = resolve(index, &query, true).query_term_frequency;
    scorer()
        .prepare_details(&query.normalized_text, &terms, index)
        .unwrap()
        .explain(id)
}

fn candidates(index: &dyn SearchIndex, raw: &str) -> Vec<DocId> {
    resolve(index, &QueryParser::default().parse(raw), true).candidate_doc_ids
}

fn football() -> InvertedIndex {
    let filler = |n| "thông tin ".repeat(n);
    let football = |n| "bóng đá ".repeat(n);
    index(&[
        doc(
            0,
            "Tin tức bóng đá hôm nay",
            "",
            &(football(5) + &filler(95)),
        ),
        doc(
            1,
            "Tổng hợp tin tức thể thao",
            "",
            &(football(30) + &filler(70)),
        ),
        doc(2, "Lịch thi đấu bóng đá", "", &(football(3) + &filler(97))),
        doc(3, "Bóng đá", "", &(football(1) + &filler(99))),
        doc(4, "Nấu ăn", "", &filler(100)),
    ])
}

#[test]
fn required_football_order_and_measured_baseline() {
    let index = football();
    let parser = QueryParser::default();
    let query = parser.parse("bóng đá");
    let legacy = resolve_conjunctive(&index, &query, true);
    let legacy_scorer = ScorerFactory {
        scorer_type: "tfidf".into(),
        page_rank_weight: 0.0,
        recency_weight: 0.0,
        ..Default::default()
    }
    .create(Arc::default(), Arc::default())
    .unwrap();
    let before = ResultRanker::default().rank(
        &parser.build_ast(&query).unwrap().evaluate(&index).unwrap(),
        &legacy.query_term_frequency,
        &index,
        legacy_scorer.as_ref(),
        &HashMap::new(),
        20,
        &query.normalized_text,
    );
    let after = ids(&rank(&index, "bóng đá", &scorer()));
    assert_eq!(after[0], 3);
    let mut middle = after[1..3].to_vec();
    middle.sort();
    assert_eq!(middle, [0, 2]);
    assert_eq!(after[3], 1);
    assert_eq!(before[0].document.doc_id, 1);
}

#[test]
fn title_only_and_meta_only_are_candidates() {
    let index = index(&[
        doc(0, "Bóng đá", "", ""),
        doc(1, "Khác", "Bóng đá", ""),
        doc(2, "Khác", "", "bóng đá"),
    ]);
    assert_eq!(ids(&rank(&index, "bóng đá", &scorer())), [0, 1, 2]);
    assert!(explain(&index, "bóng đá", 1).description > 0.0);
    assert_eq!(explain(&index, "bóng đá", 1).body, 0.0);
}

#[test]
fn body_stuffing_never_exceeds_field_budget_or_title_phrase() {
    let index = index(&[
        doc(0, "Tin bóng đá", "", ""),
        doc(1, "Thể thao", "", &"bóng đá ".repeat(20000)),
    ]);
    assert_eq!(rank(&index, "bóng đá", &scorer())[0].document.doc_id, 0);
    assert!(explain(&index, "bóng đá", 1).body <= 0.15);
}

#[test]
fn title_match_hierarchy_uses_full_query_order() {
    let index = index(&[
        doc(0, "Bóng đá hôm nay", "", ""),
        doc(1, "Tin bóng đá hôm nay mới", "", ""),
        doc(2, "Hôm nay có bóng đá", "", ""),
        doc(3, "Bóng đá", "", "hôm nay"),
        doc(4, "Thể thao", "", "bóng đá hôm nay"),
    ]);
    assert_eq!(
        ids(&rank(&index, "bóng đá hôm nay", &scorer())),
        [0, 1, 2, 3, 4]
    );
}

#[test]
fn repeated_title_words_cannot_fake_all_query_tokens() {
    let index = index(&[doc(0, "bóng bóng bóng", "", "đá hôm nay")]);
    assert_eq!(explain(&index, "bóng đá hôm nay", 0).tier, 1);
}

#[test]
fn unicode_and_case_have_identical_scores() {
    let index = football();
    let decomposed: String = "BÓNG ĐÁ".nfd().collect();
    assert_eq!(
        rank(&index, "bóng đá", &scorer()),
        rank(&index, &decomposed, &scorer())
    );
}

#[test]
fn unaccented_query_finds_accented_titles_and_prefers_literal_match() {
    let index = index(&[doc(0, "Bóng đá", "", ""), doc(1, "bong da", "", "")]);
    assert_eq!(ids(&rank(&index, "bong da", &scorer())), [1, 0]);
    assert_eq!(ids(&rank(&index, "bóng đá", &scorer())), [0, 1]);
}

#[test]
fn accent_fallback_can_be_disabled_for_retrieval_and_scoring() {
    let index = index(&[doc(0, "bong da", "", ""), doc(1, "Bóng đá", "", "")]);
    let query = QueryParser::default().parse("bóng đá");
    assert_eq!(resolve(&index, &query, false).candidate_doc_ids, [1]);
    let settings = RankingSettings {
        accent_insensitive: false,
        ..Default::default()
    };
    let strict = Bm25fScorer::new(settings, 1.2, 0.75).unwrap();
    let terms: QueryTerms = [("bóng_đá".to_string(), 1)].into_iter().collect();
    assert_eq!(
        strict.prepare_with_query(&query.normalized_text, &terms, &index)(0),
        0.0
    );
}

#[test]
fn quoted_phrases_preserve_stopwords_and_cannot_cross_fields() {
    let index = index(&[
        doc(0, "sách và xe", "", ""),
        doc(1, "sách xe", "", ""),
        doc(2, "sách", "xe", ""),
    ]);
    assert_eq!(candidates(&index, "\"sách và xe\""), [0]);
    assert_eq!(candidates(&index, "\"sách xe\""), [1]);
}

#[test]
fn missing_metadata_and_empty_queries_are_safe() {
    let mut a = doc(0, "", "", "bóng đá");
    a.meta_description = None;
    let mut b = doc(1, "", "", "");
    b.meta_description = None;
    b.body_text = None;
    let index = index(&[a, b]);
    assert_eq!(rank(&index, "bóng đá", &scorer()).len(), 1);
    for query in ["", "   ", "!!!"] {
        assert!(rank(&index, query, &scorer()).is_empty(), "{query:?}");
    }
    assert_eq!(scorer().score(&QueryTerms::default(), 0, &index), 0.0);
}

#[test]
fn long_body_is_length_normalized() {
    let index = index(&[
        doc(0, "", "", "bóng đá"),
        doc(
            1,
            "",
            "",
            &("bóng đá ".to_string() + &"thông tin ".repeat(20000)),
        ),
    ]);
    assert!(explain(&index, "bóng đá", 0).body > explain(&index, "bóng đá", 1).body);
}

#[test]
fn url_only_match_is_retrieved_including_percent_encoded_vietnamese() {
    let mut d = doc(0, "", "", "");
    d.url = "https://test.local/b%C3%B3ng-%C4%91%C3%A1".into();
    let index = index(&[d]);
    assert_eq!(rank(&index, "bóng đá", &scorer()).len(), 1);
    assert!(explain(&index, "bóng đá", 0).url > 0.0);
}

#[test]
fn ties_use_ascending_doc_id_regardless_of_candidate_order() {
    let index = index(&[doc(0, "Bóng đá", "", ""), doc(1, "Bóng đá", "", "")]);
    let query = QueryParser::default().parse("bóng đá");
    let resolved = resolve(&index, &query, true);
    let ranked = ResultRanker::default().rank(
        &[1, 0],
        &resolved.query_term_frequency,
        &index,
        &scorer(),
        &HashMap::new(),
        1,
        &query.normalized_text,
    );
    assert_eq!(ids(&ranked), [0]);
}

#[test]
fn field_state_and_ranking_survive_persistence() {
    let index = football();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("index.json");
    persistence::save(&index, &file).unwrap();
    let mut loaded = persistence::load(&file, Arc::new(VietnameseTokenizer::new())).unwrap();
    let scores = |i: &InvertedIndex| -> Vec<f64> {
        rank(i, "bóng đá", &scorer())
            .iter()
            .map(|r| r.final_score)
            .collect()
    };
    assert_eq!(scores(&index), scores(&loaded));
    for field in Field::ALL {
        assert_eq!(
            index.field_index().unwrap().average_length(field),
            loaded.field_index().unwrap().average_length(field)
        );
    }
    loaded.add_document(&doc(5, "Bóng đá", "", "")).unwrap();
    assert_eq!(loaded.total_docs(), 6);
}

#[test]
fn old_format_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("old.json");
    persistence::save(&football(), &file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"version\":5"));
    std::fs::write(&file, text.replace("\"version\":5", "\"version\":3")).unwrap();
    assert!(persistence::load(&file, Arc::new(VietnameseTokenizer::new())).is_err());
}

#[test]
fn field_weights_are_configurable_and_normalized() {
    let weights = |title, description, body, url| RankingSettings {
        title,
        description,
        body,
        url,
        ..Default::default()
    };
    for (actual, expected) in weights(60.0, 20.0, 15.0, 5.0)
        .weights()
        .iter()
        .zip([0.6, 0.2, 0.15, 0.05])
    {
        assert!((actual - expected).abs() < 1e-10);
    }
    let index = index(&[doc(0, "", "bóng đá", ""), doc(1, "", "", "bóng đá")]);
    let body_first = Bm25fScorer::new(weights(0.0, 0.0, 1.0, 0.0), 1.2, 0.75).unwrap();
    // Field weights cannot override the structural description-phrase tier.
    assert_eq!(rank(&index, "bóng đá", &body_first)[0].document.doc_id, 0);
    assert!(weights(0.0, 0.0, 0.0, 0.0).validate().is_err());
    assert!(Bm25fScorer::new(weights(0.0, 0.0, 0.0, 0.0), 1.2, 0.75).is_err());
}

#[test]
fn page_rank_and_recency_cannot_reverse_title_hierarchy() {
    let index = football();
    let boosted = ScorerFactory {
        page_rank_weight: 100.0,
        recency_weight: 100.0,
        ..Default::default()
    }
    .create(
        Arc::new(HashMap::from([(1, 1.0)])),
        Arc::new(HashMap::from([(1, 1000)])),
    )
    .unwrap();
    let ranked = ids(&rank(&index, "bóng đá", boosted.as_ref()));
    assert_eq!((ranked[0], ranked[3]), (3, 1));
}

#[test]
fn candidates_beyond_old_limit_remain_eligible() {
    let mut docs: Vec<_> = (0..10001).map(|i| doc(i, "", "", "bóng đá")).collect();
    docs.push(doc(10001, "Bóng đá", "", ""));
    let index = index(&docs);
    assert_eq!(candidates(&index, "bóng đá").len(), 10002);
    assert_eq!(rank(&index, "bóng đá", &scorer())[0].document.doc_id, 10001);
}

#[test]
fn original_positive_phrase_keeps_quoted_text_in_order() {
    let query = QueryParser::default().parse("\"bóng đá\" hôm nay site:test.local -laptop");
    assert_eq!(query.normalized_text, "bóng đá hôm nay");
    let index = index(&[doc(0, "Bóng đá hôm nay", "", "")]);
    assert_eq!(explain(&index, "\"bóng đá\" hôm nay", 0).tier, 5);
}

/// Panics on a corpus scan or body decompression.
struct PostingsOnly(InvertedIndex);

impl SearchIndex for PostingsOnly {
    fn get_postings(&self, term: &str) -> PostingList {
        self.0.get_postings(term)
    }
    fn term_frequency(&self, term: &str, doc_id: DocId) -> u32 {
        self.0.term_frequency(term, doc_id)
    }
    fn positions<'a>(&'a self, term: &str, doc_id: DocId) -> &'a [u32] {
        self.0.positions(term, doc_id)
    }
    fn body_text(&self, _: DocId) -> String {
        panic!("Body decompression during ranking")
    }
    fn document(&self, doc_id: DocId) -> Option<&WebDocument> {
        self.0.document(doc_id)
    }
    fn term_count(&self) -> usize {
        self.0.term_count()
    }
    fn doc_length(&self, doc_id: DocId) -> u32 {
        self.0.doc_length(doc_id)
    }
    fn average_doc_length(&self) -> f64 {
        self.0.average_doc_length()
    }
    fn total_docs(&self) -> usize {
        self.0.total_docs()
    }
    fn all_documents(&self) -> &BTreeMap<DocId, WebDocument> {
        panic!("Corpus scan")
    }
    fn field_index(&self) -> Option<&FieldIndex> {
        self.0.field_index()
    }
}

#[test]
fn query_path_uses_postings_without_corpus_or_body_scan() {
    let index = PostingsOnly(index(&[
        doc(0, "Bóng đá", "", ""),
        doc(1, "Bóng đá", "", ""),
    ]));
    let query = QueryParser::default().parse("bóng đá");
    let resolved = resolve(&index, &query, true);
    assert_eq!(resolved.candidate_doc_ids, [0, 1]);
    let scorer = scorer();
    let score = scorer.prepare_with_query(
        &query.normalized_text,
        &resolved.query_term_frequency,
        &index,
    );
    assert!(score(0) > 8.0);
    assert!(explain(&index, "bóng đá", 1).tier == 5);
}

#[test]
fn default_factory_uses_bm25f() {
    assert!(
        ScorerFactory::default()
            .create_base()
            .unwrap()
            .as_bm25f()
            .is_some()
    );
}

#[test]
fn description_phrase_outranks_partial_title_and_body_stuffing() {
    let index = index(&[
        doc(0, "bóng", "", ""),
        doc(1, "", "bóng đá", ""),
        doc(2, "", "", &"bóng đá ".repeat(20000)),
        doc(3, "đá và bóng", "", ""),
    ]);
    assert_eq!(ids(&rank(&index, "bóng đá", &scorer()))[..2], [3, 1]);
    assert_eq!(explain(&index, "bóng đá", 1).tier, 2);
}

#[test]
fn keyword_query_needs_both_words_but_in_any_field() {
    let mut a = doc(3, "", "", "");
    a.url = "https://test.local/da".into();
    let index = index(&[
        doc(0, "bóng", "", ""),
        doc(1, "", "đá", ""),
        doc(2, "", "", "bóng"),
        a,
        doc(4, "Bóng đá", "", ""),
        doc(5, "bóng", "", "đá"),
    ]);
    // Pages with one of the two words used to be results as well.
    assert_eq!(candidates(&index, "bóng đá"), [4, 5]);
    assert_eq!(candidates(&index, "bóng"), [0, 2, 4, 5]);
    assert_eq!(rank(&index, "bóng đá", &scorer())[0].document.doc_id, 4);
}

#[test]
fn phrases_require_word_boundaries_and_retain_stopwords() {
    let index = index(&[
        doc(0, "bóng đám", "", ""),
        doc(1, "bóng đá", "", ""),
        doc(2, "và", "", ""),
    ]);
    assert_eq!(explain(&index, "bóng đá", 0).tier, 1);
    assert_eq!(explain(&index, "bóng đá", 1).tier, 5);
    assert_eq!(candidates(&index, "và"), [2]);
}

#[test]
fn all_requested_queries_use_same_generic_tier_rules() {
    for raw in [
        "bóng đá",
        "công nghệ",
        "trí tuệ nhân tạo",
        "kinh tế Việt Nam",
        "thời tiết",
    ] {
        let index = index(&[
            doc(0, raw, "", ""),
            doc(1, &format!("Tin {raw}"), "", ""),
            doc(2, "", raw, ""),
            doc(3, "", "", &raw.repeat(100)),
        ]);
        assert_eq!(ids(&rank(&index, raw, &scorer())), [0, 1, 2, 3], "{raw}");
    }
}
