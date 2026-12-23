//! The rich text document and its converters: blocks, mrkdwn, drafts and typed markdown.

use serde_json::{Value, json};
use slack_api::RichTextBlock;
use slack_core::{
    Broadcast, CustomEmoji, Doc, DocBlock, Inline, MarkdownConversion, Style, edit_doc,
    markdown_trigger, quote_trigger,
};

fn t(text: &str) -> Inline {
    Inline::Text {
        text: text.into(),
        style: Style::default(),
    }
}

fn st(text: &str, f: impl FnOnce(&mut Style)) -> Inline {
    let mut style = Style::default();
    f(&mut style);
    Inline::Text {
        text: text.into(),
        style,
    }
}

fn bold() -> Style {
    Style {
        bold: true,
        ..Style::default()
    }
}

fn p(inlines: Vec<Inline>) -> DocBlock {
    DocBlock::Paragraph(inlines)
}

fn list(ordered: bool, indent: u8, offset: u32, items: Vec<Vec<Inline>>) -> DocBlock {
    DocBlock::List {
        ordered,
        indent,
        offset,
        border: false,
        items,
    }
}

fn doc(blocks: Vec<DocBlock>) -> Doc {
    Doc { blocks }
}

fn emoji(name: &str, skin_tone: Option<u8>) -> Inline {
    Inline::Emoji {
        name: name.into(),
        skin_tone,
        style: Default::default(),
    }
}

fn blocks_json(d: &Doc, custom: &CustomEmoji) -> Value {
    serde_json::to_value(d.to_blocks(custom)).unwrap()
}

fn parse_blocks(v: Value) -> Vec<RichTextBlock> {
    serde_json::from_value(v).unwrap()
}

fn section(elements: Value) -> Value {
    json!({"type": "rich_text_section", "elements": elements})
}

fn rich(elements: Value) -> Value {
    json!([{"type": "rich_text", "elements": elements}])
}

#[test]
fn doc_to_blocks_bold_italic_strike_code_underline() {
    let d = doc(vec![
        p(vec![
            t("plain "),
            st("b", |s| s.bold = true),
            st("i", |s| s.italic = true),
            st("s", |s| s.strike = true),
            st("c", |s| s.code = true),
            st("u", |s| s.underline = true),
            st("u2", |s| s.underline = true),
        ]),
        p(vec![t("second")]),
        p(vec![]),
        p(vec![t("after blank")]),
    ]);
    let expected = rich(json!([section(json!([
        {"type": "text", "text": "plain "},
        {"type": "text", "text": "b", "style": {"bold": true}},
        {"type": "text", "text": "i", "style": {"italic": true}},
        {"type": "text", "text": "s", "style": {"strike": true}},
        {"type": "text", "text": "c", "style": {"code": true}},
        {"type": "text", "text": "uu2", "style": {"underline": true}},
        {"type": "text", "text": "\nsecond\n\nafter blank"},
    ]))]));
    assert_eq!(blocks_json(&d, &CustomEmoji::default()), expected);
}

#[test]
fn doc_to_blocks_merges_list_items() {
    let d = doc(vec![
        list(false, 0, 0, vec![vec![t("a")]]),
        list(false, 0, 0, vec![vec![t("b")]]),
        list(false, 0, 0, vec![vec![t("c")]]),
        list(true, 0, 0, vec![vec![t("one")]]),
    ]);
    let item = |s: &str| section(json!([{"type": "text", "text": s}]));
    let expected = rich(json!([
        {"type": "rich_text_list", "style": "bullet", "indent": 0, "border": 0,
         "elements": [item("a"), item("b"), item("c")]},
        {"type": "rich_text_list", "style": "ordered", "indent": 0, "border": 0,
         "elements": [item("one")]},
    ]));
    assert_eq!(blocks_json(&d, &CustomEmoji::default()), expected);
}

#[test]
fn doc_to_blocks_nested_list_indent_and_offset() {
    let d = doc(vec![
        list(true, 0, 0, vec![vec![t("a")], vec![t("b")]]),
        list(true, 1, 0, vec![vec![t("c")]]),
        list(true, 0, 0, vec![vec![t("d")]]),
        p(vec![t("break")]),
        // A list that starts numbering at 5 keeps its offset.
        list(true, 0, 4, vec![vec![t("e")]]),
    ]);
    let item = |s: &str| section(json!([{"type": "text", "text": s}]));
    let expected = rich(json!([
        {"type": "rich_text_list", "style": "ordered", "indent": 0, "border": 0,
         "elements": [item("a"), item("b")]},
        {"type": "rich_text_list", "style": "ordered", "indent": 1, "border": 0,
         "elements": [item("c")]},
        {"type": "rich_text_list", "style": "ordered", "indent": 0, "offset": 2, "border": 0,
         "elements": [item("d")]},
        section(json!([{"type": "text", "text": "break"}])),
        {"type": "rich_text_list", "style": "ordered", "indent": 0, "offset": 4, "border": 0,
         "elements": [item("e")]},
    ]));
    assert_eq!(blocks_json(&d, &CustomEmoji::default()), expected);
}

#[test]
fn doc_to_blocks_quote_and_code_block() {
    let d = doc(vec![
        DocBlock::Quote(vec![t("first")]),
        DocBlock::Quote(vec![st("second", |s| s.bold = true)]),
        DocBlock::List {
            ordered: false,
            indent: 0,
            offset: 0,
            border: true,
            items: vec![vec![t("in quote")]],
        },
        DocBlock::code("let a = 1;\nlet b = 2;"),
    ]);
    let expected = rich(json!([
        {"type": "rich_text_quote", "elements": [
            {"type": "text", "text": "first\n"},
            {"type": "text", "text": "second", "style": {"bold": true}},
        ]},
        {"type": "rich_text_list", "style": "bullet", "indent": 0, "border": 1,
         "elements": [section(json!([{"type": "text", "text": "in quote"}]))]},
        {"type": "rich_text_preformatted", "border": 0, "elements": [
            {"type": "text", "text": "let a = 1;\nlet b = 2;"},
        ]},
    ]));
    assert_eq!(blocks_json(&d, &CustomEmoji::default()), expected);
}

#[test]
fn doc_to_blocks_mentions_and_broadcast() {
    let d = doc(vec![p(vec![
        Inline::User("U1".into(), Default::default()),
        t(" "),
        Inline::Channel("C1".into(), Default::default()),
        Inline::Group("S1".into(), Default::default()),
        Inline::Broadcast(Broadcast::Here, Default::default()),
        Inline::Broadcast(Broadcast::Channel, Default::default()),
        Inline::Broadcast(Broadcast::Everyone, Default::default()),
        Inline::Link {
            url: "https://example.com".into(),
            text: Some("site".into()),
            style: Style {
                italic: true,
                ..Style::default()
            },
        },
        Inline::Link {
            url: "https://example.com".into(),
            text: Some("https://example.com".into()),
            style: Style::default(),
        },
    ])]);
    let expected = rich(json!([section(json!([
        {"type": "user", "user_id": "U1"},
        {"type": "text", "text": " "},
        {"type": "channel", "channel_id": "C1"},
        {"type": "usergroup", "usergroup_id": "S1"},
        {"type": "broadcast", "range": "here"},
        {"type": "broadcast", "range": "channel"},
        {"type": "broadcast", "range": "everyone"},
        {"type": "link", "url": "https://example.com", "text": "site", "style": {"italic": true}},
        {"type": "link", "url": "https://example.com"},
    ]))]));
    assert_eq!(blocks_json(&d, &CustomEmoji::default()), expected);
}

#[test]
fn doc_to_blocks_links_typed_addresses() {
    let none = CustomEmoji::default();
    let link = |url: &str| json!({"type": "link", "url": url});
    let text = |t: &str| json!({"type": "text", "text": t});
    for (typed, want) in [
        ("https://e.com/a_b", json!([link("https://e.com/a_b")])),
        (
            "see https://e.com/a, or (HTTP://e.com/b_(c)).",
            json!([
                text("see "),
                link("https://e.com/a"),
                text(", or ("),
                link("HTTP://e.com/b_(c)"),
                text(").")
            ]),
        ),
        (
            "https:// xhttps://e.com http://$HOST/",
            json!([text("https:// xhttps://e.com http://$HOST/")]),
        ),
        (
            "‘https://e.com/a’ https://e.com’s docs {https://e.com}",
            json!([
                text("‘"),
                link("https://e.com/a"),
                text("’ "),
                link("https://e.com"),
                text("’s docs {"),
                link("https://e.com"),
                text("}")
            ]),
        ),
        (
            "https://a.com,https://b.com",
            json!([link("https://a.com"), text(","), link("https://b.com")]),
        ),
        (
            "“https://e.com/a”访问https://e.com。",
            json!([
                text("“"),
                link("https://e.com/a"),
                text("”访问"),
                link("https://e.com"),
                text("。")
            ]),
        ),
    ] {
        let got = blocks_json(&doc(vec![p(vec![t(typed)])]), &none);
        assert_eq!(got, rich(json!([section(want)])), "{typed}");
        // An edit starts with the address as text again: typing in a link keeps its old target.
        let back = edit_doc(&[got[0].clone()], "");
        assert_eq!(back, doc(vec![p(vec![t(typed)])]));
    }
    // A styled address keeps its style; one in code stays text.
    let styled = doc(vec![p(vec![
        st("https://e.com", |s| s.bold = true),
        t(" "),
        st("https://e.com", |s| s.code = true),
    ])]);
    assert_eq!(
        blocks_json(&styled, &none),
        rich(json!([section(json!([
            {"type": "link", "url": "https://e.com", "style": {"bold": true}},
            {"type": "text", "text": " "},
            {"type": "text", "text": "https://e.com", "style": {"code": true}},
        ]))]))
    );
}

#[test]
fn doc_to_blocks_links_typed_www_addresses() {
    let none = CustomEmoji::default();
    let link = |t: &str| json!({"type": "link", "url": format!("http://{t}"), "text": t});
    let text = |t: &str| json!({"type": "text", "text": t});
    let typed = "see www.example.com, (WWW.e.org/a_(b)).";
    let got = blocks_json(&doc(vec![p(vec![t(typed)])]), &none);
    let want = json!([
        text("see "),
        link("www.example.com"),
        text(", ("),
        link("WWW.e.org/a_(b)"),
        text(").")
    ]);
    assert_eq!(got, rich(json!([section(want)])));
    let back = edit_doc(&[got[0].clone()], "");
    assert_eq!(back, doc(vec![p(vec![t(typed)])]));
    for plain in [
        "www.x www. www..com awww.e.com foo.www.e.com",
        "a@www.e.com www.e.com@x xhttps://www.e.com",
    ] {
        let got = blocks_json(&doc(vec![p(vec![t(plain)])]), &none);
        assert_eq!(got, rich(json!([section(json!([text(plain)]))])), "{plain}");
    }
}

#[test]
fn edit_keeps_links_that_sending_would_change() {
    let none = CustomEmoji::default();
    let link = |url: &str, style: Style| Inline::Link {
        url: url.into(),
        text: None,
        style,
    };
    let plain = Style::default;
    let code = Style {
        code: true,
        ..Style::default()
    };
    for line in [
        vec![link("https://e.com", plain()), t("’s docs")],
        vec![t("x"), link("https://e.com", plain())],
        vec![
            link("https://a.com", plain()),
            link("https://b.com", plain()),
        ],
        vec![link("https://e.com", code)],
    ] {
        let d = doc(vec![p(line)]);
        let sent = blocks_json(&d, &none);
        let back = edit_doc(&[sent[0].clone()], "");
        assert_eq!(blocks_json(&back, &none), sent, "{d:?}");
    }
}

#[test]
fn doc_to_blocks_emoji_standard_custom_and_tone() {
    let custom = CustomEmoji::from_pairs([(
        "partyparrot".to_string(),
        "https://emoji.example/parrot.gif".to_string(),
    )]);
    let d = doc(vec![p(vec![
        emoji("smile", None),
        emoji("wave", Some(3)),
        emoji("thumbsup", None),
        emoji("partyparrot", Some(3)),
        emoji("nosuchemoji", Some(2)),
    ])]);
    let expected = rich(json!([section(json!([
        {"type": "emoji", "name": "smile", "unicode": "1f604"},
        {"type": "emoji", "name": "wave", "unicode": "1f44b-1f3fc"},
        {"type": "emoji", "name": "+1", "unicode": "1f44d"},
        {"type": "emoji", "name": "partyparrot"},
        {"type": "emoji", "name": "nosuchemoji", "skin_tone": 2},
    ]))]));
    assert_eq!(blocks_json(&d, &custom), expected);
}

/// An edit keeps both tones, through the draft text too.
#[test]
fn two_skin_tones_survive_an_edit() {
    let raw = rich(json!([section(json!([
        {"type": "emoji", "name": "handshake",
         "unicode": "1faf1-1f3fb-200d-1faf2-1f3fc"},
    ]))]));
    let loaded = Doc::from_blocks(&parse_blocks(raw.clone()));
    let d = Doc::from_draft(&loaded.to_draft());
    assert_eq!(d, loaded);
    assert_eq!(d.to_mrkdwn(), ":handshake::skin-tone-2::skin-tone-3:");
    assert_eq!(blocks_json(&d, &Default::default()), raw);
}

#[test]
fn doc_from_blocks_round_trips() {
    let raw = rich(json!([
        section(json!([
            {"type": "text", "text": "Hi "},
            {"type": "user", "user_id": "U1"},
            {"type": "text", "text": " bold", "style": {"bold": true}},
            {"type": "text", "text": "\nnext line\n"},
            {"type": "emoji", "name": "wave", "unicode": "1f44b-1f3fc"},
            {"type": "link", "url": "https://example.com/", "text": "Example",
             "style": {"italic": true}},
        ])),
        {"type": "rich_text_list", "style": "ordered", "indent": 0, "border": 0,
         "elements": [section(json!([{"type": "text", "text": "a"}]))]},
        {"type": "rich_text_list", "style": "ordered", "indent": 1, "border": 0,
         "elements": [section(json!([{"type": "text", "text": "b"}]))]},
        {"type": "rich_text_list", "style": "ordered", "indent": 0, "offset": 1, "border": 0,
         "elements": [section(json!([{"type": "text", "text": "c"}]))]},
        {"type": "rich_text_quote", "elements": [{"type": "text", "text": "q1\nq2"}]},
        {"type": "rich_text_preformatted", "border": 0,
         "elements": [{"type": "text", "text": "code()"}]},
    ]));
    let d = Doc::from_blocks(&parse_blocks(raw.clone()));
    assert_eq!(
        d.blocks[..3],
        [
            p(vec![
                t("Hi "),
                Inline::User("U1".into(), Default::default()),
                st(" bold", |s| s.bold = true),
            ]),
            p(vec![t("next line")]),
            p(vec![
                emoji("wave", Some(3)),
                Inline::Link {
                    url: "https://example.com/".into(),
                    text: Some("Example".into()),
                    style: Style {
                        italic: true,
                        ..Style::default()
                    },
                },
            ]),
        ]
    );
    assert_eq!(d.blocks[6], DocBlock::Quote(vec![t("q1")]));
    assert_eq!(d.blocks[8], DocBlock::code("code()"));
    assert_eq!(blocks_json(&d, &CustomEmoji::default()), raw);
    assert_eq!(Doc::from_blocks(&d.to_blocks(&CustomEmoji::default())), d);
}

#[test]
fn doc_keeps_unknown_elements() {
    let date = json!({"type": "date", "timestamp": 1700000000, "format": "{date_short}",
                      "fallback": "Nov 14"});
    let header = json!({"type": "rich_text_header", "level": 1,
                        "elements": [{"type": "text", "text": "future"}]});
    let raw = rich(json!([
        section(json!([{"type": "text", "text": "on "}, date.clone()])),
        header.clone(),
    ]));
    let d = Doc::from_blocks(&parse_blocks(raw.clone()));
    assert_eq!(
        d.blocks,
        vec![
            p(vec![t("on "), Inline::Other(date)]),
            DocBlock::Other(header)
        ]
    );
    assert_eq!(blocks_json(&d, &CustomEmoji::default()), raw);
    assert!(!d.is_empty());
    assert_eq!(d.to_mrkdwn(), "on Nov 14\nfuture");
}

#[test]
fn doc_to_mrkdwn_escapes_and_tokens() {
    let d = doc(vec![
        p(vec![
            t("Hi "),
            Inline::User("U1".into(), Default::default()),
            t(" & <tag> "),
            st("bold", |s| s.bold = true),
            t(" "),
            st("both", |s| {
                s.bold = true;
                s.italic = true
            }),
            t(" "),
            st("gone ", |s| s.strike = true),
            st("x()", |s| s.code = true),
            t(" "),
            st("under", |s| s.underline = true),
        ]),
        p(vec![
            Inline::Link {
                url: "https://e.com/?a=1&b=2".into(),
                text: Some("site".into()),
                style: Style {
                    italic: true,
                    ..Style::default()
                },
            },
            t(" "),
            Inline::Link {
                url: "https://e.com".into(),
                text: None,
                style: Style::default(),
            },
            t(" "),
            Inline::Channel("C1".into(), Default::default()),
            t(" "),
            Inline::Group("S1".into(), Default::default()),
            t(" "),
            Inline::Broadcast(Broadcast::Here, Default::default()),
            t(" "),
            emoji("wave", Some(3)),
            emoji("smile", None),
        ]),
        list(false, 0, 0, vec![vec![t("one")], vec![t("two")]]),
        list(false, 1, 0, vec![vec![t("sub")]]),
        p(vec![]),
        list(true, 0, 0, vec![vec![t("first")], vec![t("second")]]),
        DocBlock::Quote(vec![t("quoted "), st("q", |s| s.bold = true)]),
        DocBlock::code("let a = 1 < 2;"),
    ]);
    assert_eq!(
        d.to_mrkdwn(),
        "Hi <@U1> &amp; &lt;tag&gt; *bold _both_* ~gone~ `x()` under\n\
         _<https://e.com/?a=1&amp;b=2|site>_ <https://e.com> <#C1> <!subteam^S1> <!here> \
         :wave::skin-tone-3::smile:\n\
         • one\n• two\n    • sub\n\n1. first\n2. second\n\
         &gt; quoted *q*\n\
         ```let a = 1 &lt; 2;```"
    );
}

#[test]
fn doc_from_mrkdwn_parses_markup_lists_quote_code() {
    let text = "Hi *bold* _it_ ~s~ `c` &amp; &lt;x&gt; <@U1|bob> <#C1|gen> \
                <!subteam^S1|@devs> <!channel> <https://e.com|site> <https://e.com> \
                :wave::skin-tone-2:\n\
                • a\n    • b\n1. one\n2. two\n&gt; q *b*\n> plain quote\n```code\nmore```\nafter";
    let d = Doc::from_mrkdwn(text);
    let expected = doc(vec![
        p(vec![
            t("Hi "),
            st("bold", |s| s.bold = true),
            t(" "),
            st("it", |s| s.italic = true),
            t(" "),
            st("s", |s| s.strike = true),
            t(" "),
            st("c", |s| s.code = true),
            t(" & <x> "),
            Inline::User("U1".into(), Default::default()),
            t(" "),
            Inline::Channel("C1".into(), Default::default()),
            t(" "),
            Inline::Group("S1".into(), Default::default()),
            t(" "),
            Inline::Broadcast(Broadcast::Channel, Default::default()),
            t(" "),
            Inline::Link {
                url: "https://e.com".into(),
                text: Some("site".into()),
                style: Style::default(),
            },
            t(" "),
            Inline::Link {
                url: "https://e.com".into(),
                text: None,
                style: Style::default(),
            },
            t(" "),
            emoji("wave", Some(2)),
        ]),
        list(false, 0, 0, vec![vec![t("a")]]),
        list(false, 1, 0, vec![vec![t("b")]]),
        list(true, 0, 0, vec![vec![t("one")], vec![t("two")]]),
        DocBlock::Quote(vec![t("q "), st("b", |s| s.bold = true)]),
        DocBlock::Quote(vec![t("plain quote")]),
        DocBlock::code("code\nmore"),
        p(vec![t("after")]),
    ]);
    assert_eq!(d, expected);
}

#[test]
fn doc_from_mrkdwn_leaves_unclosed_markers() {
    let text = "a *b and _c\nd~ e` f\nsnake_case_name 2*3*4 * x * 10:30:00\n```open";
    let d = Doc::from_mrkdwn(text);
    assert_eq!(
        d,
        doc(vec![
            p(vec![t("a *b and _c")]),
            p(vec![t("d~ e` f")]),
            p(vec![t("snake_case_name 2*3*4 * x * 10:30:00")]),
            p(vec![t("```open")]),
        ])
    );
}

#[test]
fn draft_keeps_literal_markers() {
    let d = doc(vec![
        p(vec![t(
            "*x* _y_ ~z~ `c` <@U1> <https://e.com> :smile: \\ \\* & &amp; <b> a|b",
        )]),
        p(vec![st("bold with * and _ inside", |s| s.bold = true)]),
        // A style that changes inside a word.
        p(vec![
            st("un", |s| s.bold = true),
            t("believable"),
            st(" x ", |s| s.italic = true),
        ]),
        p(vec![st("code `tick` *star*", |s| s.code = true)]),
        p(vec![t("> not a quote")]),
        p(vec![t("&gt; not a quote")]),
        p(vec![t("• not a list")]),
        p(vec![t("1. not a list")]),
        p(vec![t("```not code```")]),
        DocBlock::code("a ``` b \\ c"),
        DocBlock::Quote(vec![t("> nested marker")]),
    ]);
    let draft = d.to_draft();
    assert_eq!(Doc::from_draft(&draft), d, "draft was {draft:?}");
}

#[test]
fn old_plain_draft_loads_unchanged() {
    let lines = [
        "Hello there, see C:\\Users\\me & a < b > c.",
        "Time 10:30:00, caf\u{e9} \u{1f600} ok?",
        "",
        "snake_case_name 2*3*4 a_b x * y",
        "mail me <soon>, cost 5 & up",
    ];
    let d = Doc::from_draft(&lines.join("\n"));
    let expected = doc(lines
        .iter()
        .map(|l| {
            if l.is_empty() {
                p(vec![])
            } else {
                p(vec![t(l)])
            }
        })
        .collect());
    assert_eq!(d, expected);
}

#[test]
fn draft_keeps_mention_and_emoji_tokens() {
    let link_style = Style {
        bold: true,
        ..Style::default()
    };
    let d = doc(vec![
        p(vec![
            t("hey "),
            Inline::User("U1".into(), Default::default()),
            t(" "),
            Inline::Channel("C1".into(), Default::default()),
            Inline::Group("S1".into(), Default::default()),
            Inline::Broadcast(Broadcast::Everyone, Default::default()),
            emoji("partyparrot", None),
            emoji("wave", Some(5)),
            t(" "),
            Inline::Link {
                url: "https://e.com/a?b=1&c=2".into(),
                text: Some("odd | label > here".into()),
                style: link_style,
            },
            t(" "),
            st("under", |s| s.underline = true),
            st("lined", |s| {
                s.underline = true;
                s.bold = true
            }),
        ]),
        list(true, 0, 0, vec![vec![t("one")], vec![t("two")]]),
        list(true, 1, 0, vec![vec![t("nested")]]),
        list(true, 0, 2, vec![vec![t("three")]]),
        DocBlock::List {
            ordered: false,
            indent: 0,
            offset: 0,
            border: true,
            items: vec![vec![t("quoted item")]],
        },
        DocBlock::Quote(vec![st("q", |s| s.italic = true)]),
        p(vec![]),
        DocBlock::code("x < y"),
    ]);
    let draft = d.to_draft();
    assert!(draft.contains("<@U1>"), "{draft}");
    assert!(draft.contains(":wave::skin-tone-5:"), "{draft}");
    let mut expected = d.clone();
    if let DocBlock::Paragraph(inlines) = &mut expected.blocks[0] {
        inlines.truncate(inlines.len() - 3);
        inlines.push(t(" under"));
        inlines.push(Inline::Text {
            text: "lined".into(),
            style: bold(),
        });
    }
    assert_eq!(Doc::from_draft(&draft), expected, "draft was {draft:?}");
}

#[test]
fn typed_markers_convert_at_closing_marker() {
    let conv =
        |s: &str| markdown_trigger(s).map(|MarkdownConversion { range, style }| (range, style));
    assert_eq!(conv("say *hi*"), Some((4..8, bold())));
    assert_eq!(
        conv("_it_"),
        Some((
            0..4,
            Style {
                italic: true,
                ..Style::default()
            }
        ))
    );
    assert_eq!(
        conv("line\n(~gone~"),
        Some((
            6..12,
            Style {
                strike: true,
                ..Style::default()
            }
        ))
    );
    // Char offsets, not bytes.
    assert_eq!(
        conv("h\u{e9}\u{e9} `c`"),
        Some((
            4..7,
            Style {
                code: true,
                ..Style::default()
            }
        ))
    );
    assert_eq!(conv("no *close"), None);
    assert_eq!(conv("a * b*"), None);
    assert_eq!(conv("*b *"), None);
    assert_eq!(conv("**"), None);
    assert_eq!(conv("*open\nclose*"), None);
}

#[test]
fn typed_marker_inside_word_does_not_convert() {
    assert_eq!(markdown_trigger("snake_case_"), None);
    assert_eq!(markdown_trigger("a*b*"), None);
    assert_eq!(markdown_trigger("x~y~"), None);
}

#[test]
fn typed_quote_marker_converts_at_line_start() {
    assert!(quote_trigger(">"));
    assert!(quote_trigger("line\n>"));
    for s in ["", "a >", " >", ">>", "> ", ">\n"] {
        assert!(!quote_trigger(s), "{s:?}");
    }
}

#[test]
fn doc_emptiness() {
    assert!(Doc::default().is_empty());
    assert!(doc(vec![p(vec![]), p(vec![t("  ")])]).is_empty());
}

#[test]
fn preformatted_border_and_language_round_trip() {
    let blocks = parse_blocks(rich(json!([
        {"type": "rich_text_preformatted", "border": 1, "language": "rust",
         "elements": [{"type": "text", "text": "let a = 1;"}]}
    ])));
    let d = Doc::from_blocks(&blocks);
    assert_eq!(
        d.blocks,
        [DocBlock::Code {
            text: "let a = 1;".into(),
            border: true,
            language: Some("rust".into()),
        }]
    );
    assert_eq!(
        blocks_json(&d, &CustomEmoji::default()),
        json!([{"type": "rich_text", "elements": [
            {"type": "rich_text_preformatted", "border": 1, "language": "rust",
             "elements": [{"type": "text", "text": "let a = 1;"}]}
        ]}])
    );
}

#[test]
fn edit_keeps_quoted_code_block() {
    let code = |text: &str, border, language: Option<&str>| DocBlock::Code {
        text: text.into(),
        border,
        language: language.map(str::to_string),
    };
    let source = doc(vec![
        p(vec![t("old")]),
        code("a", true, Some("rust")),
        code("b", false, None),
    ]);
    // The field gave plain code blocks back, with the paragraph edited and one block changed.
    let edited = doc(vec![
        p(vec![t("new")]),
        code("a", false, None),
        code("changed", false, None),
    ]);
    assert_eq!(
        edited.with_code_attrs_of(&source).blocks,
        [
            p(vec![t("new")]),
            code("a", true, Some("rust")),
            code("changed", false, None),
        ]
    );
}

#[test]
fn edit_keeps_list_border_and_offset() {
    let list = |ordered, offset, border, item: &str| DocBlock::List {
        ordered,
        indent: 0,
        offset,
        border,
        items: vec![vec![t(item)]],
    };
    let source = doc(vec![list(false, 0, true, "a"), list(true, 3, false, "b")]);
    let edited = doc(vec![list(false, 0, false, "a2"), list(true, 0, false, "b")]);
    assert_eq!(
        edited.with_code_attrs_of(&source).blocks,
        [list(false, 0, true, "a2"), list(true, 3, false, "b")]
    );
}
