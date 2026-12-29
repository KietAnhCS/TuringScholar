//! Weighted compound dictionary loaded into a syllable trie.

use std::sync::{Arc, OnceLock};

use crate::datastructure::SyllableTrie;
use crate::text::normalize;

pub const MAX_SYLLABLES: usize = 4;
pub const UNKNOWN_SYLLABLE_WEIGHT: f64 = 0.5;
pub const CURATED_FREQUENCY: u32 = 10_000_000;
pub const PARAM: [f64; 9] = [0.38, 1.00, 0.14, 2.59, 1.42, 4.42, 1.45, 0.23, 0.10];

const WORDS: &str = include_str!("../../resources/vietnamese-words.txt");
const CURATED: &str = include_str!("../../resources/vietnamese-bigrams.txt");

pub struct VietnameseWordDictionary {
    trie: SyllableTrie,
    param: [f64; 9],
    word_count: usize,
    compound_count: usize,
}

impl VietnameseWordDictionary {
    pub fn new() -> Self {
        Self::with_params(PARAM)
    }

    pub fn with_params(param: [f64; 9]) -> Self {
        let mut dictionary = Self {
            trie: SyllableTrie::with_expected_edges(1 << 16),
            param,
            word_count: 0,
            compound_count: 0,
        };
        for line in WORDS.lines().filter(|l| !l.starts_with('#')) {
            let Some((word, digits)) = line.split_once('\t') else {
                continue;
            };
            if let (false, Some(frequency)) = (word.is_empty(), parse_frequency(digits)) {
                dictionary.add_word(word, frequency);
            }
        }
        // Loaded second: a curated entry raises the weight of a word already present.
        for line in CURATED.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            dictionary.add_word(line, CURATED_FREQUENCY);
        }
        dictionary
    }

    /// Process-wide instance with the default parameters.
    pub fn shared() -> Arc<Self> {
        static SHARED: OnceLock<Arc<VietnameseWordDictionary>> = OnceLock::new();
        SHARED.get_or_init(|| Arc::new(Self::new())).clone()
    }

    pub fn weight_of(&self, frequency: u32, syllables: usize) -> f64 {
        let s = syllables - 1;
        ((f64::from(frequency) + 3.0).ln() / 2f64.ln()).powf(self.param[2 * s])
            * (syllables as f64).powf(self.param[2 * s + 1])
    }

    pub fn trie(&self) -> &SyllableTrie {
        &self.trie
    }

    /// Accepted entries, duplicates included (part of the tokenizer name).
    pub fn word_count(&self) -> usize {
        self.word_count
    }

    pub fn compound_count(&self) -> usize {
        self.compound_count
    }

    fn add_word(&mut self, word: &str, frequency: u32) {
        // Spelled as the tokenizer spells it, or the entry would never match.
        let normalized = normalize(word);
        let syllables: Vec<&str> = normalized.split(' ').collect();
        if syllables.len() > MAX_SYLLABLES || syllables.iter().any(|s| s.is_empty()) {
            return;
        }
        let weight = self.weight_of(frequency, syllables.len());
        self.trie.insert(&syllables, weight);
        self.word_count += 1;
        if syllables.len() > 1 {
            self.compound_count += 1;
        }
    }
}

impl Default for VietnameseWordDictionary {
    fn default() -> Self {
        Self::new()
    }
}

/// ASCII digits only, saturating at Java's `Integer.MAX_VALUE`.
fn parse_frequency(digits: &str) -> Option<u32> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(
        digits
            .parse::<u32>()
            .map_or(i32::MAX as u32, |v| v.min(i32::MAX as u32)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequencies_and_weights() {
        assert_eq!(parse_frequency("12"), Some(12));
        assert_eq!(parse_frequency("99999999999"), Some(i32::MAX as u32));
        assert_eq!(
            (parse_frequency(""), parse_frequency("+1"), parse_frequency("1a")),
            (None, None, None)
        );
        let dictionary = VietnameseWordDictionary::shared();
        assert!((dictionary.weight_of(5, 1) - 3f64.powf(0.38)).abs() < 1e-12);
        assert!((dictionary.weight_of(5, 2) - 3f64.powf(0.14) * 2f64.powf(2.59)).abs() < 1e-12);
        assert!(dictionary.compound_count() > 0 && dictionary.word_count() > dictionary.compound_count());
        assert!(Arc::ptr_eq(&dictionary, &VietnameseWordDictionary::shared()));
    }
}
