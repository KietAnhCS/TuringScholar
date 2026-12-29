//! Java `ranking.SearchText` plus the few Java string semantics shared by several areas.

use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// General categories, NOT `char::is_alphanumeric`.
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]+").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]+(?:[.,][0-9]+)*").unwrap());
static WORD_CHAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L}\p{N}]$").unwrap());

/// True for general category L* or N*.
pub fn is_word_char(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    WORD_CHAR.is_match(c.encode_utf8(&mut [0; 4]))
}

/// One word as it is indexed, and whether the segmenter may join it to the word before.
struct Word {
    text: String,
    joins: bool,
}

/// Lowercase NFC words. Digits joined by `.` or `,` stay one number, written with `.`, and keep
/// their percent sign: "148,5%" is "148.5%". Dates such as "25.12.2026" are split.
fn words(text: &str) -> Vec<Word> {
    let lower = text.nfc().collect::<String>().to_lowercase();
    let mut out: Vec<Word> = Vec::new();
    let mut end = 0;
    let mut push = |text: String, gap: &str| {
        let joins = matches!(gap, "-" | "_") || (!gap.contains('\n') && gap.chars().all(char::is_whitespace));
        out.push(Word { text, joins });
    };
    while let Some(run) = WORD.find_at(&lower, end) {
        let gap = &lower[end..run.start()];
        let digits = NUMBER.find(&lower[run.start()..]).map_or("", |m| m.as_str());
        let groups: Vec<&str> = digits.split(['.', ',']).collect();
        let after = &lower[run.start() + digits.len()..];
        let percent = ["%", " %"].into_iter().find(|sign| after.starts_with(sign));
        if groups.len() == 1 && (percent.is_none() || digits.is_empty()) {
            push(unify_tone(run.as_str()), gap);
            end = run.end();
            continue;
        }
        end = run.start() + digits.len();
        let thousands = || groups[0].len() <= 3 && groups[1..groups.len() - 1].iter().all(|g| g.len() == 3);
        if groups.len() <= 2 || thousands() {
            end += percent.map_or(0, str::len);
            push(groups.join(".") + if percent.is_some() { "%" } else { "" }, gap);
        } else {
            for (i, group) in groups.into_iter().enumerate() {
                push(group.to_owned(), if i == 0 { gap } else { "." });
            }
        }
    }
    out
}

/// The parts of a number under which it is also found: "148.5%" gives "148.5", "148" and "5".
pub fn number_parts(word: &str) -> Vec<&str> {
    if !word.starts_with(|c: char| c.is_ascii_digit()) {
        return Vec::new();
    }
    let number = word.trim_end_matches('%');
    let mut parts: Vec<&str> = number.split('.').chain([number]).filter(|&part| part != word).collect();
    parts.sort_unstable();
    parts.dedup();
    parts
}

/// The old tone placement (hoà, khoẻ, thuỷ) becomes the more common one (hòa, khỏe, thủy).
/// `word` is lowercase.
pub fn unify_tone(word: &str) -> String {
    const MOVED: [(&str, &str); 15] = [
        ("oà", "òa"), ("oá", "óa"), ("oả", "ỏa"), ("oã", "õa"), ("oạ", "ọa"),
        ("oè", "òe"), ("oé", "óe"), ("oẻ", "ỏe"), ("oẽ", "õe"), ("oẹ", "ọe"),
        ("uỳ", "ùy"), ("uý", "úy"), ("uỷ", "ủy"), ("uỹ", "ũy"), ("uỵ", "ụy"),
    ];
    if matches!(word.chars().rev().nth(1), Some('o' | 'u')) {
        for (old, new) in MOVED {
            // In "quý" the u belongs to the consonant.
            if let Some(stem) = word.strip_suffix(old).filter(|stem| !stem.ends_with('q')) {
                return format!("{stem}{new}");
            }
        }
    }
    word.to_owned()
}

/// `unify_tone` on each word of lowercase text, spaces kept.
pub fn unify_tones(lower: &str) -> String {
    let nfc: String = lower.nfc().collect();
    nfc.split(' ').map(unify_tone).collect::<Vec<_>>().join(" ")
}

/// The words of `text` joined by single spaces.
pub fn normalize(text: &str) -> String {
    syllables(text).join(" ")
}

/// Every word, in order. Applying it to its own output changes nothing.
pub fn syllables(text: &str) -> Vec<String> {
    words(text).into_iter().map(|word| word.text).collect()
}

/// `syllables`, cut wherever punctuation or a line break ends a possible compound word.
pub fn clauses(text: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    for word in words(text) {
        match out.last_mut() {
            Some(clause) if word.joins => clause.push(word.text),
            _ => out.push(vec![word.text]),
        }
    }
    out
}

/// `đ→d`, NFD, drop all marks. Case is kept and the result is not recomposed.
pub fn strip_diacritics(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'đ' => 'd',
            'Đ' => 'D',
            other => other,
        })
        .nfd()
        .filter(|&c| !is_combining_mark(c))
        .collect()
}

pub fn fold(s: &str) -> String {
    strip_diacritics(s)
}

/// Percent-decodes a URL (`+` stays `+`). Any malformed escape returns the input unchanged.
pub fn url_text(url: &str) -> String {
    let b = url.as_bytes();
    let well_formed = b.iter().enumerate().all(|(i, &c)| {
        c != b'%' || (i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit())
    });
    if !well_formed {
        return url.to_owned();
    }
    percent_encoding::percent_decode_str(url).decode_utf8_lossy().into_owned()
}

pub fn contains_phrase(text: &str, phrase: &str) -> bool {
    !phrase.is_empty() && format!(" {text} ").contains(&format!(" {phrase} "))
}

/// Java regex `\s` (ASCII only).
pub fn is_java_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r')
}

/// Non-empty pieces split on Java `\s+`.
pub fn split_java_whitespace(s: &str) -> impl Iterator<Item = &str> {
    s.split(is_java_space).filter(|p| !p.is_empty())
}

/// Java `String.trim()`: strips chars `<= U+0020`.
pub fn java_trim(s: &str) -> &str {
    s.trim_matches(|c| c <= ' ')
}

/// Java `Character.isWhitespace` applied to the whole string (`isBlank`).
pub fn is_java_blank(s: &str) -> bool {
    s.chars().all(|c| match c {
        '\u{00A0}' | '\u{2007}' | '\u{202F}' | '\u{0085}' => false,
        '\x1C'..='\x1F' => true,
        other => other.is_whitespace(),
    })
}

/// Java `String.length()`.
pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_and_fold() {
        assert_eq!(normalize("  Máy_TÍNH,  giá-rẻ! "), "máy tính giá rẻ");
        assert_eq!(syllables("..."), Vec::<String>::new());
        assert_eq!(normalize("ma\u{0301}y"), "máy");
        // A mark that NFC cannot compose is a separator, as in Java.
        assert_eq!(syllables("b\u{0301}c"), ["b", "c"]);
        assert_eq!(strip_diacritics("Đường Y tế"), "Duong Y te");
        assert!(is_word_char('ệ') && is_word_char('½') && !is_word_char('_') && !is_word_char('\u{0301}'));
    }

    #[test]
    fn numbers_stay_whole() {
        assert_eq!(syllables("Giá 148,5 triệu"), ["giá", "148.5", "triệu"]);
        assert_eq!(syllables("tăng 1.5%, 8 % và 20%"), ["tăng", "1.5%", "8%", "và", "20%"]);
        assert_eq!(syllables("1.234.567,8 đồng; 2,5tr"), ["1.234.567.8", "đồng", "2.5", "tr"]);
        assert_eq!(syllables("ngày 25.12.2026, 5G, 1/2, 7."), ["ngày", "25", "12", "2026", "5g", "1", "2", "7"]);
        for text in ["148,5 %", "1.234.567,8", "25.12.2026", "quý 3,4 hoà-bình"] {
            assert_eq!(normalize(&normalize(text)), normalize(text));
        }
        assert_eq!(number_parts("148.5%"), ["148", "148.5", "5"]);
        assert_eq!(number_parts("20%"), ["20"]);
        assert!(number_parts("20").is_empty() && number_parts("5g").is_empty() && number_parts("giá").is_empty());
    }

    #[test]
    fn one_tone_placement() {
        assert_eq!(normalize("Hoà bình, UỶ BAN, khoẻ, Thuý"), "hòa bình ủy ban khỏe thúy");
        assert_eq!(normalize("quý hoàn toán loại hòa"), "quý hoàn toán loại hòa");
    }

    #[test]
    fn clauses_end_at_punctuation() {
        assert_eq!(clauses("các tỉnh, thành phố. Dân"), [vec!["các", "tỉnh"], vec!["thành", "phố"], vec!["dân"]]);
        assert_eq!(clauses("Hà-Nội  máy_tính\nmới"), [vec!["hà", "nội", "máy", "tính"], vec!["mới"]]);
        assert_eq!(clauses("Hà Nội - Huế").len(), 2);
        assert!(clauses(" ... ").is_empty());
    }

    #[test]
    fn url_text_and_phrases() {
        assert_eq!(url_text("http://a/c%C3%B4ng+ngh%E1%BB%87"), "http://a/công+nghệ");
        assert_eq!(url_text("http://a/%zz%41"), "http://a/%zz%41");
        assert_eq!(url_text("http://a/%4"), "http://a/%4");
        assert!(contains_phrase("a b c", "b c") && !contains_phrase("ab c", "b c") && !contains_phrase("a", ""));
        assert!(is_java_blank(" \n") && !is_java_blank("\u{a0}"));
    }
}
