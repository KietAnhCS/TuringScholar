
//! Speed and output of the max-weight segmenter against the old greedy longest matching,
//! both using the same dictionary.

use std::collections::HashSet;
use std::hint::black_box;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::runner::data_path;
use crate::index::max_weight_segmenter::segment;
use crate::index::word_dictionary::{
    MAX_SYLLABLES, UNKNOWN_SYLLABLE_WEIGHT, VietnameseWordDictionary,
};

const WORDS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/resources/vietnamese-words.txt"
));

fn word_set() -> HashSet<&'static str> {
    WORDS
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('\t'))
        .map(|(word, _)| word)
        .filter(|word| !word.is_empty())
        .collect()
}

/// The old algorithm, allocations included: they are part of what is measured.
/// Returns boundaries `[0, .., n]`.
fn segment_greedy(syllables: &[String], words: &HashSet<&str>) -> Vec<usize> {
    let mut boundaries = vec![0];
    let mut i = 0;
    while i < syllables.len() {
        let longest = MAX_SYLLABLES.min(syllables.len() - i);
        let matched = (2..=longest)
            .rev()
            .find(|&len| words.contains(syllables[i..i + len].join(" ").as_str()))
            .unwrap_or(1);
        i += matched;
        boundaries.push(i);
    }
    boundaries
}

fn render(syllables: &[String], boundaries: &[usize], from: usize, to: usize) -> String {
    boundaries
        .windows(2)
        .filter(|w| w[0] >= from && w[0] < to)
        .map(|w| format!("[{}]", syllables[w[0]..w[1].min(syllables.len())].join("_")))
        .collect()
}

/// A short window around the first boundary that differs.
fn first_difference(syllables: &[String], dp: &[usize], greedy: &[usize]) -> Option<String> {
    let i = dp.iter().zip(greedy).take_while(|(a, b)| a == b).count();
    if i == 0 || i >= dp.len() || i >= greedy.len() {
        return None;
    }
    let from = dp[i - 1];
    let to = syllables.len().min(from + 6);
    Some(format!(
        "{:<42} -> {}",
        render(syllables, greedy, from, to),
        render(syllables, dp, from, to)
    ))
}

fn report(label: &str, elapsed: Duration, syllables: usize) {
    println!(
        "  {label:<30} {:8.1} ms   {:>15.0} am tiet/giay",
        elapsed.as_secs_f64() * 1000.0,
        syllables as f64 / elapsed.as_secs_f64()
    );
}

/// Program body; `args` are the positional arguments without the program name.
pub fn run(args: &[String]) -> crate::Result<()> {
    let corpus_path = args
        .first()
        .map_or_else(|| data_path("data/crawled-documents.json"), PathBuf::from);
    let limit: usize = match args.get(1) {
        Some(v) => v
            .parse()
            .map_err(|_| crate::Error::InvalidArgument(format!("invalid limit: {v:?}")))?,
        None => 2000,
    };

    println!("Nap corpus: {}", corpus_path.display());
    let all = crate::storage::load_documents(&corpus_path)?;
    let docs = &all[..limit.min(all.len())];
    println!("Dung {} / {} tai lieu\n", docs.len(), all.len());

    let start = Instant::now();
    let dictionary = VietnameseWordDictionary::shared();
    let load = start.elapsed();
    let trie = dictionary.trie();
    println!("--- Tu dien ---");
    println!(
        "  so tu           : {} ({} tu ghep)",
        dictionary.word_count(),
        dictionary.compound_count()
    );
    println!("  am tiet phan biet: {}", trie.syllable_count());
    println!(
        "  nut trie / canh : {} / {}",
        trie.node_count(),
        trie.edge_count()
    );
    println!(
        "  bo nho mang phang: {} KB",
        trie.approximate_bytes() / 1024
    );
    println!(
        "  thoi gian nap   : {} ms (mot lan cho ca tien trinh)\n",
        load.as_millis()
    );

    // Normalise once, so only word segmentation is timed.
    let corpus: Vec<Vec<String>> = docs
        .iter()
        .map(|d| {
            crate::text::syllables(&format!(
                "{} {}",
                d.title,
                d.body_text.as_deref().unwrap_or("")
            ))
        })
        .filter(|s| !s.is_empty())
        .collect();
    let total: usize = corpus.iter().map(Vec::len).sum();
    println!("Tong so am tiet: {total}\n");

    let words = word_set();
    let dp = |s: &[String]| segment(trie, UNKNOWN_SYLLABLE_WEIGHT, s);
    for _ in 0..3 {
        for syllables in &corpus {
            black_box(dp(syllables));
            black_box(segment_greedy(syllables, &words));
        }
    }

    let start = Instant::now();
    for syllables in &corpus {
        black_box(segment_greedy(syllables, &words));
    }
    let greedy_time = start.elapsed();
    let start = Instant::now();
    for syllables in &corpus {
        black_box(dp(syllables));
    }
    let dp_time = start.elapsed();

    println!("--- Toc do ghep tu (da tru phan chuan hoa) ---");
    report("Longest Matching (HashSet)", greedy_time, total);
    report("Quy hoach dong (SyllableTrie)", dp_time, total);
    println!(
        "  => nhanh gap {:.2} lan\n",
        greedy_time.as_secs_f64() / dp_time.as_secs_f64()
    );

    let (mut differing_docs, mut differing_boundaries) = (0usize, 0usize);
    let (mut tokens_dp, mut tokens_greedy) = (0usize, 0usize);
    let mut examples = Vec::new();
    for syllables in &corpus {
        let a = dp(syllables);
        let b = segment_greedy(syllables, &words);
        tokens_dp += a.len() - 1;
        tokens_greedy += b.len() - 1;
        if a != b {
            differing_docs += 1;
            let in_a: HashSet<usize> = a.iter().copied().collect();
            differing_boundaries += b.iter().filter(|&v| !in_a.contains(v)).count();
            if examples.len() < 5 {
                examples.extend(first_difference(syllables, &a, &b));
            }
        }
    }

    println!("--- Khac biet ve ket qua tach ---");
    println!(
        "  tai lieu tach khac nhau : {differing_docs} / {}  ({:.1}%)",
        corpus.len(),
        100.0 * differing_docs as f64 / corpus.len().max(1) as f64
    );
    println!("  moc gioi han khac nhau  : {differing_boundaries}");
    println!("  tong token — QHD / tham lam: {tokens_dp} / {tokens_greedy}");
    if !examples.is_empty() {
        println!("\n  Vi du (tham lam  ->  quy hoach dong):");
        for example in examples {
            println!("    {example}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greedy_takes_the_longest_match() {
        let words = HashSet::from(["a b", "a b c", "c d"]);
        let s: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        assert_eq!(segment_greedy(&s, &words), [0, 3, 4]);
        assert_eq!(segment_greedy(&[], &words), [0]);
        assert_eq!(render(&s, &[0, 3, 4], 0, 4), "[a_b_c][d]");
        assert_eq!(
            first_difference(&s, &[0, 2, 4], &[0, 3, 4])
                .unwrap()
                .split(" -> ")
                .count(),
            2
        );
        assert!(word_set().len() > 100);
    }
}
