//! What is read of the parts of a message this client does not draw: their words. No network.

use serde_json::{Value, json};
use slack_api::{Block, BlockText, ContextElement, Message, SearchPage};

fn message(v: Value) -> Message {
    let mut v = v;
    v["ts"] = "1.000100".into();
    serde_json::from_value(v).unwrap()
}

fn block(v: Value) -> Block {
    let m = message(json!({"blocks": [v]}));
    m.blocks.unwrap().pop().unwrap()
}

/// The words of a block that is drawn as text.
fn words(v: Value) -> String {
    match block(v.clone()) {
        Block::Section { text: Some(t), .. } => t.text,
        Block::Table(t) => t.words,
        other => panic!("{v}: {other:?}"),
    }
}

#[test]
fn unknown_blocks_keep_their_words() {
    for (v, want) in [
        (
            json!({"type": "table", "rows": [
                [{"type": "raw_text", "text": "Name"}, {"type": "raw_text", "text": "Size"}],
                [{"type": "rich_text", "elements": [{"type": "rich_text_section", "elements": [
                    {"type": "text", "text": "a <b>"}, {"type": "user", "user_id": "U1"},
                ]}]}, {"type": "raw_number", "value": 3}],
            ]}),
            "Name | Size\na &lt;b&gt;<@U1> | 3",
        ),
        (
            json!({"type": "video", "title": {"type": "plain_text", "text": "Demo"},
                "title_url": "https://e.com/v", "video_url": "https://e.com/embed",
                "description": {"type": "plain_text", "text": "Two minutes"}, "alt_text": "x"}),
            "<https://e.com/v|Demo>\nTwo minutes",
        ),
        (
            json!({"type": "call", "call_id": "R1", "call": {"v1": {
                "name": "Standup", "join_url": "https://e.com/j"}}}),
            "<https://e.com/j|Standup>",
        ),
        (
            json!({"type": "input", "label": {"type": "plain_text", "text": "Your name"},
                "element": {"type": "plain_text_input", "action_id": "a1"}}),
            "Your name",
        ),
        (
            json!({"type": "image", "alt_text": "A graph", "title": {"type": "plain_text",
                "text": "Load"}, "slack_file": {"id": "F1"}}),
            "Load",
        ),
        (json!({"type": "image", "alt_text": "A graph"}), "A graph"),
        (
            json!({"type": "future", "block_id": "b1", "elements": [
                {"type": "deep", "text": {"type": "mrkdwn", "text": "*one*"}},
                {"type": "deep", "fallback": "two"}]}),
            "*one*\ntwo",
        ),
    ] {
        assert_eq!(words(v), want);
    }
    // Markdown is not mrkdwn: as written.
    assert!(matches!(
        block(json!({"type": "markdown", "text": "# Title\n**bold**"})),
        Block::Section { text: Some(BlockText { text, mrkdwn: false, .. }), .. }
            if text == "# Title\n**bold**"
    ));
    // Nothing known to be words is not shown.
    for v in [
        json!({"type": "file", "external_id": "E1", "source": "remote"}),
        json!({"type": "future", "secret": "x", "data": {"id": "U1"}}),
        json!(null),
    ] {
        assert_eq!(block(v), Block::Other);
    }
}

#[test]
fn a_block_nested_without_end_is_read_to_a_limit() {
    let mut v = json!({"type": "future", "text": "bottom"});
    for _ in 0..100 {
        v = json!({"type": "future", "elements": [v]});
    }
    assert_eq!(block(v), Block::Other);
}

#[test]
fn context_elements_keep_their_words() {
    let Block::Context { elements } = block(json!({"type": "context", "elements": [
        {"type": "image", "alt_text": "Logo"},
        {"type": "future", "text": "soon"},
        {"type": "future"},
    ]})) else {
        panic!("a context block");
    };
    let text = |t: &str| {
        ContextElement::Text(BlockText {
            text: t.into(),
            mrkdwn: true,
            emoji: true,
        })
    };
    assert_eq!(elements, [text("Logo"), text("soon")]);
}

#[test]
fn rich_text_beside_other_blocks_keeps_its_place() {
    let rich = json!({"type": "rich_text", "elements": [
        {"type": "rich_text_section", "elements": [{"type": "text", "text": "hi"}]}]});
    let blocks = |list: Value| {
        message(json!({"text": "hi", "blocks": list}))
            .blocks
            .unwrap()
    };
    assert!(blocks(json!([rich])).is_empty());
    let both = blocks(json!([{"type": "divider"}, rich]));
    assert!(matches!(both[..], [Block::Divider, Block::RichText(_)]));
}

#[test]
fn every_message_of_a_forward_is_read() {
    let part = |t: &str| {
        json!({"message": {"blocks": [{"type": "section",
        "text": {"type": "mrkdwn", "text": t}}]}})
    };
    let m = message(json!({"attachments": [{
        "is_share": true, "fallback": "[no preview available]",
        "message_blocks": [part("one"), part("two")],
        "files": [{"id": "F1", "name": "a.pdf"}],
    }]}));
    let a = &m.attachments.unwrap()[0];
    assert_eq!(a.message_blocks.len(), 2);
    assert_eq!(a.files.len(), 1);
    assert_eq!(a.fallback, None);
}

#[test]
fn a_message_names_its_sender() {
    let sender = |v: Value| message(v).sender;
    let person = json!({"display_name": "", "real_name": "Ana Ode", "name": "ana"});
    assert_eq!(
        sender(json!({"bot_id": "B1", "bot_profile": {"id": "B1", "name": "Deploys"}})),
        Some("Deploys".into())
    );
    assert_eq!(
        sender(json!({"user": "U1", "user_team": "T2", "user_profile": person})),
        Some("Ana Ode".into())
    );
    assert_eq!(sender(json!({"user": "U1"})), None);
}

#[test]
fn files_that_cannot_be_seen_are_kept() {
    let m = message(json!({"files": [
        {"id": "F1", "mode": "tombstone"},
        {"id": "F2", "mode": "hidden_by_limit"},
        {"id": "F3", "file_access": "access_denied"},
    ]}));
    assert!(m.files_deleted);
    let files = m.files.unwrap();
    assert_eq!(files[0].mode.as_deref(), Some("hidden_by_limit"));
    assert_eq!(files[1].access.as_deref(), Some("access_denied"));
}

#[test]
fn a_search_hit_without_text_says_what_it_holds() {
    let hit = |mut m: Value| {
        m["ts"] = "1.000100".into();
        m["channel"] = json!({"id": "C1", "name": "general"});
        let page = json!({"messages": {"matches": [m], "total": 1}});
        let page: SearchPage = serde_json::from_value(page).unwrap();
        page.matches[0].text.clone()
    };
    let section = json!({"type": "section", "text": {"type": "mrkdwn", "text": "*Deployed*"}});
    assert_eq!(hit(json!({"text": "", "blocks": [section]})), "*Deployed*");
    assert_eq!(
        hit(json!({"attachments": [{"title": "Build", "text": "Passed", "fallback": "x"}]})),
        "Build\nPassed"
    );
    assert_eq!(hit(json!({"text": "said", "blocks": [section]})), "said");
}
