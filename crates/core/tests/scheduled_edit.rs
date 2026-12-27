//! Editing a scheduled message's text (#41): the new one is scheduled first at the same time,
//! the old one deleted after, so a failure leaves a duplicate, never a loss. Fake source, paused
//! tokio time, no network.

mod pins_support;

use chrono::{Duration, TimeZone, Utc};
use pins_support::*;
use slack_api::ScheduledMessage;
use slack_core::*;
use std::sync::atomic::Ordering;

const THREAD: &str = "1700000000.000100";

/// Tomorrow 9:00 UTC (the fake runs in UTC).
fn tomorrow_nine() -> i64 {
    let d = Utc::now().date_naive() + Duration::days(1);
    Utc.from_utc_datetime(&d.and_hms_opt(9, 0, 0).unwrap())
        .timestamp()
}

/// The scheduled calls so far, without list reads.
fn writes(r: &Run) -> Vec<String> {
    let log = r.s.sched_log.lock().unwrap();
    log.iter().filter(|l| *l != "list").cloned().collect()
}

fn rows(v: &ViewState) -> Vec<ScheduledRow> {
    v.view
        .as_ref()
        .and_then(|d| d.scheduled())
        .map(|s| s.rows.clone())
        .unwrap_or_default()
}

/// Where the last edit stands: (old id, attempt, outcome).
fn edit_status(v: &ViewState) -> Option<(String, u64, EditOutcome)> {
    let e = v.view.as_ref()?.scheduled()?.edit.clone()?;
    Some((e.id, e.seq, e.outcome))
}

fn edit(id: &str, text: &str) -> Command {
    Command::Scheduled(ScheduledCommand::EditScheduled {
        id: id.into(),
        doc: Doc::from_mrkdwn(text),
    })
}

/// A core with one top-level scheduled message `Qold` in C1, the Scheduled view open.
async fn with_old(s: Shared) -> Run {
    with_qold(s, true).await
}

/// As [`with_old`]; `known`: the cache recorded it as top level, else it holds no row for it
/// (scheduled elsewhere, or the cache was dropped).
async fn with_qold(s: Shared, known: bool) -> Run {
    *s.scheduled.lock().unwrap() = vec![ScheduledMessage {
        id: "Qold".into(),
        channel: "C1".into(),
        post_at: tomorrow_nine(),
        text: "old *text*".into(),
        blocks: Vec::new(),
    }];
    let store = slack_store::Store::open_in_memory().unwrap();
    if known {
        store.put_scheduled_thread("Qold", "C1", "").unwrap();
    }
    let r = start_with(s, store).await;
    r.send(Command::OpenView(ViewKind::Scheduled));
    r.until(|v| rows(v).len() == 1).await;
    r
}

#[tokio::test(start_paused = true)]
async fn scheduled_edit_without_thread_info_refuses() {
    let r = with_qold(Shared::plain(), false).await;
    let before = rows(&r.core.view());
    r.send(edit("Qold", "new text"));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Edit this scheduled message in Slack"
    );
    // Nothing scheduled or deleted; the editor gets its answer and keeps the text.
    assert!(writes(&r).is_empty());
    assert_eq!(rows(&v), before);
    assert_eq!(
        edit_status(&v),
        Some(("Qold".into(), 1, EditOutcome::Failed))
    );
}

#[tokio::test(start_paused = true)]
async fn unknown_thread_scheduled_row_is_not_editable() {
    let r = with_qold(Shared::plain(), false).await;
    assert!(!rows(&r.core.view())[0].editable);
    let r = with_old(Shared::plain()).await;
    assert!(rows(&r.core.view())[0].editable);
}

#[tokio::test(start_paused = true)]
async fn scheduled_edit_known_top_level_still_works() {
    let r = with_old(Shared::plain()).await;
    r.send(edit("Qold", "new text"));
    let v = r
        .until(|v| {
            v.toast
                .as_ref()
                .is_some_and(|t| t.text == "Scheduled message updated")
        })
        .await;
    assert_eq!(writes(&r), ["blocks C1", "delete Qold"]);
    let sent = r.s.sched_blocks.lock().unwrap().clone();
    assert_eq!(sent[0].2, None);
    assert_eq!(
        edit_status(&v),
        Some(("Qold".into(), 1, EditOutcome::Replaced))
    );
    // The new one is known as top level too.
    r.send(edit("Qblocks1", "again"));
    r.until(|v| edit_status(v).is_some_and(|e| e.0 == "Qblocks1" && e.2 == EditOutcome::Replaced))
        .await;
    assert_eq!(r.s.sched_blocks.lock().unwrap()[1].2, None);
}

#[tokio::test(start_paused = true)]
async fn edit_scheduled_replaces_message() {
    let r = start(Shared::plain()).await;
    r.send(Command::OpenView(ViewKind::Scheduled));
    r.send(Command::Scheduled(ScheduledCommand::Schedule {
        channel: "C1".into(),
        thread_ts: Some(THREAD.into()),
        text: "first".into(),
        post_at: tomorrow_nine(),
    }));
    let v = r.until(|v| rows(v).len() == 1).await;
    let old = rows(&v)[0].clone();
    assert!(old.editable, "scheduled here: its thread is known");
    // The editor starts from what is scheduled.
    assert_eq!(old.edit_doc, Doc::from_mrkdwn("first"));
    r.settle().await;
    r.send(edit(&old.id, "second *take*"));
    let v = r
        .until(|v| {
            v.toast
                .as_ref()
                .is_some_and(|t| t.text == "Scheduled message updated")
        })
        .await;
    // Scheduled first, at the same time, in the same thread; deleted after.
    assert_eq!(
        writes(&r),
        [
            "schedule C1 first",
            "blocks C1",
            &format!("delete {}", old.id)
        ]
    );
    let sent = r.s.sched_blocks.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "C1");
    assert_eq!(sent[0].2.as_deref(), Some(THREAD));
    let listed = r.s.scheduled.lock().unwrap().clone();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].post_at, tomorrow_nine());
    // The list shows the new id and text.
    let now = rows(&v);
    assert_eq!(now.len(), 1);
    assert_eq!(now[0].id, "Qblocks1");
    assert_ne!(now[0].id, old.id);
    assert_eq!(now[0].edit_doc, Doc::from_mrkdwn("second *take*"));
    assert!(
        now[0]
            .spans
            .iter()
            .any(|s| matches!(s, Span::Text { text, style } if text == "take" && style.bold))
    );
    // A reload keeps it, and its thread stays for a later change.
    r.send(Command::Scheduled(ScheduledCommand::LoadScheduled));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(rows(&v)[0].id, "Qblocks1");
    r.send(Command::Scheduled(ScheduledCommand::Reschedule {
        channel: "C1".into(),
        id: "Qblocks1".into(),
        post_at: tomorrow_nine() + 3600,
    }));
    r.until(|v| {
        v.toast
            .as_ref()
            .is_some_and(|t| t.text.starts_with("Message rescheduled"))
    })
    .await;
    let sent = r.s.sched_blocks.lock().unwrap().clone();
    assert_eq!(sent.last().unwrap().2.as_deref(), Some(THREAD));
}

#[tokio::test(start_paused = true)]
async fn edit_scheduled_failure_keeps_old_and_errors() {
    let s = Shared::plain();
    *s.sched_error.lock().unwrap() = Some("restricted_too_many");
    let r = with_old(s).await;
    let before = rows(&r.core.view());
    assert_eq!(before[0].edit_doc, Doc::from_mrkdwn("old *text*"));
    r.send(edit("Qold", "new text"));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Too many scheduled messages in this conversation."
    );
    // Nothing deleted, the old one still listed as it was.
    assert_eq!(writes(&r), ["blocks C1"]);
    assert_eq!(rows(&v), before);
    assert_eq!(
        edit_status(&v),
        Some(("Qold".into(), 1, EditOutcome::Failed))
    );
    // Slack may have scheduled it: the list is read again.
    let lists = || {
        r.s.sched_log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| *l == "list")
            .count()
    };
    let read = lists();
    *r.s.sched_error.lock().unwrap() = Some("internal_error");
    r.send(edit("Qold", "new text"));
    let twice = |t: &Toast| t.text.contains("may be scheduled twice");
    let v = r.until(|v| v.toast.as_ref().is_some_and(twice)).await;
    r.settle().await;
    assert_eq!(lists(), read + 1);
    assert_eq!(rows(&v), before);
    // A blank edit and an unknown id send nothing.
    r.send(edit("Qold", "  "));
    r.send(edit("Qgone", "x"));
    r.settle().await;
    assert_eq!(writes(&r).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn edit_scheduled_delete_failure_keeps_both_and_errors() {
    let s = Shared::plain();
    s.sched_delete_fail.store(true, Ordering::SeqCst);
    let r = with_old(s).await;
    r.send(edit("Qold", "new text"));
    let v = r
        .until(|v| v.toast.as_ref().is_some_and(|t| t.text.contains("still")))
        .await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Saved, but the earlier version is still scheduled. Delete it to avoid sending both."
    );
    assert_eq!(writes(&r), ["blocks C1", "delete Qold"]);
    // The editor closes: the new version is scheduled.
    assert_eq!(
        edit_status(&v),
        Some(("Qold".into(), 1, EditOutcome::Replaced))
    );
    // A duplicate, never a loss: both listed, also after a reload.
    let ids = |v: &ViewState| {
        let mut ids: Vec<String> = rows(v).into_iter().map(|r| r.id).collect();
        ids.sort();
        ids
    };
    assert_eq!(ids(&v), ["Qblocks1", "Qold"]);
    r.send(Command::Scheduled(ScheduledCommand::LoadScheduled));
    r.settle().await;
    assert_eq!(ids(&r.core.view()), ["Qblocks1", "Qold"]);
}

#[tokio::test(start_paused = true)]
async fn edit_failure_reaches_a_cached_view() {
    let s = Shared::plain();
    s.sched_hold.store(true, Ordering::SeqCst);
    let r = with_old(s).await;
    r.send(edit("Qold", "new text"));
    r.settle().await;
    // A view is built while the call is in flight.
    r.send(Command::ShowToast {
        text: "ping".into(),
    });
    r.until(|v| edit_status(v).is_some_and(|e| e.2 == EditOutcome::Saving))
        .await;
    *r.s.sched_error.lock().unwrap() = Some("internal_error");
    r.s.sched_release.notify_one();
    let v = r
        .until(|v| v.toast.as_ref().is_some_and(|t| t.text.contains("twice")))
        .await;
    assert_eq!(
        edit_status(&v),
        Some(("Qold".into(), 1, EditOutcome::Failed))
    );
}
