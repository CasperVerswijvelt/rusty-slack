use super::rereads::{JOIN, MINUTE};
use super::*;

#[tokio::test(start_paused = true)]
async fn saved_set_loaded_flag_follows_the_load() {
    let s = Shared::default();
    s.hold_list.store(true, Ordering::SeqCst);
    *s.saved.lock().unwrap() = vec![saved(T1, now(), None, None)];
    let r = start_with(s, MediaOptions::default()).await;
    assert!(!r.core.view().saved_loaded);
    r.s.release_list.notify_one();
    r.until(|v| v.saved_loaded).await;

    let s = Shared::default();
    s.fail_list.store(true, Ordering::SeqCst);
    let r = start_with(s, MediaOptions::default()).await;
    r.until(|v| v.saved_loaded).await;
}

/// A list answer that crossed a local write is stale and asks again: not the end of the load.
#[tokio::test(start_paused = true)]
async fn stale_saved_answer_does_not_set_loaded() {
    let s = Shared::default();
    s.hold_list.store(true, Ordering::SeqCst);
    let r = start_with(s, MediaOptions::default()).await;
    r.open_general().await;
    r.send(Command::SaveMessage {
        channel: "C1".into(),
        ts: T1.into(),
    });
    r.until(|v| row_saved(v, T1) == Some(true)).await;
    r.s.release_list.notify_one();
    r.settle().await;
    assert!(!r.core.view().saved_loaded);
    r.s.release_list.notify_one();
    r.until(|v| v.saved_loaded).await;
}

/// Later opened while a save is on its way: the list waits for it, so the item stays.
#[tokio::test(start_paused = true)]
async fn later_opened_during_a_save_keeps_the_item() {
    for loaded in [true, false] {
        let s = Shared::default();
        s.fail_list.store(!loaded, Ordering::SeqCst);
        let r = start_with(s, MediaOptions::default()).await;
        r.s.fail_list.store(false, Ordering::SeqCst);
        r.open_general().await;
        r.s.hold_writes.store(true, Ordering::SeqCst);
        r.send(Command::SaveMessage {
            channel: "C1".into(),
            ts: T1.into(),
        });
        r.send(Command::OpenView(ViewKind::Later(LaterTab::InProgress)));
        // A reread waits for the same write.
        r.event(Event::SavedChanged);
        tokio::time::sleep(JOIN * 2).await;
        let v = r.core.view();
        assert_eq!(row_saved(&v, T1), Some(true), "loaded: {loaded}");
        assert_eq!(r.saved_reads(), 1, "no read while the write runs");
        r.s.saved.lock().unwrap().push(saved(T2, 10, None, None));
        r.s.release_write.notify_waiters();
        r.settle().await;
        let v = r.core.view();
        assert_eq!(later_ts(&v), [T1, T2]);
        assert_eq!(v.side.as_ref().unwrap().state, ViewStatus::Ready);
        assert_eq!(r.saved_reads(), 3, "the load and the reread both ran");
    }
}

/// A load dropped for a write while a list is shown is made up for by a reread.
#[tokio::test(start_paused = true)]
async fn load_crossed_by_a_save_is_read_again() {
    let r = start(vec![]).await;
    r.open_general().await;
    r.s.hold_list.store(true, Ordering::SeqCst);
    r.s.hold_writes.store(true, Ordering::SeqCst);
    r.send(Command::OpenView(ViewKind::Later(LaterTab::InProgress)));
    r.settle().await;
    r.send(Command::SaveMessage {
        channel: "C1".into(),
        ts: T1.into(),
    });
    r.settle().await;
    r.s.hold_list.store(false, Ordering::SeqCst);
    r.s.release_list.notify_one();
    r.settle().await;
    assert_eq!(later_ts(&r.core.view()), [T1]);
    r.s.saved.lock().unwrap().push(saved(T2, 10, None, None));
    r.s.release_write.notify_waiters();
    tokio::time::sleep(JOIN * 2).await;
    assert_eq!(later_ts(&r.core.view()), [T1, T2]);
    assert_eq!(r.saved_reads(), 3);
}

#[tokio::test(start_paused = true)]
async fn save_marks_row_saved_and_toasts() {
    let r = start(vec![]).await;
    let v = r.open_general().await;
    assert_eq!(row_saved(&v, T1), Some(false));
    r.send(Command::SaveMessage {
        channel: "C1".into(),
        ts: T1.into(),
    });
    let v = r
        .until(|v| row_saved(v, T1) == Some(true) && v.toast.is_some())
        .await;
    assert_eq!(v.toast.as_ref().unwrap().text, "Saved for later");
    r.settle().await;
    assert_eq!(r.writes(), [Write::Add("C1".into(), T1.into(), None)]);
    let v = r.later(1).await;
    let item = &later(&v).unwrap()[0];
    assert_eq!((item.channel.as_str(), item.ts.as_str()), ("C1", T1));
    assert_eq!(item.title, "#general");
    assert_eq!(item.message.as_ref().unwrap().author, "u1");
    assert_eq!(item.preview, "first");
    assert!(item.message.as_ref().unwrap().saved);
    assert_eq!((item.due, item.due_label.as_deref()), (None, None));
    assert!(!item.overdue && !item.completed);
}

#[tokio::test(start_paused = true)]
async fn save_failure_rolls_back() {
    let r = start(vec![]).await;
    r.s.fail_writes.store(true, Ordering::SeqCst);
    r.open_general().await;
    r.send(Command::SaveMessage {
        channel: "C1".into(),
        ts: T1.into(),
    });
    let v = r
        .until(|v| {
            v.toast.as_ref().is_some_and(|t| {
                t.text == "Couldn't save the message. Slack had a problem. Please try again."
            })
        })
        .await;
    assert_eq!(row_saved(&v, T1), Some(false));
    let v = r.later(0).await;
    assert!(later(&v).unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn unsave_clears_row() {
    let r = start(vec![saved(T3, 100, None, None), saved(T1, 50, None, None)]).await;
    r.open_general().await;
    // The saved set loads after the first sync, every page.
    r.until(|v| row_saved(v, T3) == Some(true) && row_saved(v, T1) == Some(true))
        .await;
    r.send(Command::UnsaveMessage {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row_saved(v, T3) == Some(false)).await;
    r.settle().await;
    assert_eq!(r.writes(), [Write::Delete("C1".into(), T3.into())]);
    // A failed unsave puts it back.
    r.s.fail_writes.store(true, Ordering::SeqCst);
    r.send(Command::UnsaveMessage {
        channel: "C1".into(),
        ts: T1.into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(row_saved(&v, T1), Some(true));
    r.send(Command::OpenView(ViewKind::Later(LaterTab::InProgress)));
    r.until(|v| later_ts(v) == [T1]).await;
}

#[tokio::test(start_paused = true)]
async fn later_order_due_first_then_newest() {
    let t = now();
    let r = start(vec![
        saved(T1, 10, None, None),
        saved(T2, 20, None, None),
        saved(T3, 5, Some(t + 7200), None),
        saved(R1, 1, Some(t + 3600), None),
        // Completed: not in the open list.
        saved("1700000020.000000", 30, None, Some(t - 60)),
    ])
    .await;
    let v = r.later(4).await;
    assert_eq!(later_ts(&v), [R1, T3, T2, T1]);
    // R1 is not loaded anywhere: its body came from messages.list.
    let lists = r.s.lists.lock().unwrap().clone();
    assert!(
        lists
            .iter()
            .flatten()
            .any(|(c, ts)| c == "C1" && ts.iter().any(|t| t == R1)),
        "{lists:?}"
    );
    assert_eq!(later(&v).unwrap()[0].message.as_ref().unwrap().author, "u2");
}

#[tokio::test(start_paused = true)]
async fn set_due_updates_label() {
    let r = start(vec![saved(T1, 10, None, None)]).await;
    r.later(1).await;
    let t = now();
    let due = t + 3 * 3600 + 600;
    r.send(Command::SetDue {
        channel: "C1".into(),
        ts: T1.into(),
        due: Some(due),
    });
    let v = r
        .until(|v| later(v).is_some_and(|l| l[0].due == Some(due)))
        .await;
    let item = &later(&v).unwrap()[0];
    assert_eq!(
        item.due_label.as_deref(),
        Some(due_label(t, due, chrono_tz::UTC, slack_core::HourClock::TwentyFour).as_str())
    );
    assert!(!item.overdue);
    let past = t - 2 * 3600 - 30;
    r.send(Command::SetDue {
        channel: "C1".into(),
        ts: T1.into(),
        due: Some(past),
    });
    let v = r
        .until(|v| later(v).is_some_and(|l| l[0].due == Some(past)))
        .await;
    let item = &later(&v).unwrap()[0];
    assert_eq!(item.due_label.as_deref(), Some("Overdue by 2 hours"));
    assert!(item.overdue);
    // Cleared.
    r.send(Command::SetDue {
        channel: "C1".into(),
        ts: T1.into(),
        due: None,
    });
    r.until(|v| later(v).is_some_and(|l| l[0].due.is_none() && l[0].due_label.is_none()))
        .await;
    r.settle().await;
    let updates: Vec<_> = r
        .writes()
        .into_iter()
        .map(|w| match w {
            Write::Update(_, _, SavedUpdate::Due(d)) => d,
            w => panic!("{w:?}"),
        })
        .collect();
    assert_eq!(updates, [Some(due), Some(past), None]);
    // A failure puts the old time back.
    r.s.fail_writes.store(true, Ordering::SeqCst);
    r.send(Command::SetDue {
        channel: "C1".into(),
        ts: T1.into(),
        due: Some(due),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(later(&v).unwrap()[0].due, None);
}

#[tokio::test(start_paused = true)]
async fn complete_removes_and_undo_restores() {
    let r = start(vec![saved(T1, 10, None, None), saved(T2, 20, None, None)]).await;
    r.later(2).await;
    r.send(Command::CompleteSaved {
        channel: "C1".into(),
        ts: T1.into(),
    });
    let v = r.until(|v| later_ts(v) == [T2] && v.toast.is_some()).await;
    let undo = v.toast.as_ref().unwrap().undo.clone().unwrap();
    assert_eq!(
        undo,
        Command::UncompleteSaved {
            channel: "C1".into(),
            ts: T1.into()
        }
    );
    r.settle().await;
    r.send(undo);
    r.until(|v| later_ts(v) == [T2, T1]).await;
    r.settle().await;
    assert_eq!(
        r.writes(),
        [
            Write::Update("C1".into(), T1.into(), SavedUpdate::Complete),
            Write::Update("C1".into(), T1.into(), SavedUpdate::Uncomplete),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn saved_event_from_other_device_updates_row() {
    let r = start(vec![]).await;
    r.open_general().await;
    r.s.saved.lock().unwrap().push(saved(T1, now(), None, None));
    r.event(Event::SavedChanged);
    r.until(|v| row_saved(v, T1) == Some(true)).await;
    r.later(1).await;
    // Completed elsewhere, while Later shows.
    r.s.saved.lock().unwrap()[0].date_completed = Some(now());
    r.event(Event::SavedChanged);
    tokio::time::sleep(MINUTE).await;
    let v = r.core.view();
    assert!(later_ts(&v).is_empty());
    assert_eq!(row_saved(&v, T1), Some(false));
    assert!(r.writes().is_empty());
}

/// The event carries nothing, so a partial one cannot clear a reminder.
#[tokio::test(start_paused = true)]
async fn saved_event_only_triggers_a_reread() {
    let due = Some(now() + 3600);
    let r = start(vec![saved(T1, 10, due, None)]).await;
    r.later(1).await;
    let reads = r.saved_reads();
    r.event(Event::SavedChanged);
    r.settle().await;
    assert_eq!(later(&r.core.view()).unwrap()[0].due, due);
    assert_eq!(r.saved_reads(), reads);
    tokio::time::sleep(JOIN).await;
    assert_eq!(r.saved_reads(), reads + 1);
    assert_eq!(later(&r.core.view()).unwrap()[0].due, due);
}

#[tokio::test(start_paused = true)]
async fn later_body_survives_switching_conversation() {
    let r = start(vec![saved(T2, 10, None, None)]).await;
    r.open_general().await;
    r.later(1).await;
    // The body came from the open conversation; another one opens.
    r.send(Command::OpenChannel("D1".into()));
    r.until(|v| v.selected.as_deref() == Some("D1")).await;
    // A user change builds the list again.
    let mut u1 = user("U1");
    u1.real_name = Some("Ann".into());
    r.event(Event::UserChange(u1));
    r.settle().await;
    let v = r.core.view();
    let item = &later(&v).unwrap()[0];
    assert_eq!(item.preview, "second");
}

#[tokio::test(start_paused = true)]
async fn open_saved_item_jumps() {
    let r = start(vec![saved(T2, 10, None, None)]).await;
    r.later(1).await;
    r.send(Command::OpenSavedItem {
        channel: "C1".into(),
        ts: T2.into(),
    });
    let v = r.until(|v| v.selected.as_deref() == Some("C1")).await;
    assert_eq!(v.highlight, Some(("C1".into(), T2.into())));
    // The list stays beside the conversation (D21).
    assert!(later(&v).is_some());
    assert_eq!(row_saved(&v, T2), Some(true));
}

/// A first load that fails ends the load, but the list has not arrived.
#[tokio::test(start_paused = true)]
async fn failed_first_load_is_not_the_lists_arrival() {
    let s = Shared::default();
    s.fail_list.store(true, Ordering::SeqCst);
    let r = start_with(s, MediaOptions::default()).await;
    r.until(|v| v.saved_loaded).await;
    assert!(!r.core.view().saved_arrived);
    r.s.fail_list.store(false, Ordering::SeqCst);
    r.send(Command::OpenView(ViewKind::Later(LaterTab::InProgress)));
    r.until(|v| v.saved_arrived).await;
}

/// Save, remove, save while the first is on its way: its refusal ends on what Slack has.
#[tokio::test(start_paused = true)]
async fn save_unsave_save_ends_on_the_answer_of_its_one_call() {
    for fail in [true, false] {
        let r = start(vec![]).await;
        r.open_general().await;
        r.s.hold_writes.store(true, Ordering::SeqCst);
        r.s.fail_writes.store(fail, Ordering::SeqCst);
        let (channel, ts) = ("C1".to_string(), T1.to_string());
        let save = Command::SaveMessage {
            channel: channel.clone(),
            ts: ts.clone(),
        };
        let unsave = Command::UnsaveMessage { channel, ts };
        for (cmd, saved) in [(save.clone(), true), (unsave, false), (save, true)] {
            r.send(cmd);
            r.until(|v| row_saved(v, T1) == Some(saved)).await;
        }
        r.settle().await;
        r.s.release_write.notify_waiters();
        r.settle().await;
        assert_eq!(r.writes(), [Write::Add("C1".into(), T1.into(), None)]);
        let v = r.core.view();
        assert_eq!(row_saved(&v, T1), Some(!fail));
        let toast = &v.toast.as_ref().unwrap().text;
        assert_eq!(toast.starts_with("Couldn't save"), fail, "{toast}");
    }
}

fn save(r: &Run, ts: &str) {
    r.send(Command::SaveMessage {
        channel: "C1".into(),
        ts: ts.into(),
    });
}

/// Several lost answers read the lists at most twice, and Later loads meanwhile: it shows the
/// changes still on their way.
#[tokio::test(start_paused = true)]
async fn lost_saves_share_a_read_and_do_not_block_later() {
    let r = start(vec![]).await;
    r.open_general().await;
    r.s.lose_writes.store(true, Ordering::SeqCst);
    r.s.hold_list.store(true, Ordering::SeqCst);
    let before = r.saved_reads();
    for ts in [T1, T2, T3] {
        save(&r, ts);
    }
    r.settle().await;
    assert_eq!(r.saved_reads(), before + 1, "the others wait to share one");
    // A save on its way while the list loads.
    r.s.hold_list.store(false, Ordering::SeqCst);
    r.send(Command::OpenView(ViewKind::Later(LaterTab::InProgress)));
    r.until(|v| later(v).is_some_and(|l| l.len() == 3)).await;
    r.s.release_list.notify_one();
    r.settle().await;
    let v = r.core.view();
    assert!(
        [T1, T2, T3]
            .iter()
            .all(|ts| row_saved(&v, ts) == Some(true))
    );
    let toast = &v.toast.as_ref().unwrap().text;
    assert_eq!(toast, "Saved for later");
}

/// Slack cannot be read after a lost answer: said after one try.
#[tokio::test(start_paused = true)]
async fn a_lost_save_is_read_once() {
    let r = start(vec![]).await;
    r.open_general().await;
    r.s.lose_writes.store(true, Ordering::SeqCst);
    r.s.fail_list.store(true, Ordering::SeqCst);
    let before = r.saved_reads();
    save(&r, T1);
    r.settle().await;
    let v = r.core.view();
    let toast = &v.toast.as_ref().unwrap().text;
    assert!(toast.starts_with("Slack didn't answer."), "{toast}");
    assert_eq!(r.saved_reads(), before + 1);
}
