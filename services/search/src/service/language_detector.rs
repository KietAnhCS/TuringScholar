
use crate::text::{java_trim, strip_diacritics, utf16_len};

/// Shorter texts are too short to judge.
const MIN_LENGTH_TO_JUDGE: usize = 15;

/// Blank: false. Under 15 chars: true. Otherwise true iff the text has diacritics.
pub fn looks_vietnamese(text: &str) -> bool {
    let t = java_trim(text);
    !t.is_empty() && (utf16_len(t) < MIN_LENGTH_TO_JUDGE || strip_diacritics(t) != t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judges_by_diacritics() {
        assert!(!looks_vietnamese("") && !looks_vietnamese("   "));
        assert!(looks_vietnamese("Video"));
        assert!(looks_vietnamese("Tin bóng đá mới nhất hôm nay"));
        assert!(!looks_vietnamese("The city that helped Vietnam"));
    }
}
