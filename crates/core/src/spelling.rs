//! What a message box's spell check leaves alone, and which dictionaries it checks with.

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

/// Whether two language tags name one dictionary: case, and `-` against `_`, do not count.
fn same_tag(a: &str, b: &str) -> bool {
    let fold = |c: char| {
        if c == '_' {
            '-'
        } else {
            c.to_ascii_lowercase()
        }
    };
    a.chars().map(fold).eq(b.chars().map(fold))
}

/// The dictionaries the `saved` languages name among the `installed` ones, spelled as the system
/// does. Only exact ones: a saved tag that is gone does not stand for its base language. None
/// means Automatic.
pub fn spell_applied(saved: &[String], installed: &[String]) -> Vec<String> {
    installed
        .iter()
        .filter(|i| saved.iter().any(|s| same_tag(s, i)))
        .cloned()
        .collect()
}

/// The saved languages after the box of the installed `tag` is checked or unchecked.
pub fn spell_toggled(saved: &[String], tag: &str) -> Vec<String> {
    let mut next: Vec<String> = saved
        .iter()
        .filter(|s| !same_tag(s, tag))
        .cloned()
        .collect();
    if next.len() == saved.len() {
        next.push(tag.to_string());
    }
    next
}

/// The saved languages after Automatic is picked: the ones that are not installed stay.
pub fn spell_automatic(saved: &[String], installed: &[String]) -> Vec<String> {
    saved
        .iter()
        .filter(|s| !installed.iter().any(|i| same_tag(s, i)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{spell_applied, spell_automatic, spell_skip, spell_toggled};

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

    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn only_an_exact_installed_tag_applies() {
        let installed = tags(&["de_DE", "en_GB", "nl"]);
        let saved = tags(&["EN-gb", "de-AT", "nl-BE", "fr"]);
        assert_eq!(spell_applied(&saved, &installed), ["en_GB"]);
        assert!(spell_applied(&[], &installed).is_empty());
    }

    #[test]
    fn checking_and_unchecking_keep_the_tags_that_are_not_installed() {
        let installed = tags(&["en_US", "nl_NL"]);
        let saved = spell_toggled(&tags(&["fr-FR"]), "nl_NL");
        assert_eq!(saved, ["fr-FR", "nl_NL"]);
        let saved = spell_toggled(&tags(&["fr-FR", "nl-nl"]), "nl_NL");
        assert_eq!(saved, ["fr-FR"], "unchecked: back to Automatic");
        let saved = spell_automatic(&tags(&["fr-FR", "en_US", "NL-NL"]), &installed);
        assert_eq!(saved, ["fr-FR"]);
    }
}
