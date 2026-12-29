
use std::sync::Arc;

use indexmap::IndexMap;

use crate::datastructure::Trie;
use crate::index::{SearchIndex, Tokenizer};
use crate::service::language_detector::looks_vietnamese;
use crate::text::{is_java_blank, java_trim, strip_diacritics, unify_tones};

/// How often a phrase must occur in titles to be suggested.
pub const MIN_SUGGESTION_FREQUENCY: i32 = 3;

/// Autocomplete. Thread-safe.
pub struct SuggestionService {
    tokenizer: Arc<dyn Tokenizer>,
    trie: Trie,
}

impl SuggestionService {
    pub fn new(tokenizer: Arc<dyn Tokenizer>) -> Self {
        Self {
            tokenizer,
            trie: Trie::new(),
        }
    }
    /// Replaces the trie with compounds and adjacent token pairs from Vietnamese titles.
    pub fn rebuild(&self, index: &dyn SearchIndex) {
        self.trie.clear();
        let mut frequencies: IndexMap<String, i32> = IndexMap::new();
        for doc in index.all_documents().values() {
            if is_java_blank(&doc.title) || !looks_vietnamese(&doc.title) {
                continue;
            }
            let tokens = self.tokenizer.tokenize(&doc.title);
            for (i, token) in tokens.iter().enumerate() {
                if token.term.contains('_') {
                    *frequencies.entry(token.term.replace('_', " ")).or_insert(0) += 1;
                }
                if let Some(next) = tokens.get(i + 1) {
                    let pair = format!("{} {}", token.term, next.term).replace('_', " ");
                    *frequencies.entry(pair).or_insert(0) += 1;
                }
            }
        }
        for (phrase, frequency) in java_hash_order(frequencies) {
            if frequency >= MIN_SUGGESTION_FREQUENCY {
                self.insert_both_forms(&phrase, frequency);
            }
        }
    }
    /// Call only for queries that returned results.
    pub fn learn_from_query(&self, query: &str) {
        if !is_java_blank(query) {
            self.insert_both_forms(&unify_tones(&java_trim(query).to_lowercase()), 1);
        }
    }
    pub fn suggest(&self, prefix: &str, limit: usize) -> Vec<String> {
        if is_java_blank(prefix) {
            return Vec::new();
        }
        let typed = java_trim(prefix).to_lowercase();
        let mut found = self.trie.get_suggestions(&typed, limit);
        // "hoà" may be a finished word, stored as "hòa", or the start of "hoàn".
        let unified = unify_tones(&typed);
        if unified != typed {
            found.extend(self.trie.get_suggestions(&unified, limit));
            found.truncate(limit);
        }
        found
    }

    /// Accented and unaccented keys, both showing the accented phrase.
    fn insert_both_forms(&self, phrase: &str, frequency: i32) {
        self.trie.insert_with(phrase, Some(phrase), frequency);
        let folded = strip_diacritics(phrase);
        if folded != phrase {
            self.trie.insert_with(&folded, Some(phrase), frequency);
        }
    }
}

/// Iteration order of the Java `HashMap<String, _>` that `SuggestionService` fills. Insertion
/// order into the trie decides ties and which phrase owns a shared unaccented key.
fn java_hash_order(entries: IndexMap<String, i32>) -> Vec<(String, i32)> {
    let mut capacity = 16usize;
    while entries.len() > capacity * 3 / 4 {
        capacity *= 2;
    }
    let mut ordered: Vec<_> = entries.into_iter().collect();
    // Stable: entries of one bucket keep their insertion order.
    ordered.sort_by_cached_key(|(phrase, _)| {
        let hash = phrase.encode_utf16().fold(0u32, |h, unit| {
            h.wrapping_mul(31).wrapping_add(u32::from(unit))
        });
        (hash ^ (hash >> 16)) as usize & (capacity - 1)
    });
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::Token;

    struct NoTokens;

    impl Tokenizer for NoTokens {
        fn tokenize(&self, _: &str) -> Vec<Token> {
            Vec::new()
        }
        fn name(&self) -> String {
            "none".into()
        }
    }

    #[test]
    fn iterates_like_a_java_hash_map() {
        // "q" and "a" share bucket 1 and keep insertion order; "b" is in bucket 2.
        let entries = ["q", "b", "a"].map(|k| (k.to_owned(), 1)).into_iter().collect();
        let keys: Vec<_> = java_hash_order(entries).into_iter().map(|(k, _)| k).collect();
        assert_eq!(keys, ["q", "a", "b"]);
    }

    #[test]
    fn learns_both_forms() {
        let service = SuggestionService::new(Arc::new(NoTokens));
        service.learn_from_query("  Công Nghệ ");
        service.learn_from_query("   ");
        assert_eq!(service.suggest("cong n", 5), ["công nghệ"]);
        assert_eq!(service.suggest(" CÔNG", 5), ["công nghệ"]);
        service.learn_from_query("hoà bình");
        for prefix in ["hoà", "hòa", "hoà b", "hoa b"] {
            assert_eq!(service.suggest(prefix, 5), ["hòa bình"], "{prefix}");
        }
        assert!(service.suggest(" ", 5).is_empty() && service.suggest("c", 0).is_empty());
    }
}
