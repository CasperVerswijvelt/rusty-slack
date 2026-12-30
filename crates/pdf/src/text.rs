//! A page's text made fit to be read out. The child cleans it, and the app again, as it does not
//! trust the child.

use crate::PageText;

/// The most characters kept of a page.
const MAX_CHARS: usize = 4000;
/// The most bytes they take, and so the most the child may send.
pub const MAX_BYTES: usize = MAX_CHARS * 4;

/// Drops control and bidi characters, folds a run of blank space into one space, or one newline
/// when it holds any, and cuts at [`MAX_CHARS`]. `cut`: `raw` is itself only a part.
pub fn clean(raw: &str, mut cut: bool) -> PageText {
    let mut text = String::new();
    let mut length = 0;
    let mut blank = None;
    for c in raw.chars() {
        if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            blank = Some('\n');
        } else if c.is_whitespace() {
            blank = blank.or(Some(' '));
        } else if !c.is_control() && !is_bidi(c) {
            let before = blank.take().filter(|_| length > 0);
            length += 1 + usize::from(before.is_some());
            if length > MAX_CHARS {
                cut = true;
                break;
            }
            text.extend(before);
            text.push(c);
        }
    }
    PageText {
        text: text.into(),
        cut,
    }
}

/// Unicode's `Bidi_Control`: they reorder what is around them.
fn is_bidi(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_and_bidi_characters_go_blank_space_folds_and_length_is_cut() {
        let dirty = " \t One\u{0}\u{202e} \t  two\u{2066} \r\n \n three\u{9b}\u{200f}  ";
        let cleaned = clean(dirty, false);
        assert_eq!((&*cleaned.text, cleaned.cut), ("One two\nthree", false));
        assert!(clean("a part", true).cut);
        let full = "\u{1f600}".repeat(MAX_CHARS);
        let cleaned = clean(&format!("{full} \n "), false);
        assert_eq!((&*cleaned.text, cleaned.cut), (&*full, false));
        assert_eq!(cleaned.text.len(), MAX_BYTES);
        let cleaned = clean(&format!("{full}x"), false);
        assert_eq!((&*cleaned.text, cleaned.cut), (&*full, true));
    }
}
