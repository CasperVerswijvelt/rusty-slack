use super::*;

#[test]
fn mrkdwn_bold_italic_strike() {
    assert_eq!(
        p("a *b* _c_ ~d~ *_e_*"),
        vec![
            t("a "),
            styled("b", true, false, false, false),
            t(" "),
            styled("c", false, true, false, false),
            t(" "),
            styled("d", false, false, true, false),
            t(" "),
            styled("e", true, true, false, false),
        ]
    );
    assert_eq!(
        p("snake_case_name 2 * 3 * 4"),
        vec![t("snake_case_name 2 * 3 * 4")]
    );
    assert_eq!(p("*open"), vec![t("*open")]);
}

#[test]
fn mrkdwn_code_spans_and_blocks_are_not_formatted_inside() {
    assert_eq!(
        p("x `*a* _b_` y"),
        vec![
            t("x "),
            styled("*a* _b_", false, false, false, true),
            t(" y")
        ]
    );
    assert_eq!(
        p("```\n*a* <@U1>\n```after"),
        vec![Span::CodeBlock("*a* <@U1>\n".into()), t("after")]
    );
}

#[test]
fn mrkdwn_links_with_and_without_label() {
    assert_eq!(
        p("see <https://a.b/c?d=1&amp;e=2> and <https://x.y|the site>."),
        vec![
            t("see "),
            Span::Link {
                url: "https://a.b/c?d=1&e=2".into(),
                text: "https://a.b/c?d=1&e=2".into(),
                style: Default::default()
            },
            t(" and "),
            Span::Link {
                url: "https://x.y".into(),
                text: "the site".into(),
                style: Default::default()
            },
            t("."),
        ]
    );
}

#[test]
fn mrkdwn_mentions_resolve_names() {
    assert_eq!(
        p("<@U1> <@U9> <#C1|old> <#C2|label> <#C3> <!here> <!channel>"),
        vec![
            Span::UserMention {
                id: "U1".into(),
                name: "ann".into(),
                is_self: false,
                style: Default::default()
            },
            t(" "),
            Span::UserMention {
                id: "U9".into(),
                name: "Unknown user".into(),
                is_self: false,
                style: Default::default()
            },
            t(" "),
            Span::ChannelMention {
                id: "C1".into(),
                name: "general".into(),
                style: Default::default()
            },
            t(" "),
            Span::ChannelMention {
                id: "C2".into(),
                name: "label".into(),
                style: Default::default()
            },
            t(" "),
            Span::ChannelMention {
                id: "C3".into(),
                name: "unknown channel".into(),
                style: Default::default()
            },
            t(" "),
            Span::Broadcast {
                name: "here".into(),
                style: Default::default()
            },
            t(" "),
            Span::Broadcast {
                name: "channel".into(),
                style: Default::default()
            },
        ]
    );
}

#[test]
fn mrkdwn_unescapes_entities() {
    assert_eq!(p("a &lt;b&gt; &amp; &amp;lt;"), vec![t("a <b> & &lt;")]);
}

#[test]
fn mrkdwn_emoji_shortcodes_aliases_and_unknown() {
    let e = |n: &str, u: &str| {
        Span::Emoji(EmojiRef {
            name: n.into(),
            unicode: Some(u.into()),
            custom: None,
        })
    };
    assert_eq!(
        p(":smile: :+1: :thumbsup: :-1:"),
        vec![
            e("smile", "😄"),
            t(" "),
            e("+1", "👍"),
            t(" "),
            e("thumbsup", "👍"),
            t(" "),
            e("-1", "👎")
        ]
    );
    assert_eq!(p(":+1::skin-tone-3:"), vec![e("+1::skin-tone-3", "👍🏼")]);
    assert_eq!(p(":nope_zzz: 12:30:45"), vec![t(":nope_zzz: 12:30:45")]);
    assert_eq!(
        p(":handshake::skin-tone-2::skin-tone-3:"),
        vec![e(
            "handshake::skin-tone-2::skin-tone-3",
            "\u{1faf1}\u{1f3fb}\u{200d}\u{1faf2}\u{1f3fc}"
        )]
    );
}

/// The parser does not know the custom emoji: a name in another script, unknown to it, is one
/// only where words end.
#[test]
fn text_in_another_script_between_colons_stays_text() {
    let emoji = |text: &str| {
        let blocks = slack_core::Doc::from_mrkdwn(text).to_blocks(&Default::default());
        let json = serde_json::to_string(&blocks).unwrap();
        json.matches(r#""type":"emoji""#).count()
    };
    for text in [
        "時間:重要:内容",
        "時間:重要: 内容",
        "時間 :重要:内容",
        "a_:重要:",
    ] {
        assert_eq!(emoji(text), 0, "{text}");
    }
    for (text, count) in [
        (":重要:", 1),
        ("よし :優勝: です", 1),
        ("(:優勝:)。", 1),
        (":優勝::重要:", 2),
        ("好:thumbsup:好", 1),
        ("時間:abc:内容", 1),
    ] {
        assert_eq!(emoji(text), count, "{text}");
    }
}

#[test]
fn three_quote_markers_quote_everything_after_them_in_the_edit_box() {
    let plain = |text: &str| Inline::Text {
        text: text.into(),
        style: Style::default(),
    };
    let q = |x: &str| DocBlock::Quote(vec![plain(x)]);
    for text in ["a\n&gt;&gt;&gt; b\nc", "a\n>>>\nb\nc"] {
        let blocks = vec![DocBlock::Paragraph(vec![plain("a")]), q("b"), q("c")];
        assert_eq!(Doc::from_mrkdwn(text).blocks, blocks, "{text:?}");
    }
    let code = DocBlock::Code {
        text: "x".into(),
        border: true,
        language: None,
    };
    assert_eq!(
        Doc::from_mrkdwn("&gt;&gt;&gt; a\n```x```\nb").blocks,
        vec![q("a"), code, q("b")]
    );
}
