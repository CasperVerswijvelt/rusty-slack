//! Typed `www.` addresses: what sending links, and what an edit turns back into text.

use serde_json::{Value, json};
use slack_core::{CustomEmoji, Doc, DocBlock, Inline, Style, edit_doc};

fn t(text: &str) -> Inline {
    Inline::Text {
        text: text.into(),
        style: Style::default(),
    }
}

fn doc(line: Vec<Inline>) -> Doc {
    Doc {
        blocks: vec![DocBlock::Paragraph(line)],
    }
}

fn blocks_json(d: &Doc) -> Value {
    serde_json::to_value(d.to_blocks(&CustomEmoji::default())).unwrap()
}

fn rich(elements: Value) -> Value {
    let section = json!({"type": "rich_text_section", "elements": elements});
    json!([{"type": "rich_text", "elements": [section]}])
}

fn link(t: &str) -> Value {
    json!({"type": "link", "url": format!("http://{t}"), "text": t})
}

fn text(t: &str) -> Value {
    json!({"type": "text", "text": t})
}

#[test]
fn doc_to_blocks_links_typed_www_addresses() {
    let typed = "see www.example.com, (WWW.e.org/a_(b)).";
    let got = blocks_json(&doc(vec![t(typed)]));
    let want = json!([
        text("see "),
        link("www.example.com"),
        text(", ("),
        link("WWW.e.org/a_(b)"),
        text(").")
    ]);
    assert_eq!(got, rich(want));
    let back = edit_doc(&[got[0].clone()], "");
    assert_eq!(back, doc(vec![t(typed)]));
    for plain in [
        "www.x www. www..com awww.e.com foo.www.e.com",
        "a@www.e.com www.e.com@x xhttps://www.e.com",
    ] {
        let got = blocks_json(&doc(vec![t(plain)]));
        assert_eq!(got, rich(json!([text(plain)])), "{plain}");
    }
}

#[test]
fn a_comma_before_another_address_or_in_a_host_ends_a_www_address() {
    let sent = |typed: &str| blocks_json(&doc(vec![t(typed)]));
    assert_eq!(
        sent("www.a.com,www.b.com"),
        rich(json!([link("www.a.com"), text(","), link("www.b.com")]))
    );
    assert_eq!(
        sent("www.example.com,then"),
        rich(json!([link("www.example.com"), text(",then")]))
    );
    for whole in ["www.e.com/a,b", "www.e.com?q=1,www.f.com"] {
        assert_eq!(sent(whole), rich(json!([link(whole)])), "{whole}");
    }
}

/// A link labelled with its host alone stays a link, and keeps no other one from opening.
#[test]
fn edit_opens_the_addresses_beside_a_link_labelled_with_its_host() {
    let labelled = Inline::Link {
        url: "http://example.com".into(),
        text: Some("example.com".into()),
        style: Style::default(),
    };
    let bare = Inline::Link {
        url: "https://foo.com/a".into(),
        text: None,
        style: Style::default(),
    };
    let sent = blocks_json(&doc(vec![labelled.clone(), t(" and "), bare]));
    let back = edit_doc(&[sent[0].clone()], "");
    assert_eq!(back, doc(vec![labelled, t(" and https://foo.com/a")]));
}

/// A `www.` link that sending would not find again stays a link; the others still open.
#[test]
fn edit_opens_the_addresses_beside_a_www_link_with_text_against_it() {
    let www = Inline::Link {
        url: "http://www.e.com".into(),
        text: Some("www.e.com".into()),
        style: Style::default(),
    };
    let bare = Inline::Link {
        url: "https://foo.com/a".into(),
        text: None,
        style: Style::default(),
    };
    let sent = blocks_json(&doc(vec![www.clone(), t("'s docs: "), bare]));
    let back = edit_doc(&[sent[0].clone()], "");
    assert_eq!(back, doc(vec![www, t("'s docs: https://foo.com/a")]));
    assert_eq!(blocks_json(&back), sent);
}

/// A stored message with a `www.` address as plain text, from before sending linked it.
#[test]
fn edit_opens_the_addresses_beside_an_unlinked_www_one() {
    let url = "https://foo.com/a";
    let bare = json!({"type": "link", "url": url});
    for (stored, typed) in [
        (
            json!([text("www.e.com and "), bare]),
            format!("www.e.com and {url}"),
        ),
        (
            json!([bare, text(" and www.e.com")]),
            format!("{url} and www.e.com"),
        ),
    ] {
        let back = edit_doc(&[rich(stored)[0].clone()], "");
        assert_eq!(back, doc(vec![t(&typed)]));
    }
}
