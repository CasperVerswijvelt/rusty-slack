//! What a message box's spell check leaves alone.

use crate::richtext::find_url;
use std::ops::Range;

/// The byte ranges of a box's `text` that get no spelling marks: `code` (inline code and the
/// lines of code blocks) and web addresses. Mentions and emoji are pills, which Rune skips.
pub fn spell_skip(text: &str, code: impl IntoIterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = code.into_iter().filter(|r| !r.is_empty()).collect();
    let mut from = 0;
    while let Some(at) = find_url(&text[from..]) {
        out.push(from + at.start..from + at.end);
        from += at.end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::spell_skip;

    #[test]
    fn code_and_addresses_are_skipped() {
        let text = "see https://a.example/wrnog and m8i here www.b.example/x";
        let code = text.find("m8i").unwrap()..text.find(" here").unwrap();
        let got: Vec<&str> = spell_skip(text, [code, 3..3])
            .into_iter()
            .map(|r| &text[r])
            .collect();
        assert_eq!(got[0], "m8i");
        assert_eq!(got[1], "https://a.example/wrnog");
    }

    #[test]
    fn plain_words_are_checked() {
        assert!(spell_skip("just wrnog words", []).is_empty());
    }
}
