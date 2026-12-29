//! Port of `ResultRankerTest` and `PageRankServiceTest`, plus snippet and syllable cases.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use vnsearch::index::{InvertedIndex, VietnameseTokenizer};
use vnsearch::ranking::query_syllables::QuerySyllables;
use vnsearch::ranking::{
    QueryTerms, RankedResult, ResultRanker, SnippetBuilder, TfIdfScorer, compute_page_rank,
};
use vnsearch::{DocId, model::WebDocument};

fn index(docs: &[(&str, &str)]) -> InvertedIndex {
    let mut index = InvertedIndex::new(Arc::new(VietnameseTokenizer::new()));
    for (i, (title, body)) in docs.iter().enumerate() {
        let doc = WebDocument {
            doc_id: i as DocId,
            url: format!("https://test.local/{i}"),
            title: (*title).into(),
            body_text: Some((*body).into()),
            ..Default::default()
        };
        index.add_document(&doc).unwrap();
    }
    index
}

fn rank(
    index: &InvertedIndex,
    terms: &[&str],
    page_rank: &[(DocId, f64)],
    top_n: usize,
) -> Vec<RankedResult> {
    let query: QueryTerms = terms.iter().map(|t| (t.to_string(), 1)).collect();
    let candidates: Vec<DocId> = (0..5).collect();
    ResultRanker::default().rank(
        &candidates,
        &query,
        index,
        &TfIdfScorer,
        &page_rank.iter().copied().collect(),
        top_n,
        "",
    )
}

#[test]
fn higher_page_rank_wins_when_tfidf_is_equal() {
    let index = index(&[
        ("Trang A", "máy tính giá rẻ"),
        ("Trang B", "máy tính giá rẻ"),
    ]);
    let results = rank(&index, &["máy_tính"], &[(0, 0.1), (1, 0.9)], 10);
    assert_eq!(results[0].document.doc_id, 1);
    assert_eq!(results[0].page_rank_score, 0.9);
    assert_eq!(results.len(), 2);
}

#[test]
fn top_n_limits_result_count() {
    let index = index(&[
        ("T0", "noi dung 0"),
        ("T1", "noi dung 1"),
        ("T2", "noi dung 2"),
        ("T3", "noi dung 3"),
    ]);
    assert_eq!(rank(&index, &["noi_dung"], &[], 3).len(), 3);
    assert!(rank(&index, &["noi_dung"], &[], 0).is_empty());
}

#[test]
fn results_are_sorted_descending() {
    let index = index(&[
        ("A", "internet mạng máy tính"),
        ("B", "internet"),
        ("C", "không liên quan gì cả"),
    ]);
    let results = rank(&index, &["internet"], &[(0, 0.5), (1, 0.3), (2, 0.9)], 10);
    assert_eq!(results.len(), 3);
    assert!(
        results
            .windows(2)
            .all(|w| w[0].final_score >= w[1].final_score)
    );
}

#[test]
fn snippet_highlights_matching_keywords() {
    let index = index(&[(
        "Tieu de",
        "Day la mot bai viet ve internet va cong nghe hien dai",
    )]);
    assert!(
        rank(&index, &["internet"], &[], 1)[0]
            .snippet
            .contains("<mark>internet</mark>")
    );
}

#[test]
fn empty_body_produces_empty_snippet() {
    let index = index(&[("Tieu de", "")]);
    assert_eq!(rank(&index, &["x"], &[], 1)[0].snippet, "");
}

#[test]
fn snippet_does_not_highlight_words_differing_only_by_diacritics() {
    let index = index(&[(
        "Tin ngân hàng",
        "Nhiều ngân hàng cắt giảm cả ngàn nhân sự trong năm nay",
    )]);
    let snippet = &rank(&index, &["ngân", "hàng"], &[], 1)[0].snippet;
    assert!(snippet.contains("<mark>ngân</mark>"), "{snippet}");
    assert!(!snippet.contains("<mark>ngàn</mark>"), "{snippet}");
}

#[test]
fn snippet_highlights_when_user_types_without_diacritics() {
    let index = index(&[(
        "Máy tính",
        "Chiếc máy tính này rất tốt cho sinh viên và dân văn phòng",
    )]);
    let snippet = &rank(&index, &["may_tinh"], &[], 1)[0].snippet;
    assert!(snippet.contains("<mark>máy</mark>"), "{snippet}");
}

#[test]
fn snippet_window_escaping_and_nbsp() {
    let syllables = QuerySyllables::from_terms(["x"]);
    let two = SnippetBuilder::new(2).unwrap();
    assert_eq!(
        two.build("a b <x> \"x\" c d", &syllables),
        "... <mark>&lt;x&gt;</mark> <mark>&quot;x&quot;</mark> ..."
    );
    // NBSP does not split words.
    assert_eq!(two.build("x\u{a0}y z", &syllables), "x\u{a0}y z");
    assert_eq!(two.build(" \n ", &syllables), "");
    assert!(SnippetBuilder::new(0).is_err());
}

#[test]
fn title_match_ratio() {
    let syllables = QuerySyllables::from_terms(["máy_tính"]);
    assert_eq!(syllables.title_match_ratio("Máy, giá tốt"), 0.5);
    let spelled = QuerySyllables::from_terms(["hòa", "148.5"]);
    assert_eq!(spelled.title_match_ratio("Hoà giá (148,5)"), 1.0);
    assert_eq!(syllables.title_match_ratio("máy tính máy tính"), 1.0);
    assert_eq!(syllables.title_match_ratio("  "), 0.0);
}

// PageRank

fn graph(nodes: &[(&str, &[&str])]) -> BTreeMap<DocId, WebDocument> {
    nodes
        .iter()
        .enumerate()
        .map(|(i, (url, links))| {
            let doc = WebDocument {
                doc_id: i as DocId,
                url: (*url).into(),
                outlinks: links.iter().map(|l| l.to_string()).collect(),
                ..Default::default()
            };
            (i as DocId, doc)
        })
        .collect()
}

fn scores(nodes: &[(&str, &[&str])]) -> HashMap<DocId, f64> {
    compute_page_rank(&graph(nodes)).scores
}

#[test]
fn empty_corpus_returns_empty_result() {
    assert!(scores(&[]).is_empty());
}

#[test]
fn symmetric_cycle_is_uniform() {
    let pr = scores(&[("A", &["B"]), ("B", &["C"]), ("C", &["A"])]);
    assert!((0..3).all(|i| (pr[&i] - 1.0 / 3.0).abs() < 1e-4));
}

#[test]
fn scores_sum_to_one() {
    let pr = scores(&[
        ("A", &["B", "C"]),
        ("B", &["C"]),
        ("C", &["A"]),
        ("D", &["C"]),
        ("E", &[]),
    ]);
    assert!((pr.values().sum::<f64>() - 1.0).abs() < 1e-6);
}

#[test]
fn dangling_nodes_get_equal_score() {
    let pr = scores(&[("A", &["B"]), ("B", &["A"]), ("C", &[]), ("D", &[])]);
    assert!((pr[&2] - pr[&3]).abs() < 1e-9);
}

#[test]
fn more_incoming_links_gives_higher_rank() {
    let pr = scores(&[
        ("A", &["B", "C"]),
        ("B", &["C"]),
        ("C", &["A"]),
        ("D", &["C"]),
    ]);
    assert!(pr[&2] > pr[&0] && pr[&0] > pr[&1]);
}

#[test]
fn converges_within_max_iterations() {
    let result = compute_page_rank(&graph(&[("A", &["B"]), ("B", &["A"])]));
    assert!(result.iterations > 0 && result.iterations <= 100);
}

#[test]
fn duplicate_outlinks_carry_extra_weight() {
    let pr = scores(&[("A", &["B", "B", "C"]), ("B", &[]), ("C", &[])]);
    assert!(pr[&1] > pr[&2]);
}
