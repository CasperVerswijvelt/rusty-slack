//! Closing a DM or group DM ([`Command::CloseConversation`]), and what brings one back.

use crate::realtime_support::*;

fn close(id: &str) -> Command {
    Command::CloseConversation { channel: id.into() }
}

fn im_close(id: &str) -> Event {
    Event::ImClose { channel: id.into() }
}

/// The recorded calls that close or open a conversation.
fn writes(calls: &Mutex<Vec<String>>) -> Vec<String> {
    let calls = calls.lock().unwrap();
    let write = |c: &&String| c.starts_with("close ") || c.starts_with("open ");
    calls.iter().filter(write).cloned().collect()
}

/// D1 with `latest`, unread or not, read up to B; the others read at B.
fn d1_counts(unread: bool, latest: &str) -> Counts {
    counts(&[
        ("C1", false, 0, B, B),
        ("C2", false, 0, B, B),
        ("D1", unread, u32::from(unread), latest, B),
        ("G1", false, 0, B, B),
    ])
}

async fn refresh(r: &Run) {
    r.send(Command::Refresh);
    r.settle().await;
}

fn unreads_bold(v: &ViewState) -> bool {
    v.top_items[0].bold
}

#[tokio::test(start_paused = true)]
async fn closing_hides_the_row_and_calls_close() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    *f.counts.lock().unwrap() = d1_counts(true, C);
    let r = start(f, gw).await;
    assert!(unreads_bold(&r.core.view()));
    r.send(close("D1"));
    let v = r.until(|v| !has_row(v, "D1")).await;
    // It stays unread, but nothing shows that any more.
    assert!(!unreads_bold(&v));
    assert_eq!(v.rail_badge().mentions, 0);
    r.settle().await;
    r.event(im_close("D1"));
    refresh(&r).await;
    let v = r.core.view();
    assert!(!has_row(&v, "D1") && has_row(&v, "G1") && v.toast.is_none());
    r.send(close("G1"));
    r.until(|v| !has_row(v, "G1")).await;
    r.settle().await;
    assert_eq!(writes(&calls), ["close D1", "close G1"]);
    let marks = calls.lock().unwrap().iter().any(|c| c.starts_with("mark"));
    assert!(!marks, "closing does not mark read");
}

#[tokio::test(start_paused = true)]
async fn mark_all_read_leaves_a_closed_dm_unread() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    *f.counts.lock().unwrap() = d1_counts(true, C);
    let r = start(f, gw).await;
    r.send(close("D1"));
    r.until(|v| !has_row(v, "D1")).await;
    r.send(Command::MarkAllRead);
    r.settle().await;
    let marks = calls.lock().unwrap().iter().any(|c| c.starts_with("mark"));
    assert!(!marks, "nothing in sight is unread");
}

#[tokio::test(start_paused = true)]
async fn closing_the_open_dm_opens_the_neighbour() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("D1", 1).await;
    r.send(close("D1"));
    let v = r
        .until(|v| v.selected.as_deref() == Some("G1") && !has_row(v, "D1"))
        .await;
    assert!(has_row(&v, "G1"));
    // Another than the open one closes: what is open stays.
    r.open("C1", 2).await;
    r.send(close("G1"));
    r.until(|v| !has_row(v, "G1")).await;
    r.settle().await;
    assert_eq!(r.core.view().selected.as_deref(), Some("C1"));
}

/// Under a pane view nothing else opens, but the closed DM is not open either.
#[tokio::test(start_paused = true)]
async fn closing_the_dm_under_a_view_deselects_it() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("D1", 1).await;
    r.send(Command::OpenView(ViewKind::Threads));
    r.until(|v| v.view.is_some()).await;
    r.send(close("D1"));
    let v = r.until(|v| !has_row(v, "D1")).await;
    r.settle().await;
    assert_eq!(v.selected, None);
    assert!(r.core.view().view.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_refused_close_brings_the_row_back_with_a_toast() {
    let (f, gw) = fake();
    f.close_fails.store(true, Ordering::SeqCst);
    let gate = f.close_gate.clone();
    let r = start(f, gw).await;
    hold(&gate);
    r.send(close("D1"));
    r.until(|v| !has_row(v, "D1")).await;
    release(&gate);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't close the conversation. Slack had a problem. Please try again."
    );
    assert!(has_row(&v, "D1"));
}

/// Twice within the time an unknown conversation's messages ask for one sync: the closed DM is
/// gone from the synced list, so each message needs a sync of its own.
#[tokio::test(start_paused = true)]
async fn a_message_brings_a_closed_dm_back() {
    let (f, gw) = fake();
    let boot = f.boot.clone();
    let r = start(f, gw).await;
    for (id, ts) in [("D1", C), ("D1", D), ("G1", C), ("G1", D)] {
        r.send(close(id));
        r.until(|v| !has_row(v, id)).await;
        refresh(&r).await;
        assert!(!has_row(&r.core.view(), id));
        // Slack opens it again with the message.
        list_open(&boot, id, true);
        r.event(new_message(id, msg(ts, "U1", "back again")));
        r.until(|v| has_row(v, id)).await;
    }
    // Still in the model, without a sync; a message from before the close changes nothing.
    r.send(close("D1"));
    r.until(|v| !has_row(v, "D1")).await;
    r.settle().await;
    r.event(new_message("D1", msg(B, "U1", "hi")));
    r.settle().await;
    assert!(!has_row(&r.core.view(), "D1"));
    r.event(new_message("D1", msg(E, "U1", "once more")));
    let v = r.until(|v| has_row(v, "D1")).await;
    assert!(row(&v, "D1").unread);
}

#[tokio::test(start_paused = true)]
async fn a_message_during_the_close_wins_over_its_answer() {
    let (f, gw) = fake();
    let (gate, calls) = (f.close_gate.clone(), f.calls.clone());
    let r = start(f, gw).await;
    hold(&gate);
    r.send(close("D1"));
    r.until(|v| !has_row(v, "D1")).await;
    r.event(new_message("D1", msg(C, "U1", "wait")));
    r.until(|v| has_row(v, "D1")).await;
    release(&gate);
    r.settle().await;
    r.event(im_close("D1"));
    r.settle().await;
    assert!(has_row(&r.core.view(), "D1"), "the echo of our close");
    refresh(&r).await;
    let v = r.core.view();
    assert!(has_row(&v, "D1") && v.toast.is_none());
    // Slack closed it after the message: it is opened there again.
    assert_eq!(writes(&calls), ["close D1", "open D1"]);
}

/// Boot still lists the DM open while the close is on its way, or read it before the answer.
#[tokio::test(start_paused = true)]
async fn a_sync_during_the_close_does_not_bring_it_back() {
    let (f, gw) = fake();
    let (gate, boot_gate) = (f.close_gate.clone(), f.boot_gate.clone());
    let r = start(f, gw).await;
    hold(&gate);
    r.send(close("D1"));
    r.until(|v| !has_row(v, "D1")).await;
    refresh(&r).await;
    assert!(!has_row(&r.core.view(), "D1"), "the close is on its way");
    r.event(Event::ImOpen {
        channel: "D1".into(),
        user: None,
    });
    r.settle().await;
    assert!(!has_row(&r.core.view(), "D1"), "an older open");
    hold(&boot_gate);
    refresh(&r).await;
    release(&gate);
    r.settle().await;
    release(&boot_gate);
    r.settle().await;
    assert!(
        !has_row(&r.core.view(), "D1"),
        "boot from before the answer"
    );
}

#[tokio::test(start_paused = true)]
async fn a_closed_unread_dm_stays_closed_after_a_sync_and_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let store = || Store::open(&path).unwrap();
    // Slack's lists after the close: D1 closed, `latest` its newest message, still unread.
    let closed = |latest| {
        let (f, gw) = fake();
        *f.counts.lock().unwrap() = d1_counts(true, latest);
        list_open(&f.boot, "D1", false);
        (f, gw)
    };
    {
        let (f, gw) = fake();
        *f.counts.lock().unwrap() = d1_counts(true, C);
        let r = start_on(store(), f, gw).await;
        r.send(close("D1"));
        r.until(|v| !has_row(v, "D1")).await;
        refresh(&r).await;
        assert!(!has_row(&r.core.view(), "D1"));
    }
    {
        let (f, gw) = closed(C);
        // The cached start, before any sync.
        hold(&f.boot_gate);
        let gate = f.boot_gate.clone();
        let n = Arc::new(Notify::new());
        let notify = n.clone();
        let core = Core::start_in_runtime(
            store(),
            f,
            chrono_tz::UTC,
            MediaOptions::default(),
            move || notify.notify_one(),
        );
        let v = core.view();
        assert!(has_row(&v, "G1") && !has_row(&v, "D1"));
        assert!(!unreads_bold(&v));
        release(&gate);
        let r = Run { core, n, gw };
        r.until(|v| v.status == Status::Ready).await;
        assert!(!has_row(&r.core.view(), "D1"));
    }
    // A message came while the app was not running.
    let (f, gw) = closed(D);
    let r = start_on(store(), f, gw).await;
    assert!(has_row(&r.core.view(), "D1"));
    drop(r);
}

/// A message that came while the live connection was down shows in the counts read after.
#[tokio::test(start_paused = true)]
async fn a_message_missed_offline_brings_it_back() {
    let (f, gw) = fake();
    let live = f.counts.clone();
    let r = start(f, gw).await;
    r.send(close("D1"));
    r.until(|v| !has_row(v, "D1")).await;
    // The sync drops it from the list; the counts after the reconnect still name it.
    refresh(&r).await;
    reconnect(&r).await;
    r.settle().await;
    assert!(!has_row(&r.core.view(), "D1"));
    *live.lock().unwrap() = d1_counts(true, C);
    reconnect(&r).await;
    r.until(|v| has_row(v, "D1")).await;
}

/// Closed before its latest message was known: one from before the close leaves it closed.
#[tokio::test(start_paused = true)]
async fn a_dm_closed_with_no_known_message_returns_for_a_new_one() {
    for (latest, back) in [(C, false), ("9999999999.000100", true)] {
        let (f, gw) = fake();
        let live = f.counts.clone();
        for c in &mut live.lock().unwrap().ims {
            c.latest = None;
        }
        let r = start(f, gw).await;
        r.send(close("D1"));
        r.until(|v| !has_row(v, "D1")).await;
        r.settle().await;
        *live.lock().unwrap() = d1_counts(true, latest);
        reconnect(&r).await;
        r.settle().await;
        assert_eq!(has_row(&r.core.view(), "D1"), back, "{latest}");
    }
}

#[tokio::test(start_paused = true)]
async fn opened_elsewhere_or_by_boot_returns() {
    let (f, gw) = fake();
    let boot = f.boot.clone();
    let r = start(f, gw).await;
    let shut = async |id: &str, echo: Event| {
        r.send(close(id));
        r.until(|v| !has_row(v, id)).await;
        r.settle().await;
        r.event(echo);
        refresh(&r).await;
        assert!(!has_row(&r.core.view(), id));
        list_open(&boot, id, true);
    };
    shut("D1", im_close("D1")).await;
    r.event(Event::ImOpen {
        channel: "D1".into(),
        user: Some("U1".into()),
    });
    r.until(|v| has_row(v, "D1")).await;
    let g1_closed = || Event::MpimClose {
        channel: "G1".into(),
    };
    shut("G1", g1_closed()).await;
    r.event(Event::MpimOpen {
        channel: "G1".into(),
    });
    r.until(|v| has_row(v, "G1")).await;
    shut("G1", g1_closed()).await;
    refresh(&r).await;
    assert!(has_row(&r.core.view(), "G1"));
    // Our echo came: the next close is someone's, and counts.
    r.event(im_close("D1"));
    r.until(|v| !has_row(v, "D1")).await;
}

#[tokio::test(start_paused = true)]
async fn opening_it_here_returns_it() {
    let (f, gw) = fake();
    let (calls, gate) = (f.calls.clone(), f.close_gate.clone());
    let r = start(f, gw).await;
    r.send(close("D1"));
    r.until(|v| !has_row(v, "D1")).await;
    r.settle().await;
    r.open("D1", 1).await;
    r.settle().await;
    // The echo of the close comes late.
    r.event(im_close("D1"));
    r.open("C1", 2).await;
    assert!(has_row(&r.core.view(), "D1"));
    refresh(&r).await;
    assert!(has_row(&r.core.view(), "D1"));
    assert_eq!(writes(&calls), ["close D1", "open D1"]);
    // Gone from the list: from the person, while the close is still on its way.
    calls.lock().unwrap().clear();
    hold(&gate);
    r.send(close("G1"));
    r.until(|v| !has_row(v, "G1")).await;
    r.send(Command::OpenDm {
        users: vec!["U1".into(), "U2".into()],
    });
    r.until(|v| v.selected.as_deref() == Some("G1")).await;
    release(&gate);
    r.open("C1", 2).await;
    refresh(&r).await;
    assert!(has_row(&r.core.view(), "G1"));
    // Slack answered the close last, so it is opened there once more.
    assert_eq!(writes(&calls), ["close G1", "open U1,U2", "open G1"]);
}

/// Gone from the list, and its members with it: a message in it opens from a search result.
#[tokio::test(start_paused = true)]
async fn opening_a_message_in_a_closed_group_dm_returns_it() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.send(close("G1"));
    r.until(|v| !has_row(v, "G1")).await;
    refresh(&r).await;
    r.send(Command::JumpToMessage {
        channel: "G1".into(),
        ts: B.into(),
        thread_ts: None,
    });
    r.until(|v| v.selected.as_deref() == Some("G1")).await;
    r.settle().await;
    assert_eq!(writes(&calls), ["close G1", "open G1"]);
    r.open("C1", 2).await;
    assert!(has_row(&r.core.view(), "G1"));
    refresh(&r).await;
    assert!(has_row(&r.core.view(), "G1"));
}

/// Opened again while a sync waits with lists from when it was closed.
#[tokio::test(start_paused = true)]
async fn a_sync_from_before_the_open_keeps_the_row() {
    let (f, gw) = fake();
    let boot_gate = f.boot_gate.clone();
    let r = start(f, gw).await;
    r.send(close("D1"));
    r.until(|v| !has_row(v, "D1")).await;
    r.settle().await;
    hold(&boot_gate);
    refresh(&r).await;
    r.open("D1", 1).await;
    r.settle().await;
    release(&boot_gate);
    r.settle().await;
    r.open("C1", 2).await;
    assert!(has_row(&r.core.view(), "D1"));
}

#[tokio::test(start_paused = true)]
async fn close_is_ignored_for_channels() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(close("C1"));
    r.send(close("nothing"));
    r.settle().await;
    let v = r.core.view();
    assert!(has_row(&v, "C1") && v.selected.as_deref() == Some("C1"));
    assert!(writes(&calls).is_empty());
}

/// The screen moves by itself while Back still looks a channel up: the lookup is over, so its
/// late answer moves nothing, and the history loses no entry.
#[tokio::test(start_paused = true)]
async fn a_back_still_looking_up_ends_when_the_shown_conversation_goes() {
    for how in ["closed", "closed elsewhere", "left"] {
        let (f, gw) = fake();
        let info = f.info_gate.clone();
        let r = start(f, gw).await;
        let gate = Arc::new(tokio::sync::Semaphore::new(1));
        *info.lock().unwrap() = Some(gate.clone());
        r.send(Command::OpenLinked {
            channel: "C9".into(),
            ts: None,
            thread_ts: None,
        });
        r.until(|v| v.selected.as_deref() == Some("C9")).await;
        let shown = if how == "left" { "C2" } else { "D1" };
        r.send(Command::OpenChannel(shown.into()));
        r.until(|v| v.selected.as_deref() == Some(shown)).await;
        r.send(Command::Back);
        r.settle().await;
        match how {
            "closed" => r.send(close(shown)),
            "closed elsewhere" => r.event(im_close(shown)),
            _ => r.send(Command::Leave {
                channel: shown.into(),
            }),
        }
        r.settle().await;
        let after = r.core.view().selected.clone().expect("something shows");
        assert_ne!(after, "C9", "{how}");
        gate.add_permits(10);
        r.settle().await;
        assert_eq!(r.core.view().selected.as_deref(), Some(&*after), "{how}");
        // Back goes through what was opened: the DM closed here is entry enough to return to.
        let mut back = vec![];
        if how == "closed" {
            back.push("D1");
        }
        back.push("C9");
        for want in back {
            r.send(Command::Back);
            r.until(|v| v.selected.as_deref() == Some(want)).await;
            r.settle().await;
        }
    }
}
