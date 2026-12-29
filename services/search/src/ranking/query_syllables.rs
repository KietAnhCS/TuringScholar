
use std::collections::HashSet;

use crate::text::{is_java_blank, is_word_char, split_java_whitespace, strip_diacritics, syllables, unify_tone};

#[derive(Debug, Clone, Default)]
pub struct QuerySyllables {
    pub exact: HashSet<String>,
    pub loose: HashSet<String>,
}

impl QuerySyllables {
    pub fn from_terms<'a>(terms: impl IntoIterator<Item = &'a str>) -> Self {
        let mut out = Self::default();
        for syllable in terms.into_iter().flat_map(|term| term.split('_')) {
            let lower = syllable.to_lowercase();
            if lower.is_empty() {
                continue;
            }
            // Typed without diacritics: may also match accented words.
            if strip_diacritics(&lower).to_lowercase() == lower {
                out.loose.insert(lower.clone());
            }
            out.exact.insert(lower);
        }
        out
    }

    pub fn matches(&self, word: &str) -> bool {
        if word.is_empty() {
            return false;
        }
        let lower = unify_tone(&word.to_lowercase());
        self.exact.contains(&lower)
            || (!self.loose.is_empty()
                && self
                    .loose
                    .contains(&strip_diacritics(&lower).to_lowercase()))
    }

    pub fn is_empty(&self) -> bool {
        self.exact.is_empty()
    }

    pub fn title_match_ratio(&self, title: &str) -> f64 {
        if is_java_blank(title) || self.exact.is_empty() {
            return 0.0;
        }
        let matched = split_java_whitespace(&title.to_lowercase())
            .filter(|word| self.matches(&strip_punctuation(word)))
            .count();
        (matched as f64 / self.exact.len() as f64).min(1.0)
    }
}

/// "Máy," is "Máy"; a number is spelled as in the index: "(148,5)" is "148.5".
pub fn strip_punctuation(word: &str) -> String {
    if word.contains(|c: char| c.is_ascii_digit())
        && let [number] = syllables(word).as_slice()
    {
        return number.clone();
    }
    word.chars().filter(|&c| is_word_char(c)).collect()
}
