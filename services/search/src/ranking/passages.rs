//! Cuts the stored text of an article into passages and scores them against a question. Nothing is
//! kept in memory: a query reads only the articles that ranked best.

use std::collections::{HashMap, HashSet};

use super::bm25::Bm25Scorer;
use crate::index::{Field, SearchIndex};
use crate::text::{fold, number_parts, syllables};

const MIN_WORDS: usize = 80;
const MAX_WORDS: usize = 150;
const USUAL_WORDS: f64 = 110.0;
/// What a word is worth that only the title has.
const TITLE_ONLY: f64 = 0.4;
/// What two neighbouring words are worth, against 1 for a single word.
const PAIR: f64 = 0.5;
const ABBREVIATIONS: [&str; 12] = ["tp", "ts", "ths", "gs", "pgs", "bs", "ks", "cn", "mr", "mrs", "ms", "dr"];

/// The passages of `body` as text; see `spans`.
pub fn split(body: &str) -> Vec<&str> {
    spans(body).into_iter().map(|(start, end)| &body[start..end]).collect()
}

/// `(start, end)` UTF-8 byte offsets of whole sentences packed into passages of 80 to 150 words; the
/// last one may be shorter. `bin/passage_spans.rs` exports them: a change here outdates passage vectors.
pub fn spans(body: &str) -> Vec<(usize, usize)> {
    let mut spans: Vec<(usize, usize, usize)> = Vec::new();
    for (start, end, words) in sentences(body) {
        match spans.last_mut() {
            Some(last) if last.2 < MIN_WORDS => (last.1, last.2) = (end, last.2 + words),
            _ => spans.push((start, end, words)),
        }
    }
    if let [.., before, last] = spans.as_mut_slice()
        && last.2 < MIN_WORDS
        && before.2 + last.2 <= MAX_WORDS
    {
        before.1 = last.1;
        spans.pop();
    }
    spans.into_iter().map(|(start, end, _)| (start, end)).collect()
}

/// `(start, end, words)`. A sentence is cut at `MAX_WORDS - MIN_WORDS`, so a passage never exceeds
/// `MAX_WORDS`.
fn sentences(body: &str) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    let mut words = body.split_whitespace().peekable();
    let offset = |word: &str| word.as_ptr() as usize - body.as_ptr() as usize;
    let (mut start, mut count) = (None, 0);
    while let Some(word) = words.next() {
        let from = *start.get_or_insert(offset(word));
        let end = offset(word) + word.len();
        count += 1;
        let ends = words.peek().is_none_or(|next| {
            count == MAX_WORDS - MIN_WORDS || body[end..offset(next)].contains('\n') || ends_sentence(word, next)
        });
        if ends {
            out.push((from, end, count));
            (start, count) = (None, 0);
        }
    }
    out
}

fn ends_sentence(word: &str, next: &str) -> bool {
    let word = word.trim_end_matches(['"', '\'', '”', '’', '»', ')', ']']);
    let Some(stem) = word.strip_suffix(['.', '!', '?', '…']) else {
        return false;
    };
    let starts = next.chars().find(|c| c.is_alphanumeric()).is_some_and(|c| c.is_uppercase() || c.is_numeric());
    // "TP. Hồ Chí Minh", "J. Biden", "1. Hồ sơ"
    let abbreviation = word.ends_with('.')
        && (stem.chars().count() <= 1 || ABBREVIATIONS.contains(&stem.to_lowercase().as_str()));
    starts && !abbreviation
}

struct Term {
    word: String,
    folded: String,
    idf: f64,
}

/// BM25 over words and pairs of neighbouring words, as a share of the best possible score.
pub struct PassageScorer {
    terms: Vec<Term>,
    /// What an occurrence without the typed accents counts.
    accent_discount: f64,
}

impl PassageScorer {
    pub fn new(question: &str, index: &dyn SearchIndex, accent_discount: f64) -> Self {
        let terms = syllables(question)
            .into_iter()
            .map(|word| {
                let folded = fold(&word);
                let count = |term: &str, folded| index.field_index().map_or(0, |f| f.postings(Field::Body, term, folded).len());
                let exact = count(&word, false);
                let documents = if exact > 0 { exact } else { count(&folded, true) };
                Term { idf: Bm25Scorer::idf(index.total_docs(), documents), word, folded }
            })
            .collect();
        Self { terms, accent_discount }
    }

    /// Words of the title count too: a passage seldom repeats the subject of its article.
    pub fn score(&self, title: &str, passage: &str) -> f64 {
        let (title, text) = (Words::new(title), Words::new(passage));
        // BM25 with k1 = 1.2 and b = 0.75; one mention in a passage of usual length is nearly enough.
        let norm = 1.2 * (0.25 + 0.75 * text.count as f64 / USUAL_WORDS);
        let saturated = |n: f64| (2.0 * n / (n + norm)).min(1.0);
        let found = |words: &Words, term: &Term| {
            let exact = words.exact.get(&term.word).map_or(0, Vec::len) as f64;
            let folded = words.folded.get(&term.folded).map_or(0, Vec::len) as f64;
            saturated(exact).max(self.accent_discount * saturated(folded))
        };
        let (mut score, mut best) = (0.0, 0.0);
        let mut seen = HashSet::new();
        for term in self.terms.iter().filter(|t| seen.insert(&t.word)) {
            let in_title = if found(&title, term) > 0.0 { TITLE_ONLY } else { 0.0 };
            score += term.idf * found(&text, term).max(in_title);
            best += term.idf;
        }
        for pair in self.terms.windows(2) {
            let weight = PAIR * (pair[0].idf + pair[1].idf) / 2.0;
            let empty = Vec::new();
            let after = text.folded.get(&pair[1].folded).unwrap_or(&empty);
            let together = text
                .folded
                .get(&pair[0].folded)
                .is_some_and(|before| before.iter().any(|at| after.contains(&(at + 1))));
            score += if together { weight } else { 0.0 };
            best += weight;
        }
        if best > 0.0 { score / best } else { 0.0 }
    }
}

/// Positions of every word, as written and without accents.
struct Words {
    exact: HashMap<String, Vec<usize>>,
    folded: HashMap<String, Vec<usize>>,
    count: usize,
}

impl Words {
    fn new(text: &str) -> Self {
        let words = syllables(text);
        let mut out = Self { exact: HashMap::new(), folded: HashMap::new(), count: words.len() };
        for (at, word) in words.iter().enumerate() {
            for word in number_parts(word).into_iter().chain([word.as_str()]) {
                out.folded.entry(fold(word)).or_default().push(at);
                out.exact.entry(word.to_owned()).or_default().push(at);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{InvertedIndex, VietnameseTokenizer};
    use crate::model::WebDocument;

    #[test]
    fn passages_are_whole_sentences_of_bounded_length() {
        let sentence = "Ông Nguyễn Văn A. ở TP. Hồ Chí Minh nói giá vàng tăng 1.5 triệu đồng trong tuần. ";
        let body = sentence.repeat(30);
        let passages = split(&body);
        assert!(passages.len() > 2);
        for passage in &passages {
            let words = passage.split_whitespace().count();
            assert!((MIN_WORDS..=MAX_WORDS).contains(&words), "{words}");
            assert!(passage.starts_with("Ông") && passage.ends_with("tuần."), "{passage}");
        }
        assert_eq!(passages.join(" "), body.trim());
    }

    #[test]
    fn splits_text_without_punctuation_and_keeps_short_text() {
        let long = "từ ".repeat(1000);
        let passages = split(&long);
        assert!(passages.iter().all(|p| p.split_whitespace().count() <= MAX_WORDS));
        assert_eq!(passages.iter().map(|p| p.split_whitespace().count()).sum::<usize>(), 1000);
        assert_eq!(split("Một câu ngắn."), ["Một câu ngắn."]);
        assert!(split(" \n ").is_empty());
    }

    #[test]
    fn line_breaks_end_sentences() {
        let lines = sentences("Giá vé\nNgười lớn 60.000 đồng. Trẻ em miễn phí");
        assert_eq!(lines.iter().map(|s| s.2).collect::<Vec<_>>(), [2, 4, 4]);
    }

    #[test]
    fn scores_the_passage_that_answers() {
        let mut index = InvertedIndex::new(std::sync::Arc::new(VietnameseTokenizer::new()));
        for (doc_id, body) in ["giá vàng nhẫn hôm nay", "giá xăng hôm nay", "thời tiết hôm nay"].into_iter().enumerate() {
            let doc = WebDocument { doc_id: doc_id as u32, body_text: Some(body.into()), ..Default::default() };
            index.add_document(&doc).unwrap();
        }
        let score = |question: &str, title: &str, text: &str| PassageScorer::new(question, &index, 0.5).score(title, text);
        let answer = score("giá vàng nhẫn", "", "Giá vàng nhẫn là 148,5 triệu");
        assert!(answer > score("giá vàng nhẫn", "", "Nhẫn bằng vàng có giá riêng"));
        assert!(answer > score("giá vàng nhẫn", "", "Gia vang nhan la 148,5 trieu"));
        assert!(score("giá vàng nhẫn", "Giá vàng", "Hôm nay tăng") > 0.0);
        assert!(answer <= 1.0 && score("giá vàng", "", "mưa") == 0.0 && score("", "", "mưa") == 0.0);
    }
}
