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
                Inline::User("U1".into()),
                text(" *x*", Style::default()),
            ]),
            DocBlock::Paragraph(vec![text("1. one", Style::default())]),
            DocBlock::Paragraph(vec![text("2. two", Style::default())]),
            DocBlock::Code("*not*".into()),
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
            Inline::User("U1".into()),
            text(" ", Style::default()),
            text("x", bold()),
        ])
    );
    assert!(
        matches!(&out.blocks[1], DocBlock::List { items, .. } if items.len() == 2),
        "neighbouring plain lines read as one text: {:?}",
        out.blocks
    );
    assert_eq!(out.blocks[2], DocBlock::Code("*not*".into()));
}
