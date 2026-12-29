
use std::sync::{Arc, LazyLock};

use regex::Regex;

use super::ast::QueryNode;
use crate::index::Tokenizer;
use crate::text::{is_java_blank, java_trim, normalize, split_java_whitespace};

static PHRASE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]*)""#).unwrap());
static QUERY_PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""[^"]*"|[^\t\n\x0B\x0C\r ]+"#).unwrap());

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedQuery {
    pub must_terms: Vec<String>,
    pub phrases: Vec<Vec<String>>,
    pub excluded_terms: Vec<String>,
    pub or_groups: Vec<Vec<String>>,
    pub site_filter: Option<String>,
    pub normalized_text: String,
    pub original_phrases: Vec<String>,
}

impl ParsedQuery {
    /// No quotes, `OR`, `-word` or `site:`, and something to search for.
    pub fn is_plain_keywords(&self) -> bool {
        self.phrases.is_empty()
            && self.or_groups.is_empty()
            && self.excluded_terms.is_empty()
            && self.site_filter.is_none()
            && !is_java_blank(&self.normalized_text)
    }

    /// Ignores excluded terms.
    pub fn is_empty(&self) -> bool {
        self.must_terms.is_empty() && self.phrases.is_empty() && self.or_groups.is_empty()
    }
}

pub struct QueryParser {
    tokenizer: Arc<dyn Tokenizer>,
}

impl QueryParser {
    pub fn new(tokenizer: Arc<dyn Tokenizer>) -> Self {
        Self { tokenizer }
    }
    /// `"phrase"`, `-excluded`, `a OR b`, `site:host`; everything else is an implicit AND.
    pub fn parse(&self, raw_query: &str) -> ParsedQuery {
        if is_java_blank(raw_query) {
            return ParsedQuery::default();
        }

        // Quoted phrases are cut out first so their words are not also must terms.
        let mut phrases_raw = Vec::new();
        let mut remaining = String::new();
        let mut last_end = 0;
        for captures in PHRASE.captures_iter(raw_query) {
            let whole = captures.get(0).expect("group 0");
            remaining.push_str(&raw_query[last_end..whole.start()]);
            if !is_java_blank(&captures[1]) {
                phrases_raw.push(captures[1].to_owned());
            }
            last_end = whole.end();
        }
        remaining.push_str(&raw_query[last_end..]);

        let mut must_raw: Vec<&str> = Vec::new();
        let mut excluded_raw: Vec<&str> = Vec::new();
        let mut or_groups_raw: Vec<Vec<&str>> = Vec::new();
        let mut site_filter = None;
        let words: Vec<&str> = split_java_whitespace(java_trim(&remaining)).collect();
        let mut i = 0;
        while i < words.len() {
            let word = words[i];
            if let Some(host) = strip_site_prefix(word) {
                let host = java_trim(host).to_lowercase();
                if !host.is_empty() {
                    site_filter = Some(host);
                }
            } else if word == "OR" && !must_raw.is_empty() && i + 1 < words.len() {
                let mut group = vec![must_raw.pop().expect("checked non-empty")];
                // "a OR b OR c" is one group.
                while i + 1 < words.len() {
                    group.push(words[i + 1]);
                    i += 1;
                    if words.get(i + 1) != Some(&"OR") {
                        break;
                    }
                    i += 1;
                }
                or_groups_raw.push(group);
            } else if word.len() > 1 && word.starts_with('-') {
                excluded_raw.push(&word[1..]);
            } else if word != "-" {
                must_raw.push(word);
            }
            i += 1;
        }

        // Unquoted words are tokenized together so compounds can form.
        let mut must_terms = self.terms(&must_raw.join(" "));
        let excluded_terms = self.terms(&excluded_raw.join(" "));

        let mut phrases = Vec::new();
        let mut original_phrases = Vec::new();
        for raw in &phrases_raw {
            let terms = self.terms(raw);
            if !terms.is_empty() {
                phrases.push(terms);
                original_phrases.push(normalize(raw));
            }
        }

        let mut or_groups = Vec::new();
        for group in &or_groups_raw {
            let mut alternatives: Vec<String> = group.iter().flat_map(|a| self.terms(a)).collect();
            if alternatives.len() > 1 {
                or_groups.push(alternatives);
            } else {
                must_terms.append(&mut alternatives);
            }
        }

        // OR alternatives do not describe a single phrase.
        let normalized_text = if or_groups_raw.is_empty() {
            positive_text(raw_query)
        } else {
            String::new()
        };
        ParsedQuery {
            must_terms,
            phrases,
            excluded_terms,
            or_groups,
            site_filter,
            normalized_text,
            original_phrases,
        }
    }
    pub fn build_ast(&self, parsed: &ParsedQuery) -> Option<QueryNode> {
        super::ast::build_ast(parsed)
    }

    fn terms(&self, text: &str) -> Vec<String> {
        self.tokenizer.tokenize(text).into_iter().map(|t| t.term).collect()
    }
}

/// Uses a `VietnameseTokenizer`.
impl Default for QueryParser {
    fn default() -> Self {
        Self::new(Arc::new(crate::index::VietnameseTokenizer::new()))
    }
}

/// The rest of the word after a case-insensitive `site:`.
fn strip_site_prefix(word: &str) -> Option<&str> {
    let head = word.get(..5)?;
    head.eq_ignore_ascii_case("site:").then(|| &word[5..])
}

/// The query without exclusions and `site:`, stopwords and word order kept.
fn positive_text(raw_query: &str) -> String {
    let positive: Vec<&str> = QUERY_PART
        .find_iter(raw_query)
        .map(|m| m.as_str())
        .filter(|part| part.starts_with('"') || !(part.starts_with('-') || strip_site_prefix(part).is_some()))
        .collect();
    normalize(&positive.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::Token;

    /// One lowercased term per word; the real dictionary is covered by `tests/query_index.rs`.
    struct Words;

    impl Tokenizer for Words {
        fn tokenize(&self, text: &str) -> Vec<Token> {
            crate::text::syllables(text)
                .into_iter()
                .zip(0..)
                .map(|(term, position)| Token {
                    no_diacritic_term: term.clone(),
                    term,
                    position,
                })
                .collect()
        }
        fn name(&self) -> String {
            "words".into()
        }
    }

    fn parse(query: &str) -> ParsedQuery {
        QueryParser::new(Arc::new(Words)).parse(query)
    }

    #[test]
    fn blank() {
        assert_eq!(parse(""), ParsedQuery::default());
        assert_eq!(parse(" \t\n"), ParsedQuery::default());
        assert!(parse("-a site:x.vn").is_empty());
    }

    #[test]
    fn phrases_exclusions_and_site() {
        let p = parse("\"Máy  Tính\" giá -cũ SITE:VnExpress.net \"\"");
        assert_eq!(p.phrases, [["máy", "tính"]]);
        assert_eq!(p.original_phrases, ["máy tính"]);
        assert_eq!(p.must_terms, ["giá"]);
        assert_eq!(p.excluded_terms, ["cũ"]);
        assert_eq!(p.site_filter.as_deref(), Some("vnexpress.net"));
        assert_eq!(p.normalized_text, "máy tính giá");
        assert_eq!(
            parse("site:a.vn site: x site:b.vn").site_filter.as_deref(),
            Some("b.vn")
        );
        assert_eq!(parse("abc\"x\"def").must_terms, ["abcdef"]);
    }

    #[test]
    fn dash_quirks() {
        let p = parse("-quảng cáo - --x -site:y");
        assert_eq!(p.excluded_terms, ["quảng", "x", "site", "y"]);
        assert_eq!(p.must_terms, ["cáo"]);
        assert_eq!(p.site_filter, None);
        let p = parse("-\"máy tính\"");
        assert_eq!(p.phrases, [["máy", "tính"]]);
        assert!(p.excluded_terms.is_empty());
        assert_eq!(p.normalized_text, "tính");
    }

    #[test]
    fn or_groups() {
        let p = parse("x a OR b OR c y");
        assert_eq!(p.or_groups, [["a", "b", "c"]]);
        assert_eq!(p.must_terms, ["x", "y"]);
        assert_eq!(p.normalized_text, "");
        let p = parse("a -x OR b");
        assert_eq!(
            (p.or_groups, p.excluded_terms),
            (vec![vec!["a".to_owned(), "b".into()]], vec!["x".to_owned()])
        );
        let p = parse("a OR OR b");
        assert_eq!(p.or_groups, [["a", "or"]]);
        assert_eq!(p.must_terms, ["b"]);
        for query in ["OR a", "a OR", "-x OR y", "a or b"] {
            assert!(parse(query).or_groups.is_empty(), "{query}");
        }
        // A group that collapses to one term becomes a must term.
        let p = parse("a OR ...");
        assert!(p.or_groups.is_empty() && p.normalized_text.is_empty());
        assert_eq!(p.must_terms, ["a"]);
    }
}
