
use super::query_syllables::{QuerySyllables, strip_punctuation};
use super::relevance_scorer::RankingError;
use crate::text::{is_java_blank, java_trim, split_java_whitespace};

pub const DEFAULT_WINDOW_SIZE: usize = 25;

pub struct SnippetBuilder {
    window: usize,
}

impl Default for SnippetBuilder {
    fn default() -> Self {
        Self {
            window: DEFAULT_WINDOW_SIZE,
        }
    }
}

impl SnippetBuilder {
    pub fn new(window: usize) -> Result<Self, RankingError> {
        if window == 0 {
            return Err(RankingError::InvalidParameter(
                "windowSize phai > 0, nhan duoc: 0".into(),
            ));
        }
        Ok(Self { window })
    }

    /// HTML-escaped window of the body with the most matches, matches wrapped in `<mark>`.
    pub fn build(&self, body: &str, syllables: &QuerySyllables) -> String {
        if is_java_blank(body) {
            return String::new();
        }
        let words: Vec<&str> = split_java_whitespace(java_trim(body)).collect();
        if words.is_empty() {
            return String::new();
        }
        let is_match: Vec<bool> = words
            .iter()
            .map(|word| syllables.matches(&strip_punctuation(word)))
            .collect();
        let window = self.window.min(words.len());
        let start = best_window(&is_match, window);

        let mut out = String::new();
        if start > 0 {
            out.push_str("... ");
        }
        for i in start..start + window {
            if i > start {
                out.push(' ');
            }
            if is_match[i] {
                out.push_str("<mark>");
                escape_html(words[i], &mut out);
                out.push_str("</mark>");
            } else {
                escape_html(words[i], &mut out);
            }
        }
        if start + window < words.len() {
            out.push_str(" ...");
        }
        out
    }
}

/// Start of the earliest window with the most matches.
fn best_window(is_match: &[bool], window: usize) -> usize {
    let mut current = is_match[..window].iter().filter(|&&m| m).count();
    let (mut best_start, mut best) = (0, current);
    for start in 1..=is_match.len() - window {
        current -= usize::from(is_match[start - 1]);
        current += usize::from(is_match[start + window - 1]);
        if current > best {
            best = current;
            best_start = start;
        }
    }
    best_start
}

fn escape_html(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
}
