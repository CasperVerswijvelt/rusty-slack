//! What a message box's spell check leaves alone.

use crate::autocomplete::emoji_char;
use crate::richtext::find_url;
use std::ops::Range;

/// The byte ranges of a box's `text` that get no spelling marks: `code` (inline code and the
/// lines of code blocks), web addresses, emoji typed as `:code:`, and a `:` or `#` word that
/// completes to a pill but was not picked. Picked mentions and emoji are pills, which Rune
/// skips.
pub fn spell_skip(text: &str, code: impl IntoIterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = code.into_iter().filter(|r| !r.is_empty()).collect();
    let mut from = 0;
    while let Some(at) = find_url(&text[from..]) {
        out.push(from + at.start..from + at.end);
        from += at.end;
    }
    out.extend(typed_names(text));
    out
}

/// The `:code:` runs, and the words that start as an emoji or channel trigger.
fn typed_names(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (at, sign) in text.match_indices([':', '#']) {
        if out.last().is_some_and(|r| at < r.end) {
            continue;
        }
        let before = text[..at].chars().next_back();
        let after = &text[at + 1..];
        let len = if sign == "#" {
            before
                .is_none_or(char::is_whitespace)
                .then(|| after.find(char::is_whitespace).unwrap_or(after.len()))
        } else {
            let name = after.find(|c| !emoji_char(c)).unwrap_or(after.len());
            if name == 0 {
                None
            } else if after[name..].starts_with(':') {
                Some(name + 1)
            } else {
                (!before.is_some_and(char::is_alphanumeric)).then_some(name)
            }
        };
        if let Some(len) = len {
            out.push(at..at + 1 + len);
        }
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

    fn skipped(text: &str) -> Vec<&str> {
        spell_skip(text, []).into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn typed_emoji_codes_and_unpicked_triggers_are_skipped() {
        let got = skipped("ok :shipit: hi:partyparrot: :+1::skin-tone-2: (:thumbsu");
        assert_eq!(
            got,
            [
                ":shipit:",
                ":partyparrot:",
                ":+1:",
                ":skin-tone-2:",
                ":thumbsu"
            ]
        );
        assert_eq!(skipped("see #genral-dev now"), ["#genral-dev"]);
    }

    #[test]
    fn colons_and_hashes_in_ordinary_text_stay_checked() {
        for text in [
            "note: speling",
            "note:speling",
            "speling : here",
            "c#speling",
        ] {
            assert!(skipped(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn plain_words_are_checked() {
        assert!(spell_skip("just wrnog words", []).is_empty());
    }
}
