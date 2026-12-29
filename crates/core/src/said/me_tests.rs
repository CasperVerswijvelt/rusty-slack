//! `/me` messages, at each text maker that needs no model.

use super::*;
use crate::announce::{AnnounceCtx, announcement};
use crate::custom_emoji::CustomEmoji;
use crate::model::{Names, Users};
use crate::mrkdwn::Span;
use crate::view::{MessageRow, RowContext, message_rows};
use slack_store::{RootRecord, UserRecord};
use std::collections::HashSet;

struct Ana;

impl NameLookup for Ana {
    fn user(&self, id: &str) -> Option<String> {
        (id == "U1").then(|| "Ana".into())
    }
    fn channel(&self, id: &str) -> Option<String> {
        (id == "C1").then(|| "general".into())
    }
}

fn record(text: &str) -> MessageRecord {
    let m = serde_json::json!({
        "ts": "1700000000.000100", "user": "U1", "subtype": "me_message", "text": text,
    });
    let m = serde_json::from_value(m).unwrap();
    crate::sync::records("C1", vec![m]).remove(0)
}

fn row(text: &str) -> MessageRow {
    let m = record(text);
    let ctx = RowContext::default();
    message_rows(std::slice::from_ref(&m), &Ana, chrono_tz::UTC, ctx).remove(0)
}

fn italic(span: &Span) -> Option<bool> {
    match span {
        Span::Text { style, .. }
        | Span::Link { style, .. }
        | Span::ChannelMention { style, .. } => Some(style.italic),
        _ => None,
    }
}

#[test]
fn a_row_is_marked_and_slanted_and_keeps_its_parts() {
    let r = row("waves in <#C1> <https://example.com|here> :wave:");
    assert!(r.me);
    assert_eq!(r.author, "Ana");
    let slanted: Vec<bool> = r.spans.iter().filter_map(italic).collect();
    assert!(
        slanted.len() >= 3 && slanted.iter().all(|s| *s),
        "{:?}",
        r.spans
    );
    assert!(r.spans.iter().any(|s| matches!(s, Span::Emoji(_))));
    // Emoji alone stay a sentence.
    assert!(!row(":wave:").only_emoji);
}

#[test]
fn a_screen_reader_hears_one_sentence() {
    let r = row("waves");
    let today = chrono::NaiveDate::from_ymd_opt(2023, 11, 14).unwrap();
    assert_eq!(r.a11y_label(today), format!("{}, Ana waves", r.time_label));
}

#[test]
fn one_line_names_the_sender_without_a_colon() {
    let m = record("waves");
    let line = crate::stand_in::named_line(&m, &Ana, &HashSet::new());
    assert_eq!(line, "Ana waves");
    assert_eq!(attributed("Ana", "waves", None), "Ana: waves");
}

#[test]
fn an_announcement_says_what_they_do() {
    let mut users = Users::default();
    let ana = UserRecord {
        id: "U1".into(),
        name: "Ana".into(),
        ..Default::default()
    };
    users.insert("U1".into(), ana);
    let emoji = CustomEmoji::default();
    let names = Names::new(&users, &[], &[], &emoji, None, Default::default());
    let ctx = AnnounceCtx {
        me: "U0",
        focused: true,
        seen: Some("C1"),
        thread: None,
        names: &names,
    };
    assert_eq!(
        announcement(&record("waves"), &ctx).as_deref(),
        Some("Ana waves")
    );
}

#[test]
fn the_line_of_a_thread_parent_names_its_sender() {
    let root = RootRecord::of(&record("waves"));
    let line = crate::thread_line::preview(&root, &Ana);
    assert_eq!(line.as_deref(), Some("Ana waves"));
}

#[test]
fn a_search_result_is_slanted_and_reads_as_one_sentence() {
    let found = slack_api::SearchMatch {
        ts: "1700000000.000100".into(),
        channel_id: "C1".into(),
        channel_name: Some("general".into()),
        is_im: false,
        is_mpim: false,
        user: Some("U1".into()),
        username: None,
        text: "waves".into(),
        thread_ts: None,
        files: Vec::new(),
        me: true,
    };
    let row = crate::search_state::rows::row(&found, &Ana, &[], chrono_tz::UTC);
    assert!(row.me);
    assert_eq!(italic(&row.spans[0].span), Some(true));
    assert!(
        row.a11y_label().ends_with("Ana waves"),
        "{}",
        row.a11y_label()
    );
}
