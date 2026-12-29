//! Java query tests that need the real dictionary and index.

use std::sync::Arc;

use vnsearch::index::{InvertedIndex, SearchIndex, VietnameseTokenizer};
use vnsearch::model::{DocId, WebDocument};
use vnsearch::query::{ParsedQuery, QueryNode, QueryParser, ResolvedQuery, SuggestionService, resolve_conjunctive};

fn index(url: &str, docs: &[(&str, &str)]) -> InvertedIndex {
    let mut index = InvertedIndex::new(Arc::new(VietnameseTokenizer::new()));
    for (id, (title, body)) in docs.iter().enumerate() {
        let doc = WebDocument {
            doc_id: id as DocId,
            url: format!("{url}{id}"),
            title: title.to_string(),
            body_text: Some(body.to_string()),
            ..Default::default()
        };
        index.add_document(&doc).unwrap();
    }
    index
}

fn parse(query: &str) -> ParsedQuery {
    QueryParser::default().parse(query)
}

fn ast_index() -> InvertedIndex {
    index(
        "https://example.vn/",
        &[
            ("A", "máy tính xách tay"),
            ("B", "laptop giá rẻ"),
            ("C", "máy tính giá rẻ"),
            ("D", "điện thoại"),
        ],
    )
}

#[test]
fn parser_with_dictionary() {
    let empty = parse("");
    assert!(empty.must_terms.is_empty() && empty.phrases.is_empty() && empty.excluded_terms.is_empty());
    let simple = parse("máy tính");
    assert_eq!(simple.must_terms, ["máy_tính"]);
    assert!(simple.phrases.is_empty() && simple.excluded_terms.is_empty());
    let phrase = parse("\"trình duyệt web\"");
    assert!(phrase.must_terms.is_empty());
    assert_eq!(phrase.phrases.len(), 1);
    assert_eq!(phrase.phrases[0][0], "trình_duyệt_web");
    let dash = parse("tin tức -giá");
    assert!(dash.excluded_terms.contains(&"giá".to_string()));
    assert!(!dash.must_terms.contains(&"giá".to_string()));
    let combined = parse("\"máy tính\" giá -cũ");
    assert_eq!(combined.phrases.len(), 1);
    assert_eq!(combined.phrases[0][0], "máy_tính");
    assert!(combined.must_terms.contains(&"giá".to_string()));
    assert!(combined.excluded_terms.contains(&"cũ".to_string()));
    let single = parse("-quảng cáo");
    assert_eq!(single.excluded_terms, ["quảng"]);
    assert_eq!(single.must_terms, ["cáo"]);
    assert_eq!(parse("\"trình duyệt\" \"máy tính\"").phrases.len(), 2);
    assert!(parse("tin tức \"\"").phrases.is_empty());
    let site = parse("công nghệ site:vnexpress.net");
    assert_eq!(site.site_filter.as_deref(), Some("vnexpress.net"));
    assert!(!site.must_terms.iter().any(|t| t.contains("site")));
}

#[test]
fn ast_over_inverted_index() {
    let index = ast_index();
    let phrase = |a: &str, b: &str| QueryNode::Phrase {
        terms: vec![a.into(), b.into()],
        original: None,
    };
    let term = QueryNode::Term("máy_tính".into());
    assert_eq!(term.evaluate(&index).unwrap(), [0, 2]);
    assert_eq!(term.estimated_size(&index), 2);
    assert_eq!(phrase("máy_tính", "xách_tay").evaluate(&index).unwrap(), [0]);
    assert!(phrase("xách_tay", "máy_tính").evaluate(&index).unwrap().is_empty());
    assert!(phrase("máy_tính", "rẻ").evaluate(&index).unwrap().is_empty());

    let parser = QueryParser::default();
    let parsed = parser.parse("laptop OR máy tính");
    assert_eq!(parsed.or_groups.len(), 1);
    assert!(parser.build_ast(&parsed).unwrap().describe().contains("OR"));
}

#[test]
fn resolver_over_inverted_index() {
    let docs = [
        ("Tài liệu 0", "sách xe"),
        ("Tài liệu 1", "sách"),
        ("Tài liệu 2", "sách"),
        ("Tài liệu 3", "hoa"),
    ];
    let index = index("http://x.vn/", &docs);
    assert_eq!(index.document_frequency("sách"), 3);
    assert_eq!(index.document_frequency("xe"), 1);
    assert_eq!(index.document_frequency("hoa"), 1);
    assert_eq!(index.document_frequency("khongtontai"), 0);
    let resolve = |q: &str| -> ResolvedQuery { resolve_conjunctive(&index, &parse(q), true) };

    let full = resolve("sách xe");
    assert_eq!(full.candidate_doc_ids, [0]);
    assert!(!full.was_relaxed() && full.dropped_terms.is_empty());
    let unknown = resolve("sách khongtontai");
    assert_eq!(unknown.candidate_doc_ids, [0, 1, 2]);
    assert_eq!(unknown.dropped_terms, ["khongtontai"]);
    assert_eq!(resolve("sách khongtontai lalala").dropped_terms.len(), 2);
    let disjoint = resolve("sách hoa");
    assert_eq!(disjoint.candidate_doc_ids, [3]);
    assert_eq!(disjoint.dropped_terms, ["sách"]);
    assert!(disjoint.query_term_frequency.contains_key("sách"));
    assert!(disjoint.query_term_frequency.contains_key("hoa"));
    for query in ["khongtontai", "\"khongtontai\" sách", "sách khonga OR khongb"] {
        let r = resolve(query);
        assert!(r.candidate_doc_ids.is_empty() && r.dropped_terms.is_empty(), "{query}");
    }
    for query in ["sách hoa -hoa", "", "   "] {
        assert!(resolve(query).candidate_doc_ids.is_empty(), "{query}");
    }
}

#[test]
fn suggestions_from_titles() {
    let title = "Công nghệ máy tính mới nhất";
    let index = index(
        "http://x.vn/",
        &[
            (title, "a"),
            (title, "b"),
            (title, "c"),
            ("Bóng đá hôm nay rất hay", "d"),
        ],
    );
    let service = SuggestionService::new(Arc::new(VietnameseTokenizer::new()));
    service.learn_from_query("bóng chuyền");
    service.rebuild(&index);
    assert!(service.suggest("may", 5).contains(&"máy tính".to_string()));
    // Below the minimum frequency, and learned queries are cleared by a rebuild.
    assert!(service.suggest("bóng", 5).is_empty());
}
