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
