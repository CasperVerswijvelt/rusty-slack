//! `+:emoji:` in the channel's box: a target only when the newest message is known.

use crate::realtime_support::*;
use slack_core::{PlusTarget, plus_target};

fn target(v: &ViewState) -> PlusTarget {
    plus_target(v, false, "tada")
}

fn at(channel: &str, ts: &str) -> PlusTarget {
    PlusTarget::Message {
        channel: channel.into(),
        ts: ts.into(),
        already: false,
    }
}

fn join(ts: &str) -> slack_api::Message {
    let mut line = msg(ts, "U2", "has joined the channel");
    line.subtype = Some("channel_join".into());
    line
}

#[tokio::test(start_paused = true)]
async fn a_join_after_a_jump_is_no_target() {
    let (mut f, gw) = fake();
    f.older.insert(
        ("C1".into(), B.into()),
        page(&[(A, "U1", "one"), (B, "U2", "two")], false),
    );
    f.older.insert(
        ("C1".into(), String::new()),
        page(&[(C, "U1", "three")], true),
    );
    let r = start(f, gw).await;
    r.send(Command::JumpToMessage {
        channel: "C1".into(),
        ts: B.into(),
        thread_ts: None,
    });
    let v = r
        .until(|v| v.selected.as_deref() == Some("C1") && v.messages.len() == 3)
        .await;
    assert!(v.has_newer);
    assert_eq!(target(&v), PlusTarget::Unknown);

    r.event(new_message("C1", join(E)));
    r.settle().await;
    assert_eq!(target(&r.core.view()), PlusTarget::Unknown);
}

#[tokio::test(start_paused = true)]
async fn cached_rows_are_no_target_until_the_latest_page_arrives() {
    let (f, gw) = fake();
    let gate = f.history_gate.clone();
    let history = f.history.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.open("D1", 1).await;
    history.lock().unwrap().insert(
        "C1".into(),
        page(
            &[(A, "U1", "one"), (B, "U2", "two"), (C, "U1", "three")],
            false,
        ),
    );
    hold(&gate);
    let v = r.open("C1", 2).await;
    assert_eq!(target(&v), PlusTarget::Unknown);
    release(&gate);
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(target(&v), at("C1", C));

    // A reconnect fetches the open channel again: it stays ready.
    reconnect(&r).await;
    r.settle().await;
    assert_eq!(target(&r.core.view()), at("C1", C));
}

#[tokio::test(start_paused = true)]
async fn no_rows_before_the_latest_page_are_no_target() {
    let (f, gw) = fake();
    let gate = f.history_gate.clone();
    let mut newest = page(&[(A, "U1", "one"), (B, "U2", "two")], false);
    newest.messages.insert(0, join(C));
    f.history.lock().unwrap().insert("C1".into(), newest);
    let r = start(f, gw).await;
    hold(&gate);
    let v = r.open("C1", 0).await;
    assert_eq!(target(&v), PlusTarget::Unknown);
    release(&gate);
    let v = r.until(|v| !v.messages.is_empty()).await;
    assert_eq!(target(&v), at("C1", B), "the join is passed over");

    // Its latest page is really empty: the text is sent.
    let v = r.open("C2", 0).await;
    let v = match target(&v) {
        PlusTarget::Unknown => r.until(|v| target(v) != PlusTarget::Unknown).await,
        _ => v,
    };
    assert_eq!(target(&v), PlusTarget::Nothing);
}

/// A newest page of join lines alone, at [`C`]; `more`: Slack has older messages.
fn joins_only(f: &Fake, more: bool) {
    let mut newest = page(&[], more);
    newest.messages.push(join(C));
    f.history.lock().unwrap().insert("C1".into(), newest);
}

#[tokio::test(start_paused = true)]
async fn only_joins_with_older_messages_asks_for_them_and_then_reacts() {
    let (mut f, gw) = fake();
    joins_only(&f, true);
    f.older.insert(
        ("C1".into(), C.into()),
        page(&[(A, "U1", "one"), (B, "U2", "two")], false),
    );
    let r = start(f, gw).await;
    let v = r.open("C1", 1).await;
    let v = match v.latest_known {
        true => v,
        false => r.until(|v| v.latest_known).await,
    };
    assert_eq!(target(&v), PlusTarget::Older { ask: true });
    let mut loading = (*v).clone();
    loading.older.loading = true;
    assert_eq!(target(&loading), PlusTarget::Older { ask: false });

    r.send(Command::LoadOlder);
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(target(&v), at("C1", B));
}

#[tokio::test(start_paused = true)]
async fn only_joins_and_nothing_older_is_no_message() {
    let (f, gw) = fake();
    joins_only(&f, false);
    let r = start(f, gw).await;
    let v = r.open("C1", 1).await;
    let v = match v.latest_known {
        true => v,
        false => r.until(|v| v.latest_known).await,
    };
    assert_eq!(target(&v), PlusTarget::Nothing);
}

#[tokio::test(start_paused = true)]
async fn a_join_above_a_message_is_passed_over() {
    let (f, gw) = fake();
    let mut newest = page(&[(A, "U1", "one"), (B, "U2", "two")], true);
    newest.messages.insert(0, join(C));
    f.history.lock().unwrap().insert("C1".into(), newest);
    let r = start(f, gw).await;
    let v = r.open("C1", 3).await;
    let v = match v.latest_known {
        true => v,
        false => r.until(|v| v.latest_known).await,
    };
    assert_eq!(target(&v), at("C1", B));
}
