//! The word a right-click selects.

use std::ops::Range;

/// The byte range of the word of `text` at byte `at`; empty when there is no word there.
pub fn word_at(text: &str, at: usize) -> Range<usize> {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let part = |c: char| c.is_alphanumeric() || c == '_';
    // An apostrophe joins the two halves of a word, but does not start or end one.
    let joins = |c: char| part(c) || c == '\'' || c == '\u{2019}';
    let back = text[..at].chars().rev().take_while(|c| joins(*c));
    let start = at - back.map(char::len_utf8).sum::<usize>();
    let forward = text[at..].chars().take_while(|c| joins(*c));
    let end = at + forward.map(char::len_utf8).sum::<usize>();
    let word = &text[start..end];
    let start = start + word.len() - word.trim_start_matches(|c| !part(c)).len();
    start..start + word.trim_matches(|c| !part(c)).len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, at: usize) -> &str {
        &text[word_at(text, at)]
    }

    #[test]
    fn the_word_under_or_just_before_the_point() {
        let text = "Héllo, don't stop_now 'ok'";
        assert_eq!(word(text, 0), "Héllo");
        // Inside a character.
        assert_eq!(word(text, 2), "Héllo");
        // Just after a word.
        assert_eq!(word(text, 6), "Héllo");
        assert_eq!(word(text, 8), "don't");
        assert_eq!(word(text, 15), "stop_now");
        assert_eq!(word(text, 24), "ok");
        assert_eq!(word(text, text.len()), "ok");
        assert_eq!(word(" , ", 1), "");
        assert_eq!(word("", 9), "");
    }
}
