//! The Sent tab: your messages from the search, and those sent in this run.

use crate::sync_support::*;
use slack_core::*;
use std::sync::mpsc::Receiver;

const SENT: ViewKind = ViewKind::Drafts(DraftsTab::Sent);
/// "from:me" as the search sends it.
const MINE_QUERY: &str = "from:<@U0>";
const OLD: &str = "1600000000.000100";
const OLDER: &str = "1500000000.000100";

fn list(v: &ViewState) -> Option<&SentList> {
    v.view.as_ref().and_then(|d| d.sent())
}

fn texts_of(v: &ViewState) -> Vec<String> {
    let rows = list(v).map_or(&[][..], |l| &l.rows);
    let text = |s: &SearchSpan| match &s.span {
        Span::Text { text, .. } => text.clone(),
        other => format!("{other:?}"),
    };
    rows.iter()
        .map(|r| r.spans.iter().map(text).collect())
        .collect()
}

fn ready_state(v: &ViewState) -> bool {
    v.view
        .as_ref()
        .is_some_and(|d| d.state == ViewStatus::Ready)
}

fn found(ts: &str, text: &str) -> slack_api::SearchMatch {
    search_match("C1", ts, "U0", text)
}

/// Two pages: the second repeats the first's last match.
fn two_pages(f: &mut Fake) {
    for (page, matches) in [
        (1, vec![found(OLD, "one")]),
        (2, vec![found(OLD, "one"), found(OLDER, "two")]),
    ] {
        f.search_pages
            .insert((MINE_QUERY.into(), page), search_page(matches, 40, page));
    }
}

fn open_sent(f: Fake) -> (Core, Receiver<()>) {
    let (core, rx) = ready(f);
    core.send(Command::OpenView(SENT));
    (core, rx)
}

fn more(core: &Core) {
    core.send(Command::Drafts(DraftsCommand::LoadMoreSent));
}

#[test]
fn sent_pages_dedupe_and_stop_at_the_end() {
    let mut f = fake(AuthResult::Ok);
    two_pages(&mut f);
    let calls = f.search_calls.clone();
    let (core, rx) = open_sent(f);
    let v = wait_for(&core, &rx, ready_state);
    assert_eq!(texts_of(&v), ["one"]);
    assert!(list(&v).unwrap().more);
    more(&core);
    let v = wait_for(&core, &rx, |v| texts_of(v).len() == 2);
    assert_eq!(texts_of(&v), ["one", "two"]);
    assert!(!list(&v).unwrap().more && !list(&v).unwrap().loading_more);
    more(&core);
    settle(&core, &rx);
    assert_eq!(
        *calls.lock().unwrap(),
        [format!("{MINE_QUERY}|1"), format!("{MINE_QUERY}|2")]
    );
}

#[test]
fn a_failed_second_page_keeps_rows_and_retries() {
    let mut f = fake(AuthResult::Ok);
    two_pages(&mut f);
    f.search_fail_once
        .lock()
        .unwrap()
        .insert(format!("{MINE_QUERY}|2"));
    let (core, rx) = open_sent(f);
    wait_for(&core, &rx, ready_state);
    more(&core);
    let v = wait_for(&core, &rx, |v| {
        list(v).is_some_and(|l| l.more_error.is_some())
    });
    assert_eq!(texts_of(&v), ["one"]);
    assert!(ready_state(&v));
    core.send(Command::Drafts(DraftsCommand::RetrySent));
    let v = wait_for(&core, &rx, |v| texts_of(v).len() == 2);
    assert_eq!(list(&v).unwrap().more_error, None);
}

#[test]
fn a_failed_first_page_retries() {
    let mut f = fake(AuthResult::Ok);
    two_pages(&mut f);
    f.search_fail_once
        .lock()
        .unwrap()
        .insert(format!("{MINE_QUERY}|1"));
    let (core, rx) = open_sent(f);
    wait_for(&core, &rx, |v| {
        v.view
            .as_ref()
            .is_some_and(|d| matches!(d.state, ViewStatus::Error(_)))
    });
    core.send(Command::Drafts(DraftsCommand::RetrySent));
    let v = wait_for(&core, &rx, ready_state);
    assert_eq!(texts_of(&v), ["one"]);
}

#[test]
fn a_message_sent_now_is_in_front_once() {
    let mut f = fake(AuthResult::Ok);
    two_pages(&mut f);
    let (core, rx) = ready(f);
    core.send(send("C1", "just now"));
    core.send(Command::OpenView(SENT));
    let v = wait_for(&core, &rx, |v| texts_of(v) == ["just now", "one"]);
    assert_eq!(list(&v).unwrap().rows[0].channel_label, "#general");

    // The search lists it now.
    let mut f = fake(AuthResult::Ok);
    let listed = vec![found(&posted_ts(0), "just now"), found(OLD, "one")];
    f.search_pages
        .insert((MINE_QUERY.into(), 1), search_page(listed, 2, 1));
    let (core, rx) = ready(f);
    core.send(send("C1", "just now"));
    core.send(Command::OpenView(SENT));
    let v = wait_for(&core, &rx, |v| ready_state(v) && texts_of(v).len() >= 2);
    assert_eq!(texts_of(&v), ["just now", "one"]);
}

#[test]
fn a_file_without_text_is_named() {
    let mut f = fake(AuthResult::Ok);
    let mut file = found(OLD, "");
    file.files = vec!["plan_v2.pdf".into(), "notes.txt".into()];
    f.search_pages
        .insert((MINE_QUERY.into(), 1), search_page(vec![file], 1, 1));
    let (core, rx) = open_sent(f);
    let v = wait_for(&core, &rx, ready_state);
    assert_eq!(texts_of(&v), ["plan_v2.pdf, notes.txt"]);
}
