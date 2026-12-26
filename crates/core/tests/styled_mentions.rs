//! Bold, italic and strike on mentions and emoji: through blocks, mrkdwn, drafts and rows.

use serde_json::{Value, json};
use slack_api::RichTextBlock;
use slack_core::{CustomEmoji, Doc, NameLookup, Span, TextStyle, parse_mrkdwn};

/// Each mention and emoji element with its mrkdwn.
fn elements() -> [(Value, &'static str); 5] {
    [
        (json!({"type": "user", "user_id": "U1"}), "<@U1>"),
        (json!({"type": "channel", "channel_id": "C1"}), "<#C1>"),
        (
            json!({"type": "usergroup", "usergroup_id": "S1"}),
            "<!subteam^S1>",
        ),
        (json!({"type": "broadcast", "range": "here"}), "<!here>"),
        (
            json!({"type": "emoji", "name": "wave", "unicode": "1f44b"}),
            ":wave:",
        ),
    ]
}

/// Each style with its mrkdwn marker; underline has none, so mrkdwn and drafts drop it.
const STYLES: [(&str, Option<char>); 4] = [
    ("bold", Some('*')),
    ("italic", Some('_')),
    ("strike", Some('~')),
    ("underline", None),
];

fn message(element: &Value) -> Value {
    json!([{"type": "rich_text", "elements": [
        {"type": "rich_text_section", "elements": [{"type": "text", "text": "a "}, element]}
    ]}])
}

fn doc(blocks: &Value) -> Doc {
    let blocks: Vec<RichTextBlock> = serde_json::from_value(blocks.clone()).unwrap();
    Doc::from_blocks(&blocks)
}

fn sent(d: &Doc) -> Value {
    serde_json::to_value(d.to_blocks(&CustomEmoji::default())).unwrap()
}

#[test]
fn styled_mentions_and_emoji_keep_their_style_in_every_form() {
    for (element, token) in elements() {
        for (style, mark) in STYLES {
            let mut styled = element.clone();
            styled["style"] = json!({ style: true });
            let blocks = message(&styled);
            let d = doc(&blocks);
            assert_eq!(sent(&d), blocks, "blocks {style}");
            if let Some(mark) = mark {
                assert_eq!(Doc::from_draft(&d.to_draft()), d, "draft {style}");
                let mrkdwn = format!("a {mark}{token}{mark}");
                assert_eq!(d.to_mrkdwn(), mrkdwn, "mrkdwn {style}");
                assert_eq!(sent(&Doc::from_mrkdwn(&mrkdwn)), blocks, "read {style}");
            } else {
                assert_eq!(d.to_mrkdwn(), format!("a {token}"), "mrkdwn {style}");
            }
        }
        let plain = message(&element);
        assert_eq!(sent(&doc(&plain)), plain);
        assert_eq!(doc(&plain).to_mrkdwn(), format!("a {token}"));
    }
}

/// Slack takes no `code` on a mention or an emoji.
#[test]
fn code_is_never_sent_on_a_mention_or_emoji() {
    for (element, token) in elements() {
        let mut coded = element.clone();
        coded["style"] = json!({"code": true});
        let d = doc(&message(&coded));
        assert_eq!(sent(&d), message(&element));
        assert_eq!(d.to_mrkdwn(), format!("a {token}"));
    }
}

struct NoNames;

impl NameLookup for NoNames {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
}

/// What a message row draws.
#[test]
fn a_styled_mention_is_a_styled_span() {
    for (text, bold, italic, strike) in [
        ("*<@U1> <#C1> <!here>*", true, false, false),
        ("_<@U1> <#C1> <!here>_", false, true, false),
        ("~<@U1> <#C1> <!here>~", false, false, true),
        ("<@U1> <#C1> <!here>", false, false, false),
    ] {
        let want = TextStyle {
            bold,
            italic,
            strike,
            code: false,
            underline: false,
        };
        let styles: Vec<TextStyle> = parse_mrkdwn(text, &NoNames)
            .into_iter()
            .filter_map(|s| match s {
                Span::UserMention { style, .. }
                | Span::ChannelMention { style, .. }
                | Span::Broadcast { style, .. } => Some(style),
                _ => None,
            })
            .collect();
        assert_eq!(styles, [want; 3], "{text}");
    }
}

#[test]
fn a_styled_link_is_a_styled_span() {
    for (text, bold, italic, strike) in [
        ("*<https://x.test|site>*", true, false, false),
        ("_<https://x.test|site>_", false, true, false),
        ("~<https://x.test|site>~", false, false, true),
        ("<https://x.test|site>", false, false, false),
    ] {
        let want = Span::Link {
            url: "https://x.test".into(),
            text: "site".into(),
            style: TextStyle {
                bold,
                italic,
                strike,
                code: false,
                underline: false,
            },
        };
        assert_eq!(parse_mrkdwn(text, &NoNames), [want], "{text}");
    }
}
