//! Messages as Slack sends them, to what is on screen.

use super::*;
use crate::mrkdwn::{Span, parse_mrkdwn};
use crate::notify::plain;
use crate::view::{MessageRow, RowContext, message_rows};
use crate::{BlockRow, ContextItem};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashSet;

mod tables;

struct Names;

impl NameLookup for Names {
    fn user(&self, id: &str) -> Option<String> {
        (id == "U1").then(|| "ana".into())
    }
    fn channel(&self, id: &str) -> Option<String> {
        (id == "C1").then(|| "general".into())
    }
}

fn record(mut m: Value) -> MessageRecord {
    m["ts"] = "1700000000.000100".into();
    if m.get("user").is_none() && m.get("bot_id").is_none() {
        m["user"] = "U1".into();
    }
    let m = serde_json::from_value(m).unwrap();
    crate::sync::records("C1", vec![m]).remove(0)
}

fn drawn(m: &MessageRecord) -> MessageRow {
    let ctx = RowContext::default();
    message_rows(std::slice::from_ref(m), &Names, chrono_tz::UTC, ctx).remove(0)
}

fn row(m: Value) -> MessageRow {
    drawn(&record(m))
}

fn text(spans: &[Span]) -> String {
    crate::spans_text(spans)
}

/// Every word on screen but the sender's name, a line per part.
fn shown(m: Value) -> Vec<String> {
    let r = row(m);
    let mut out = vec![text(&r.spans)];
    let blocks = |out: &mut Vec<String>, blocks: &[BlockRow]| {
        for b in blocks {
            match b {
                BlockRow::Section { spans, fields, .. } => {
                    out.push(text(spans));
                    out.extend(fields.iter().map(|f| text(f)));
                }
                BlockRow::Header(spans) => out.push(text(spans)),
                BlockRow::Context(items) => out.extend(items.iter().map(|i| match i {
                    ContextItem::Text(spans) => text(spans),
                    ContextItem::Image { .. } => "(image)".into(),
                })),
                BlockRow::Image { .. } => out.push("(image)".into()),
                BlockRow::Actions(_) => out.push("(buttons)".into()),
                BlockRow::Divider => {}
                BlockRow::Table(table) => out.extend(table.rows.iter().map(|r| {
                    let cells: Vec<String> = r.cells.iter().map(|c| text(c)).collect();
                    cells.join(" | ")
                })),
            }
        }
    };
    blocks(&mut out, &r.blocks);
    for a in &r.attachments {
        out.extend(a.title.iter().map(|t| t.0.clone()));
        out.push(text(&a.text));
        out.extend(a.forward.iter().map(|f| text(&f.spans)));
        blocks(&mut out, &a.blocks);
    }
    out.extend(r.files.iter().map(|f| f.name.clone()));
    out.extend(r.notes.iter().map(|n| n.to_string()));
    out.retain(|l| !l.is_empty());
    out
}

fn rich(elements: Value) -> Value {
    json!({"type": "rich_text", "elements": [
        {"type": "rich_text_section", "elements": elements}]})
}

fn words(t: &str) -> Value {
    rich(json!([{"type": "text", "text": t}]))
}

fn section(t: &str) -> Value {
    json!({"type": "section", "text": {"type": "mrkdwn", "text": t}})
}

fn line(m: Value) -> String {
    crate::stand_in::line(&record(m), &Names, &HashSet::new())
}

#[test]
fn a_message_of_only_rich_text_shows_it_everywhere() {
    let blocks = json!([rich(json!([
        {"type": "text", "text": "Ship "}, {"type": "user", "user_id": "U1"},
        {"type": "text", "text": " a < b", "style": {"bold": true}},
    ]))]);
    for text in ["", "This content can't be displayed."] {
        let m = json!({"text": text, "blocks": blocks});
        assert_eq!(shown(m.clone()), ["Ship @ana a < b"]);
        assert_eq!(line(m.clone()), "Ship @ana a < b");
        // What search, notifications and copying read.
        assert_eq!(record(m).text, "Ship <@U1> *a &lt; b*");
    }
}

#[test]
fn an_app_shows_its_rich_text_and_not_the_notification_text() {
    let m = |text: &str| json!({"bot_id": "B1", "text": text, "blocks": [words("All 14 passed")]});
    assert_eq!(shown(m("Build finished")), ["All 14 passed"]);
    // The same words in the text stay as sent.
    assert_eq!(record(m("*All 14* passed")).text, "*All 14* passed");
}

#[test]
fn an_app_keeps_its_text_when_the_rich_text_has_an_element_without_words() {
    let m = |odd: Value| {
        let theme = json!({"type": "text", "text": "Theme is "});
        shown(
            json!({"bot_id": "B1", "text": "Theme: #ff0000", "blocks": [rich(json!([theme, odd]))]}),
        )
    };
    assert_eq!(m(json!({"type": "future", "n": 1})), ["Theme: #ff0000"]);
    assert_eq!(
        m(json!({"type": "color", "value": "#00ff00"})),
        ["Theme is #00ff00"]
    );
    let nested = json!({"type": "rich_text", "elements": [{"type": "rich_text_future", "elements": [
        {"type": "text", "text": "Theme is "}, {"type": "future"}]}]});
    let m = json!({"bot_id": "B1", "text": "Theme: red", "blocks": [nested]});
    assert_eq!(shown(m), ["Theme: red"]);
}

#[test]
fn rich_text_beside_other_blocks_is_drawn_in_its_place() {
    let m = json!({"text": "fallback", "blocks": [
        section("one"), words("two"), {"type": "divider"}, section("three")]});
    assert_eq!(shown(m), ["one", "two", "three"]);
    // With only buttons beside it the text says it once.
    let m = json!({"text": "two", "blocks": [words("two"), {"type": "actions", "elements": [
        {"type": "button", "action_id": "a", "text": {"type": "plain_text", "text": "Go"}}]}]});
    assert_eq!(shown(m), ["two", "(buttons)"]);
}

#[test]
fn unknown_blocks_show_their_words() {
    let m = json!({"text": "fallback", "blocks": [
        {"type": "markdown", "text": "# Plan"},
        {"type": "table", "rows": [[{"type": "raw_text", "text": "a"},
                                    {"type": "raw_text", "text": "b"}]]},
        {"type": "video", "title": {"type": "plain_text", "text": "Demo"},
         "title_url": "https://e.com/v", "description": {"type": "plain_text", "text": "Short"}},
    ]});
    assert_eq!(shown(m), ["Plan", "a | b", "Demo Short"]);
}

#[test]
fn a_lone_markdown_block_gives_rows_and_words() {
    let m = json!({"blocks": [{"type": "markdown", "text": "# Plan\n**go** <b>"}]});
    assert_eq!(shown(m.clone()), ["Plan", "go <b>"]);
    assert_eq!(record(m).text, "Plan\n*go* &lt;b&gt;");
    // An empty one leaves the message's text.
    let m = json!({"text": "fallback", "blocks": [{"type": "markdown", "text": " "}]});
    assert_eq!(shown(m), ["fallback"]);
}

#[test]
fn a_block_nothing_is_known_of_shows_the_fallback_once() {
    let unknown = json!({"type": "future", "data": 1});
    let m = |text: &str, blocks: Value| json!({"text": text, "blocks": blocks});
    assert_eq!(shown(m("Deployed", json!([unknown]))), ["Deployed"]);
    let both = json!([section("*Deployed* to production"), unknown]);
    assert_eq!(
        shown(m(
            "Deployed to production\nSee the graph below",
            both.clone()
        )),
        ["See the graph below", "Deployed to production"]
    );
    assert_eq!(
        shown(m("Deployed to production.", both)),
        ["Deployed to production"]
    );
    // Without an unknown block the text is only for notifications.
    let known = json!([section("Deployed")]);
    assert_eq!(shown(m("Something else", known)), ["Deployed"]);
}

#[test]
fn an_attachment_shows_its_fallback_only_when_it_draws_nothing_else() {
    let m = |a: Value| json!({"text": "Look", "attachments": [a]});
    assert_eq!(
        shown(m(json!({"fallback": "Build 7"}))),
        ["Look", "Build 7"]
    );
    assert_eq!(
        shown(m(json!({"fallback": "Build 7", "text": "Passed"}))),
        ["Look", "Passed"]
    );
    assert_eq!(shown(m(json!({"fallback": "Look"}))), ["Look"]);
    assert_eq!(
        shown(m(json!({"fallback": "[no preview available]"}))),
        ["Look"]
    );
    // Without a text it is the text, once.
    let alone = json!({"text": "", "attachments": [{"fallback": "Build 7"}]});
    assert_eq!(shown(alone.clone()), ["Build 7"]);
    assert_eq!(line(alone), "Build 7");
}

#[test]
fn files_inside_an_attachment_are_named_and_linked() {
    let files = json!([{"id": "F1", "name": "plan.pdf", "permalink": "https://x.slack.com/f"},
        {"id": "F2", "mode": "hidden_by_limit"}]);
    let limit = "This file is hidden by the workspace's storage limit.";
    let forward = json!({"attachments": [{"is_share": true, "text": "see", "files": files}]});
    assert_eq!(shown(forward.clone()), [format!("see plan.pdf {limit}")]);
    let r = row(forward);
    let spans = &r.attachments[0].forward.as_ref().unwrap().spans;
    assert!(
        spans
            .iter()
            .any(|s| matches!(s, Span::Link { url, text, .. }
            if url == "https://x.slack.com/f" && text == "plan.pdf"))
    );
    let bot = json!({"attachments": [{"files": files}]});
    assert_eq!(shown(bot), [format!("plan.pdf {limit}")]);
}

#[test]
fn a_forward_shows_every_message_in_it() {
    let part = |blocks: Value| json!({"message": {"blocks": blocks}});
    let m = json!({"attachments": [{"is_share": true, "message_blocks": [
        part(json!([words("one")])),
        part(json!([section("two"), {"type": "context", "elements": [
            {"type": "mrkdwn", "text": "three"}]}])),
    ]}]});
    assert_eq!(shown(m), ["one two three"]);
    // Beside a text, only rich text says the same.
    let m = json!({"attachments": [{"is_share": true, "text": "in <#C9|ops>", "message_blocks": [
        part(json!([rich(json!([{"type": "channel", "channel_id": "C9"}]))]))]}]});
    assert_eq!(shown(m), ["in #ops"]);
    // Nothing but a fallback.
    let m = json!({"attachments": [{"is_share": true, "fallback": "ana: hi"}]});
    assert_eq!(shown(m), ["ana: hi"]);
}

#[test]
fn an_image_that_cannot_be_drawn_shows_what_it_is() {
    let image = |url: &str| json!({"type": "image", "alt_text": "A graph", "image_url": url});
    for url in ["", "data:image/png;base64,AA"] {
        let m = json!({"text": "fallback", "blocks": [image(url), section("Load")]});
        assert_eq!(shown(m), ["A graph", "Load"]);
        let context = json!({"type": "context", "elements": [image(url)]});
        assert_eq!(shown(json!({"blocks": [context]})), ["A graph"]);
    }
    let file = json!({"type": "image", "alt_text": "A graph", "slack_file":
        {"url": "https://files.slack.com/files-pri/T1-F1/a.png"}});
    assert_eq!(shown(json!({"blocks": [file]})), ["(image)"]);
    assert_eq!(line(json!({"blocks": [file]})), "A graph");
}

#[test]
fn files_that_are_gone_or_not_yours_say_so() {
    let gone = json!({"id": "F1", "mode": "tombstone"});
    let limit = json!({"id": "F2", "mode": "hidden_by_limit"});
    let denied = json!({"id": "F3", "file_access": "access_denied"});
    let missing = json!({"id": "F4", "file_access": "file_not_found"});
    let unread = json!({"id": "F5", "file_access": "check_file_info"});
    let there = json!({"id": "F6", "name": "a.pdf", "file_access": "visible"});
    let of = |files: Value| shown(json!({"text": "see", "files": files}));
    assert_eq!(of(json!([gone])), ["see", "This file was deleted."]);
    assert_eq!(of(json!([missing])), ["see", "This file was deleted."]);
    assert_eq!(
        of(json!([denied])),
        ["see", "You don't have access to this file."]
    );
    assert_eq!(
        of(json!([unread])),
        ["see", "This file can't be shown here."]
    );
    assert_eq!(
        of(json!([limit, there, limit, denied])),
        [
            "see",
            "a.pdf",
            "Some files are hidden by the workspace's storage limit.",
            "You don't have access to this file.",
        ]
    );
    let label = row(json!({"files": [limit]})).a11y_label(Default::default());
    assert!(
        label.ends_with("This file is hidden by the workspace's storage limit"),
        "{label}"
    );
}

#[test]
fn a_file_kept_elsewhere_without_an_address_says_so() {
    let files = json!([{"id": "F1", "name": "Notes", "mode": "external", "is_external": true}]);
    assert_eq!(
        row(json!({"files": files})).files[0].info,
        "Can't be opened here"
    );
}

#[test]
fn a_sender_has_a_name_and_never_an_id() {
    let author = |m: Value| row(m).author;
    let profile = json!({"display_name": "Bo", "real_name": "Bo Li"});
    for (m, want) in [
        (json!({"user": "U1"}), "ana"),
        (
            json!({"user": "U9", "user_team": "T2", "user_profile": profile}),
            "Bo",
        ),
        (json!({"user": "W9"}), "Unknown user"),
        (
            json!({"bot_id": "B9", "username": "CI", "bot_profile": {"name": "Builds"}}),
            "CI",
        ),
        (
            json!({"bot_id": "B9", "bot_profile": {"name": "Builds"}}),
            "Builds",
        ),
        (json!({"bot_id": "B9"}), "App"),
    ] {
        let mut m = m;
        m["text"] = "hi".into();
        assert_eq!(author(m), want);
    }
}

#[test]
fn a_mention_of_someone_unknown_never_shows_an_id() {
    assert_eq!(
        plain(
            "<@U9> <@U9|bo> <@U9|> <#C9> <#C9|ops> <!subteam^S9>",
            &Names
        ),
        "@Unknown user @bo @Unknown user #unknown channel #ops @group"
    );
    // The same in a pinned line and a group's name.
    let mut m = record(
        json!({"text": "hi", "reply_count": 1, "reply_users": ["U9"],
        "reactions": [{"name": "wave", "count": 1, "users": ["U9"]}]}),
    );
    m.user = Some("U9".into());
    let r = drawn(&m);
    assert_eq!(r.repliers[0].initial, "?");
    assert!(!format!("{:?}{:?}", r.reactions, r.repliers).contains("U9"));
}

#[test]
fn unknown_rich_text_shows_its_own_words() {
    let of =
        |elements: Value| shown(json!({"blocks": [{"type": "rich_text", "elements": elements}]}));
    assert_eq!(
        of(json!([{"type": "rich_text_section", "elements": [
            {"type": "text", "text": "Due "},
            {"type": "date", "timestamp": 1700000000, "format": "{date_num}", "fallback": "Tuesday"},
            {"type": "message_mention", "text": " in the plan"},
        ]}])),
        ["Due Tuesday in the plan"]
    );
    assert_eq!(
        of(json!([{"type": "rich_text_section", "elements": [
            {"type": "date", "timestamp": 1700000000, "format": "{date_num}"}]}])),
        ["2023-11-14"]
    );
    assert_eq!(
        of(json!([
            {"type": "rich_text_header", "elements": [{"type": "text", "text": "Plan"}]},
            {"type": "rich_text_list", "style": "check", "elements": [
                {"type": "rich_text_section", "elements": [{"type": "text", "text": "one"}]},
                {"type": "rich_text_section", "elements": [{"type": "text", "text": "two"}]}]},
        ])),
        ["Plan • one • two"]
    );
}

#[test]
fn an_edit_box_names_an_unknown_element_by_its_words() {
    let label = |v: Value| crate::unknown_label(&v);
    assert_eq!(
        label(json!({"type": "date", "fallback": "14 November"})).as_deref(),
        Some("14 November")
    );
    let block = json!({"type": "rich_text_header", "elements": [
        {"type": "text", "text": "a\nb"}]});
    assert_eq!(label(block).as_deref(), Some("a b"));
    assert_eq!(label(json!({"type": "future", "n": 1})), None);
    let long = label(json!({"type": "future", "text": "é".repeat(300)})).unwrap();
    assert_eq!(long.chars().count(), 81);
}

#[test]
fn a_message_with_nothing_to_show_says_so() {
    for m in [
        json!({"text": ""}),
        json!({"text": " ", "blocks": [{"type": "future"}]}),
        json!({"text": "", "attachments": [{"color": "ff0000"}]}),
    ] {
        assert_eq!(shown(m.clone()), [NOTHING]);
        assert_eq!(line(m.clone()), NOTHING);
        let label = row(m).a11y_label(Default::default());
        assert!(
            label.ends_with("This message can't be shown here"),
            "{label}"
        );
    }
    assert!(
        row(json!({"blocks": [{"type": "divider"}]}))
            .notes
            .is_empty()
    );
}

/// Counts how often a name is asked for.
struct Asked(Cell<usize>);

impl NameLookup for Asked {
    fn user(&self, _: &str) -> Option<String> {
        self.0.set(self.0.get() + 1);
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
}

/// Runs `f` with little stack, so that recursion without a limit fails.
fn on_a_small_stack(f: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().stack_size(512 * 1024);
    thread.spawn(f).unwrap().join().unwrap();
}

#[test]
fn a_message_of_40000_characters_is_read_once() {
    let long = "<@U9> some *bold* words. ".repeat(1600);
    assert_eq!(long.len(), 40_000);
    let names = Asked(Cell::new(0));
    let spans = parse_mrkdwn(&long, &names);
    assert_eq!(names.0.get(), 1600);
    assert_eq!(spans.len(), 4 * 1600);
}

#[test]
fn markers_that_never_close_stay_text() {
    on_a_small_stack(|| {
        let read = |marks: &str| {
            let names = Asked(Cell::new(0));
            let raw = format!("{}>", marks.repeat(40_000 / marks.len()));
            let spans = parse_mrkdwn(&raw, &names).len();
            assert!(names.0.get() <= 1, "{marks}");
            spans
        };
        for marks in ["<", "*a _b ~c ", "&gt;", "<@", ": a"] {
            assert!(read(marks) <= 4, "{marks}: {}", read(marks));
        }
        // These close each other, over and over.
        for marks in ["*_~", "`", ":a"] {
            assert!(read(marks) <= 40_000, "{marks}: {}", read(marks));
        }
    });
}

#[test]
fn a_code_block_of_5000_lines_is_one_block() {
    let code = "let a = 1;\n".repeat(5000);
    let block = json!({"type": "rich_text", "elements": [{"type": "rich_text_preformatted",
        "elements": [{"type": "text", "text": code.trim_end()}]}]});
    let r = row(json!({"text": "", "blocks": [block]}));
    let [Span::CodeBlock(drawn)] = &r.spans[..] else {
        panic!("{} spans", r.spans.len());
    };
    assert_eq!(drawn.lines().count(), 5000);
}

#[test]
fn a_message_of_200_attachments_draws_each() {
    let each = |n: usize| json!({"fallback": format!("build {n}"), "text": format!("run {n}")});
    let list: Vec<Value> = (0..200).map(each).collect();
    assert_eq!(row(json!({"attachments": list})).attachments.len(), 200);
}

#[test]
fn text_underlined_in_40000_places_is_drawn_whole() {
    let piece = |n: usize| json!({"type": "text", "text": "a ", "style": {"underline": n.is_multiple_of(2)}});
    let elements: Vec<Value> = (0..20_000).map(piece).collect();
    let r = row(json!({"text": "", "blocks": [rich(elements.into())]}));
    assert_eq!(
        r.spans
            .iter()
            .map(|s| match s {
                Span::Text { text, .. } => text.len(),
                _ => 0,
            })
            .sum::<usize>(),
        40_000
    );
}

#[test]
fn rich_text_nested_deep_is_read_to_a_limit() {
    on_a_small_stack(|| {
        let nested = |depth: usize| {
            let mut v = json!({"type": "rich_text_section", "elements": [
                {"type": "text", "text": "deep"}]});
            for _ in 0..depth {
                v = json!({"type": "rich_text_future", "elements": [v]});
            }
            json!({"blocks": [{"type": "rich_text", "elements": [v]}]})
        };
        assert_eq!(shown(nested(3)), ["deep"]);
        assert_eq!(shown(nested(100)), [NOTHING]);
    });
}

#[test]
fn right_to_left_text_keeps_its_order_and_is_cut_between_letters() {
    let hebrew = "\u{5e9}\u{5c1}\u{5dc}\u{5d5}\u{5dd} ".repeat(60);
    let r = row(json!({"text": hebrew}));
    let [Span::Text { text, .. }] = &r.spans[..] else {
        panic!("{:?}", r.spans);
    };
    assert_eq!(text.trim_end(), hebrew.trim_end());
    // A letter and its mark stay together in a notification.
    let short = crate::notify::truncate(&hebrew);
    let head = short.strip_suffix('…').unwrap();
    assert!(hebrew.starts_with(head));
    assert!(!hebrew[head.len()..].starts_with('\u{5c1}'));
}

#[test]
fn every_kind_of_row_is_read_with_more_than_its_author_and_time() {
    let section = json!({"type": "section", "text": {"type": "mrkdwn", "text": "Build passed"}});
    let table = json!({"type": "table", "rows": [
        [{"type": "raw_text", "text": "name"}], [{"type": "raw_text", "text": "ada"}],
    ]});
    let cases = [
        (json!({"blocks": [section]}), "Build passed"),
        (
            json!({"blocks": [table]}),
            "Table, 1 row, 1 column. name: ada",
        ),
        (
            json!({"attachments": [{"title": "Report", "text": "All green."}]}),
            "Report. All green",
        ),
        (
            json!({"attachments": [{"image_url": "https://example.com/a.png",
                "image_width": 10, "image_height": 10}]}),
            "Image",
        ),
        (
            json!({"attachments": [{"fallback": "A summary"}]}),
            "A summary",
        ),
        (
            json!({"files": [{"id": "F1", "name": "plan.pdf"}]}),
            "plan.pdf",
        ),
        (
            json!({"subtype": "me_message", "text": "waves"}),
            "ana waves",
        ),
        (
            json!({"subtype": "channel_join", "text": "<@U1> has joined"}),
            "joined",
        ),
    ];
    for (m, said) in cases {
        let r = row(m.clone());
        let label = r.a11y_label(Default::default());
        assert!(label.contains(said), "{m}: {label}");
    }
    let long = "word ".repeat(200);
    let cut = row(json!({"attachments": [{"text": long}]})).a11y_label(Default::default());
    assert!(cut.ends_with("message continues"), "{cut}");
}

#[test]
fn a_message_is_only_called_removed_when_it_was_deleted() {
    let at = |ts: &str| {
        let mut m = row(json!({"text": "x"}));
        m.ts = ts.into();
        m
    };
    let old = [at("1"), at("2"), at("3")];
    let none = HashSet::new();
    let deleted = HashSet::from(["2".to_string()]);
    let gone = |new: &[MessageRow], d| crate::message_removed(&old, new, "2", d);
    assert!(gone(&[at("1"), at("3")], &deleted));
    assert!(gone(&[], &deleted));
    assert!(!gone(&old, &deleted));
    // The list moved to another part, which may overlap the one before.
    assert!(!gone(&[at("3"), at("4")], &none));
    assert!(!gone(&[at("8"), at("9")], &none));
    assert!(!gone(&[], &none));
    // A send that failed or waits takes another ts once it is sent.
    let mut waiting = old.clone();
    waiting[1].send_state = crate::view::SendState::Pending;
    assert!(!crate::message_removed(&waiting, &[at("1")], "2", &deleted));
}

#[test]
fn a_table_or_card_after_the_text_is_told_of() {
    let label = |m: serde_json::Value| row(m).a11y_label(Default::default());
    let table = json!({"type": "table", "rows": [[{"type": "raw_text", "text": "a"}]]});
    let said = label(json!({"text": "Results:", "attachments": [{"blocks": [table]}]}));
    assert!(said.ends_with("Results: with a table"), "{said}");
    let said = label(json!({"text": "Results:", "attachments": [{"text": "All green"}]}));
    assert!(said.ends_with("Results: with an attachment"), "{said}");
}
