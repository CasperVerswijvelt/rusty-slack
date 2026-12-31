//! What the composer's field asks core: link addresses, link pastes and Cmd+Shift+F.

use slack_core::{Doc, DocBlock, Inline, Style, link_url, pasted_url};

fn text(t: &str, style: Style) -> Inline {
    Inline::Text {
        text: t.into(),
        style,
    }
}

fn bold() -> Style {
    Style {
        bold: true,
        ..Style::default()
    }
}

#[test]
fn link_url_adds_a_scheme_and_refuses_what_is_no_address() {
    assert_eq!(
        link_url(" https://a.test/x "),
        Some("https://a.test/x".into())
    );
    assert_eq!(
        link_url("a.test/x?y=1"),
        Some("https://a.test/x?y=1".into())
    );
    assert_eq!(
        link_url("localhost:3000"),
        Some("https://localhost:3000".into())
    );
    assert_eq!(link_url("mailto:a@b.test"), Some("mailto:a@b.test".into()));
    for bad in [
        "",
        "  ",
        "hello",
        "two words.test",
        "https://",
        "mailto:",
        ".test",
    ] {
        assert_eq!(link_url(bad), None, "{bad:?}");
    }
}

#[test]
fn pasted_url_is_one_explicit_address() {
    assert_eq!(
        pasted_url("https://a.test/x\n"),
        Some("https://a.test/x".into())
    );
    assert_eq!(pasted_url("HTTP://a.test"), Some("HTTP://a.test".into()));
    assert_eq!(
        pasted_url("mailto:a@b.test"),
        Some("mailto:a@b.test".into())
    );
    for text in [
        "a.test",
        "see https://a.test",
        "https://a.test and more",
        "plain",
        "",
    ] {
        assert_eq!(pasted_url(text), None, "{text:?}");
    }
}

#[test]
fn apply_markdown_keeps_marks_and_mentions() {
    let doc = Doc {
        blocks: vec![
            DocBlock::Paragraph(vec![
                text("already ", Style::default()),
                text("bold", bold()),
                text(" and _new_ ", Style::default()),
                Inline::User("U1".into(), Default::default()),
                text(" *x*", Style::default()),
            ]),
            DocBlock::Paragraph(vec![text("1. one", Style::default())]),
            DocBlock::Paragraph(vec![text("2. two", Style::default())]),
            DocBlock::code("*not*"),
        ],
    };
    let out = doc.apply_markdown();
    let italic = Style {
        italic: true,
        ..Style::default()
    };
    assert_eq!(
        out.blocks[0],
        DocBlock::Paragraph(vec![
            text("already ", Style::default()),
            text("bold", bold()),
            text(" and ", Style::default()),
            text("new", italic),
            text(" ", Style::default()),
            Inline::User("U1".into(), Default::default()),
            text(" ", Style::default()),
            text("x", bold()),
        ])
    );
    assert!(
        matches!(&out.blocks[1], DocBlock::List { items, .. } if items.len() == 2),
        "neighbouring plain lines read as one text: {:?}",
        out.blocks
    );
    assert_eq!(out.blocks[2], DocBlock::code("*not*"));
}

#[test]
fn typed_entities_stay_as_typed_in_apply_markdown() {
    let d = Doc {
        blocks: vec![DocBlock::Paragraph(vec![text(
            "a &lt; b &amp; *c*",
            Style::default(),
        )])],
    };
    assert_eq!(
        d.apply_markdown().blocks,
        [DocBlock::Paragraph(vec![
            text("a &lt; b &amp; ", Style::default()),
            text("c", bold()),
        ])]
    );
}

#[test]
fn link_schemes_allow_list() {
    use slack_core::{Span, parse_mrkdwn};
    for bad in ["javascript://x", "file:///etc/passwd", "vnc://host"] {
        assert_eq!(link_url(bad), None, "{bad}");
        assert_eq!(pasted_url(bad), None, "{bad}");
    }
    for ok in [
        "http://a.io",
        "https://a.io/x",
        "mailto:a@b.io",
        "tel:+3212345",
    ] {
        assert_eq!(link_url(ok).as_deref(), Some(ok), "{ok}");
        assert_eq!(pasted_url(ok).as_deref(), Some(ok), "{ok}");
    }
    struct None_;
    impl slack_core::NameLookup for None_ {
        fn user(&self, _: &str) -> Option<String> {
            None
        }
        fn channel(&self, _: &str) -> Option<String> {
            None
        }
    }
    let spans = parse_mrkdwn("<javascript://x|click> <https://a.io|ok>", &None_);
    let links: Vec<_> = spans
        .iter()
        .filter_map(|s| match s {
            Span::Link { url, .. } => Some(url.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(links, ["https://a.io"]);
    let plain: String = spans
        .iter()
        .filter_map(|s| match s {
            Span::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(plain.contains("click"), "{plain:?}");
}

fn plain(t: &str) -> Doc {
    let line = DocBlock::Paragraph(vec![text(t, Style::default())]);
    Doc { blocks: vec![line] }
}

/// Underline is `\+` in a draft. No older draft has that unread: a typed backslash was always
/// written twice.
#[test]
fn a_draft_from_before_underline_reads_as_it_did() {
    let literal = "a \\+b\\+ + \u{2}c";
    assert_eq!(
        Doc::from_draft(&format!("\u{1}{}", literal.replace('\\', "\\\\"))),
        plain(literal)
    );
    assert_eq!(Doc::from_draft(literal), plain(literal));
    let underline = Style {
        underline: true,
        ..Style::default()
    };
    let line = vec![text(literal, Style::default()), text(literal, underline)];
    let typed = Doc {
        blocks: vec![DocBlock::Paragraph(line)],
    };
    assert_eq!(Doc::from_draft(&typed.to_draft()), typed);
}
