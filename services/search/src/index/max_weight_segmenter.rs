//! Maximum-weight segmentation of a syllable sequence by dynamic programming.

use super::word_dictionary::MAX_SYLLABLES;
use crate::datastructure::SyllableTrie;

/// Boundaries `[0, .., n]`; empty input gives `[0]`.
pub fn segment<S: AsRef<str>>(trie: &SyllableTrie, unknown_weight: f64, syllables: &[S]) -> Vec<usize> {
    let n = syllables.len();
    let mut best = vec![f64::NEG_INFINITY; n + 1];
    let mut trace = vec![0usize; n + 1];
    best[0] = 0.0;
    // Only a strictly greater score replaces a path; this fixes tie-breaking.
    let mut relax = |best: &mut [f64], to: usize, score: f64, from: usize| {
        if score > best[to] {
            best[to] = score;
            trace[to] = from;
        }
    };
    for i in 0..n {
        let base = best[i];
        relax(&mut best, i + 1, base + unknown_weight, i);
        let mut node = trie.root();
        for j in i..n.min(i + MAX_SYLLABLES) {
            let Some(next) = trie.id_of(syllables[j].as_ref()).and_then(|id| trie.child(node, id)) else {
                break;
            };
            node = next;
            if trie.is_word(node) {
                relax(&mut best, j + 1, base + trie.weight_at(node), i);
            }
        }
    }
    let mut boundaries = vec![n];
    let mut end = n;
    while end > 0 {
        end = trace[end];
        boundaries.push(end);
    }
    boundaries.reverse();
    boundaries
}

#[cfg(test)]
mod tests {
    use super::super::word_dictionary::{UNKNOWN_SYLLABLE_WEIGHT, VietnameseWordDictionary};
    use super::*;

    fn trie(words: &[(&str, f64)]) -> SyllableTrie {
        let mut trie = SyllableTrie::new();
        for (word, weight) in words {
            trie.insert(&word.split(' ').collect::<Vec<_>>(), *weight);
        }
        trie
    }

    fn words(trie: &SyllableTrie, text: &str) -> Vec<String> {
        let syllables: Vec<&str> = text.split_whitespace().collect();
        segment(trie, UNKNOWN_SYLLABLE_WEIGHT, &syllables)
            .windows(2)
            .map(|w| syllables[w[0]..w[1]].join("_"))
            .collect()
    }

    #[test]
    fn empty_and_unknown() {
        let t = trie(&[]);
        assert_eq!(segment::<&str>(&t, 0.5, &[]), [0]);
        assert_eq!(words(&t, "a b c"), ["a", "b", "c"]);
    }

    #[test]
    fn global_score_beats_greedy_matching() {
        let t = trie(&[("nhà hàng", 9.59), ("hàng xóm", 9.44), ("nhà", 3.69), ("xóm", 3.46)]);
        assert_eq!(words(&t, "nhà hàng xóm"), ["nhà", "hàng_xóm"]);
    }

    #[test]
    fn long_words_and_the_syllable_limit() {
        let t = trie(&[
            ("a b c d", 40.0),
            ("a b", 9.0),
            ("c d", 9.0),
            ("một hai ba bốn năm", 1000.0),
        ]);
        assert_eq!(words(&t, "a b c d"), ["a_b_c_d"]);
        assert!(words(&t, "một hai ba bốn năm").len() > 1);
    }

    #[test]
    fn unknown_in_the_middle_and_full_cover() {
        let t = trie(&[("máy tính", 9.5), ("giá rẻ", 9.0), ("xách tay", 9.2)]);
        assert_eq!(words(&t, "máy tính zzz giá rẻ"), ["máy_tính", "zzz", "giá_rẻ"]);
        let syllables: Vec<&str> = "tôi mua máy tính xách tay mới".split(' ').collect();
        let boundaries = segment(&t, 0.5, &syllables);
        assert_eq!((boundaries[0], *boundaries.last().unwrap()), (0, syllables.len()));
        assert!(boundaries.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn real_dictionary() {
        let dictionary = VietnameseWordDictionary::shared();
        assert_eq!(words(dictionary.trie(), "nhà hàng xóm"), ["nhà", "hàng_xóm"]);
    }
}
