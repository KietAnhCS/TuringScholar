//! Clauses of syllables → max-weight segmentation → stopwords → accent-folded form.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use unicode_normalization::UnicodeNormalization;

use super::max_weight_segmenter::segment;
use super::tokenizer::{Token, Tokenizer};
use super::word_dictionary::{UNKNOWN_SYLLABLE_WEIGHT, VietnameseWordDictionary};
use crate::text::{clauses, java_trim, strip_diacritics};

static STOPWORDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    include_str!("../../resources/vietnamese-stopwords.txt")
        .lines()
        .map(|line| java_trim(line).nfc().collect::<String>().to_lowercase())
        .filter(|word| !word.is_empty() && !word.starts_with('#'))
        .collect()
});

pub struct VietnameseTokenizer {
    dictionary: Arc<VietnameseWordDictionary>,
}

impl VietnameseTokenizer {
    pub fn new() -> Self {
        Self::with_dictionary(VietnameseWordDictionary::shared())
    }

    pub fn with_dictionary(dictionary: Arc<VietnameseWordDictionary>) -> Self {
        Self { dictionary }
    }

    pub fn dictionary(&self) -> &Arc<VietnameseWordDictionary> {
        &self.dictionary
    }
}

impl Default for VietnameseTokenizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Tokenizer for VietnameseTokenizer {
    fn tokenize(&self, text: &str) -> Vec<Token> {
        let mut tokens = Vec::new();
        for syllables in clauses(text) {
            for w in segment(self.dictionary.trie(), UNKNOWN_SYLLABLE_WEIGHT, &syllables).windows(2) {
                let parts = &syllables[w[0]..w[1]];
                // Only single syllables are ever stopwords.
                if parts.len() == 1 && STOPWORDS.contains(&parts[0]) {
                    continue;
                }
                let term = parts.join("_");
                let no_diacritic_term = strip_diacritics(&term);
                tokens.push(Token {
                    term,
                    no_diacritic_term,
                    position: tokens.len() as u32,
                });
            }
        }
        tokens
    }

    fn name(&self) -> String {
        format!(
            "VietnameseTokenizer(MaxWeightDP v2, maxSyllables=4, dict={} ({} tu ghep), stopwords={})",
            self.dictionary.word_count(),
            self.dictionary.compound_count(),
            STOPWORDS.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(text: &str) -> Vec<String> {
        VietnameseTokenizer::new()
            .tokenize(text)
            .into_iter()
            .map(|t| t.term)
            .collect()
    }

    #[test]
    fn blank_and_stopwords_give_nothing() {
        assert!(terms("").is_empty() && terms("   ").is_empty());
        assert!(terms("và của là các có được cho một").is_empty());
    }

    #[test]
    fn segmentation() {
        assert!(terms("trình duyệt web rất tốt").contains(&"trình_duyệt_web".to_owned()));
        let singles = terms("con mèo đang ngủ");
        assert!(
            singles.contains(&"mèo".to_owned()) && singles.contains(&"ngủ".to_owned()),
            "{singles:?}"
        );
        assert_eq!(terms("nhà hàng xóm"), ["nhà", "hàng_xóm"]);
        assert!(terms("của cải trong nhà").contains(&"của_cải".to_owned()));
    }

    #[test]
    fn folded_form_and_punctuation() {
        let tokens = VietnameseTokenizer::new().tokenize("máy tính");
        assert_eq!(tokens.len(), 1);
        assert_eq!(
            (tokens[0].term.as_str(), tokens[0].no_diacritic_term.as_str()),
            ("máy_tính", "may_tinh")
        );
        let words = terms("Xin chào, hôm nay trời đẹp quá!!!");
        assert!(
            words.contains(&"chào".to_owned()) && words.contains(&"đẹp".to_owned()),
            "{words:?}"
        );
        assert!(!words.iter().any(|w| w.contains([',', '!'])));
    }

    #[test]
    fn compounds_stop_at_punctuation() {
        assert_eq!(terms("nông lâm"), ["nông_lâm"]);
        assert_eq!(terms("nông, lâm"), ["nông", "lâm"]);
        assert_eq!(terms("nhà nông.\nLâm sản"), ["nhà_nông", "lâm_sản"]);
    }

    #[test]
    fn spelling_variants_are_one_term() {
        assert_eq!(terms("Uỷ ban, hoà bình"), terms("Ủy ban, hòa bình"));
        assert_eq!(terms("uỷ ban"), ["ủy_ban"]);
        assert_eq!(terms("giá 148,5 triệu"), ["giá", "148.5", "triệu"]);
    }

    #[test]
    fn positions_are_contiguous_after_stopword_removal() {
        let tokens = VietnameseTokenizer::new().tokenize("và mèo của chó");
        let positions: Vec<u32> = tokens.iter().map(|t| t.position).collect();
        assert_eq!(positions, (0..tokens.len() as u32).collect::<Vec<_>>());
    }

    #[test]
    fn nfd_input_and_stray_marks() {
        let nfd: String = "Máy tính giá rẻ".nfd().collect();
        assert_eq!(terms(&nfd), terms("Máy tính giá rẻ"));
        assert_eq!(terms("zq\u{0301}xk"), ["zq", "xk"]);
    }

    #[test]
    fn name_and_shared_dictionary() {
        let tokenizer = VietnameseTokenizer::new();
        assert!(
            tokenizer
                .name()
                .starts_with("VietnameseTokenizer(MaxWeightDP v2, maxSyllables=4, dict=")
        );
        assert!(Arc::ptr_eq(
            tokenizer.dictionary(),
            VietnameseTokenizer::new().dictionary()
        ));
    }
}
