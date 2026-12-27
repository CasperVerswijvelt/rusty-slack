use super::*;
use crate::Style;

fn text(t: &str) -> Inline {
    Inline::Text {
        text: t.into(),
        style: Style::default(),
    }
}

fn emoji(name: &str, skin_tone: Option<u8>) -> Inline {
    Inline::Emoji {
        name: name.into(),
        skin_tone,
        style: Style::default(),
    }
}

fn react(inlines: Vec<Inline>) -> Option<String> {
    let custom = CustomEmoji::from_pairs([
        (
            "shipit".to_string(),
            "https://emoji.example/s.png".to_string(),
        ),
        ("ship".to_string(), "alias:shipit".to_string()),
    ]);
    let doc = Doc {
        blocks: vec![DocBlock::Paragraph(inlines)],
    };
    plus_reaction(&doc, &custom)
}

#[test]
fn plus_and_one_emoji_is_a_reaction() {
    let typed = |t: &str| react(vec![text(t)]);
    assert_eq!(typed("+:tada:").as_deref(), Some("tada"));
    assert_eq!(typed("  +:tada:  ").as_deref(), Some("tada"));
    assert_eq!(
        typed("+:wave::skin-tone-3:").as_deref(),
        Some("wave::skin-tone-3")
    );
    assert!(typed("+:shipit:").is_some(), "custom");
    assert!(typed("+:ship:").is_some(), "custom alias");
    assert_eq!(typed("+\u{1f389}").as_deref(), Some("tada"), "glyph");
    assert_eq!(
        react(vec![text("+"), emoji("tada", None), text(" ")]).as_deref(),
        Some("tada"),
        "pill"
    );
    assert_eq!(
        react(vec![text(" + "), emoji("wave", Some(3))]).as_deref(),
        Some("wave::skin-tone-3")
    );
}

#[test]
fn anything_else_is_text() {
    for t in [
        "+:nope:",
        "+1",
        "+:tada: yes",
        "yes +:tada:",
        "+:tada::tada:",
        ":tada:",
        "+",
        "+:wave::skin-tone-9:",
    ] {
        assert_eq!(react(vec![text(t)]), None, "{t}");
    }
    assert_eq!(react(vec![text("+"), emoji("nope", None)]), None);
    assert_eq!(
        react(vec![text("+"), emoji("tada", None), emoji("tada", None)]),
        None
    );
    let code = Inline::Text {
        text: "+:tada:".into(),
        style: Style {
            code: true,
            ..Style::default()
        },
    };
    assert_eq!(react(vec![code]), None);
}

#[test]
fn long_paste_is_counted_in_characters() {
    assert!(!is_long_paste(&"é".repeat(LONG_PASTE_CHARS - 1)));
    assert!(is_long_paste(&"é".repeat(LONG_PASTE_CHARS)));
}

#[test]
fn the_pasted_part_is_found_only_unchanged() {
    // Over a selection of "XX" in "a XX b".
    let found = |after: &str, pasted: &str| inserted_range((2, 4), 6, after, pasted);
    assert_eq!(found("a hello b", "hello"), Some(2..7));
    assert_eq!(found("a x\ny b", "x\r\ny"), Some(2..5));
    // The box holds something else there: the selected words stayed, or the paste changed.
    assert_eq!(found("a XX b", "hello"), None);
    assert_eq!(find_part("ab cd ab", "ab", 6), Some(6..8));
    assert_eq!(find_part("ab cd ab", "ab", 1), Some(0..2));
    assert_eq!(find_part("aaaa", "aa", 1), Some(1..3));
    assert_eq!(find_part("a b", "ab", 0), None);
    assert_eq!(find_part("ab", "", 0), None);
}
