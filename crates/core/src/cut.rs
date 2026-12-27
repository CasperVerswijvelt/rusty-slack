//! Cutting text for a preview, never inside a character as drawn (a flag, an emoji with a skin
//! tone, a letter with its marks).

use unicode_segmentation::GraphemeCursor;

/// The start of `text`, at most `max` characters.
pub(crate) fn cut(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((at, _)) => &text[..whole(text, at)],
        None => text,
    }
}

/// `at`, else the start of the drawn character it is inside. One that alone is longer than the
/// text before `at` is cut.
pub(crate) fn whole(text: &str, at: usize) -> usize {
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    if cursor.is_boundary(text, 0) != Ok(false) {
        return at;
    }
    match cursor.prev_boundary(text, 0) {
        Ok(Some(start)) if start > 0 => start,
        _ => at,
    }
}

#[cfg(test)]
mod tests {
    use super::cut;

    #[test]
    fn a_cut_keeps_drawn_characters_whole() {
        for (text, max, want) in [
            ("abc", 5, "abc"),
            ("abcdef", 3, "abc"),
            ("ab\u{1f44d}\u{1f3fd}c", 3, "ab"),
            ("ab\u{1f44d}\u{1f3fd}c", 4, "ab\u{1f44d}\u{1f3fd}"),
            (
                "a\u{1f1e7}\u{1f1ea}\u{1f1f3}\u{1f1f1}",
                4,
                "a\u{1f1e7}\u{1f1ea}",
            ),
            ("ae\u{301}x", 2, "a"),
            // Right to left text is cut at its end, in the order it is written.
            (
                "\u{5e9}\u{5c1}\u{5dc}\u{5d5}\u{5dd}",
                3,
                "\u{5e9}\u{5c1}\u{5dc}",
            ),
            ("e\u{301}\u{301}\u{301}", 2, "e\u{301}"),
        ] {
            assert_eq!(cut(text, max), want, "{text:?} at {max}");
        }
    }
}
