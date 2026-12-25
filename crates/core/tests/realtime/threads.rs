//! Replies of followed threads notify: every way of following, and every reason to stay quiet.

use crate::realtime_support::*;
use slack_api::{DndInfo, ThreadSummary, ThreadsView};
use std::collections::BTreeMap;

const ROOT: &str = "1700000100.000100";

/// A thread-only reply from U2 to `ROOT`, whose parent `parent` wrote.
fn answer(ts: &str, parent: &str, text: &str) -> Message {
    Message {
        parent_user_id: Some(parent.into()),
        ..reply(ts, ROOT, "U2", text)
    }
}

async fn bodies(r: &Run) -> Vec<String> {
    r.settle().await;
    let got = r.core.take_notifications();
    got.into_iter().map(|n| n.body).collect()
}

fn subscribed(active: bool) -> Event {
    Event::ThreadSubscription {
        channel: "C2".into(),
        thread_ts: ROOT.into(),
        active,
    }
}

async fn run() -> Run {
    let (f, gw) = fake();
    start(f, gw).await
}

/// What a reply in C2 raises after `before` ran.
async fn after(before: Vec<Event>, parent: &str) -> Vec<String> {
    let r = run().await;
    for e in before {
        r.event(e);
    }
    r.settle().await;
    r.core.take_notifications();
    r.event(new_message("C2", answer(D, parent, "answer")));
    bodies(&r).await
}

#[tokio::test(start_paused = true)]
async fn an_unknown_thread_stays_silent() {
    assert_eq!(after(vec![], "U1").await, [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn your_own_parent_notifies() {
    assert_eq!(after(vec![], ME).await, ["Peer U2: answer"]);
}

#[tokio::test(start_paused = true)]
async fn your_reply_from_another_client_follows() {
    let own = new_message("C2", reply(C, ROOT, ME, "me too"));
    assert_eq!(after(vec![own], "U1").await, ["Peer U2: answer"]);
}

#[tokio::test(start_paused = true)]
async fn a_reply_you_send_follows() {
    let r = run().await;
    r.send(Command::Send {
        channel: "C2".into(),
        thread_ts: Some(ROOT.into()),
        text: "me too".into(),
        broadcast: false,
    });
    r.settle().await;
    r.event(new_message("C2", answer(D, "U1", "answer")));
    assert_eq!(bodies(&r).await, ["Peer U2: answer"]);
}

#[tokio::test(start_paused = true)]
async fn a_mention_in_the_thread_follows() {
    let at = new_message("C2", answer(C, "U1", "<@U0> look"));
    assert_eq!(after(vec![at], "U1").await, ["Peer U2: answer"]);
    let root = new_message("C2", msg(ROOT, "U1", "<@U0> look"));
    assert_eq!(after(vec![root], "U1").await, ["Peer U2: answer"]);
}

#[tokio::test(start_paused = true)]
async fn the_server_following_and_unfollowing_wins() {
    assert_eq!(
        after(vec![subscribed(true)], "U1").await,
        ["Peer U2: answer"]
    );
    // Unfollowed: not even your own thread.
    assert_eq!(after(vec![subscribed(false)], ME).await, [""; 0]);
    // Replying again follows again.
    let own = new_message("C2", reply(C, ROOT, ME, "back"));
    assert_eq!(
        after(vec![subscribed(false), own], "U1").await,
        ["Peer U2: answer"]
    );
}

fn parent(followed: bool) -> Message {
    Message {
        thread_ts: Some(ROOT.into()),
        reply_count: 1,
        subscribed: Some(followed),
        ..msg(ROOT, "U1", "question")
    }
}

#[tokio::test(start_paused = true)]
async fn a_parent_fetched_with_the_history_tells() {
    let (f, gw) = fake();
    f.history.lock().unwrap().insert(
        "C2".into(),
        HistoryPage {
            messages: vec![parent(true)],
            ..empty_page()
        },
    );
    let r = start(f, gw).await;
    r.open("C2", 1).await;
    r.open("C1", 2).await;
    r.event(new_message("C2", answer(D, "U1", "answer")));
    assert_eq!(bodies(&r).await, ["Peer U2: answer"]);
}

#[tokio::test(start_paused = true)]
async fn a_parent_fetched_with_the_replies_tells() {
    let (f, gw) = fake();
    f.threads.lock().unwrap().insert(
        ROOT.into(),
        HistoryPage {
            messages: vec![parent(true)],
            ..empty_page()
        },
    );
    let r = start(f, gw).await;
    r.send(Command::OpenThread {
        channel: "C2".into(),
        ts: ROOT.into(),
    });
    r.settle().await;
    // Its pane open, the reply would be on screen and stay quiet.
    r.send(Command::CloseThread);
    r.event(new_message("C2", answer(D, "U1", "answer")));
    assert_eq!(bodies(&r).await, ["Peer U2: answer"]);
}

/// The threads list with `ROOT` of C2 followed.
fn listed() -> ThreadsView {
    ThreadsView {
        threads: vec![ThreadSummary {
            channel: "C2".into(),
            root: parent(true),
            last_read: None,
            subscribed: true,
            latest_replies: vec![],
            unread_replies: None,
        }],
        has_more: false,
        max_ts: None,
        total_unread_replies: 0,
        new_threads_count: 0,
    }
}

fn asked(calls: &Mutex<Vec<String>>) -> usize {
    let calls = calls.lock().unwrap();
    calls.iter().filter(|c| *c == "threads").count()
}

#[tokio::test(start_paused = true)]
async fn the_threads_list_is_read_once_at_connect() {
    let (f, gw) = fake();
    *f.threads_page.lock().unwrap() = Some(listed());
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.send(Command::Refresh);
    r.settle().await;
    assert_eq!(asked(&calls), 1);
    r.event(new_message("C2", answer(D, "U1", "answer")));
    assert_eq!(bodies(&r).await, ["Peer U2: answer"]);
}

#[tokio::test(start_paused = true)]
async fn a_refused_threads_list_is_not_asked_again() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.send(Command::Refresh);
    r.settle().await;
    assert_eq!(asked(&calls), 1);
}

#[tokio::test(start_paused = true)]
async fn an_unfollowed_thread_of_a_dm_stays_silent() {
    for channel in ["D1", "G1"] {
        let unfollow = Event::ThreadSubscription {
            channel: channel.into(),
            thread_ts: ROOT.into(),
            active: false,
        };
        let r = run().await;
        r.event(new_message(channel, answer(B, "U1", "before")));
        assert_eq!(bodies(&r).await.len(), 1, "{channel}: unknown");
        r.event(unfollow);
        r.event(new_message(channel, answer(C, ME, "answer")));
        assert_eq!(bodies(&r).await, [""; 0], "{channel}: unfollowed");
        r.event(new_message(channel, answer(D, "U1", "<@U0> you")));
        assert_eq!(bodies(&r).await.len(), 1, "{channel}: a mention");
        let mut both = answer(E, "U1", "all");
        both.subtype = Some("thread_broadcast".into());
        r.event(new_message(channel, both));
        assert_eq!(bodies(&r).await.len(), 1, "{channel}: also sent");
    }
}

#[tokio::test(start_paused = true)]
async fn only_a_live_unfollow_silences_a_dm_thread() {
    for channel in ["D1", "G1"] {
        let (f, gw) = fake();
        f.history.lock().unwrap().insert(
            channel.into(),
            HistoryPage {
                messages: vec![parent(false)],
                ..empty_page()
            },
        );
        let mut list = listed();
        list.threads[0].channel = channel.into();
        list.threads[0].subscribed = false;
        *f.threads_page.lock().unwrap() = Some(list);
        let r = start(f, gw).await;
        r.open(channel, 1).await;
        r.open("C1", 2).await;
        r.send(Command::Refresh);
        r.settle().await;
        r.event(new_message(channel, answer(B, "U1", "answer")));
        assert_eq!(bodies(&r).await.len(), 1, "{channel}: only fetched");
        r.event(Event::ThreadSubscription {
            channel: channel.into(),
            thread_ts: ROOT.into(),
            active: false,
        });
        // Fetched again: the unfollow stays.
        r.open(channel, 1).await;
        r.open("C1", 2).await;
        r.event(new_message(channel, answer(C, "U1", "answer")));
        assert_eq!(bodies(&r).await, [""; 0], "{channel}: unfollowed");
    }
}

/// In a channel a fetched "not followed" still beats your own parent.
#[tokio::test(start_paused = true)]
async fn a_fetched_parent_you_do_not_follow_is_quiet_in_a_channel() {
    let (f, gw) = fake();
    f.history.lock().unwrap().insert(
        "C2".into(),
        HistoryPage {
            messages: vec![parent(false)],
            ..empty_page()
        },
    );
    let r = start(f, gw).await;
    r.open("C2", 1).await;
    r.open("C1", 2).await;
    r.event(new_message("C2", answer(D, ME, "answer")));
    assert_eq!(bodies(&r).await, [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn threads_everything_off_keeps_followed_threads_quiet() {
    let off = |value: &str| Event::PrefChange {
        name: "threads_everything".into(),
        value: value.into(),
    };
    assert_eq!(after(vec![off("false")], ME).await, [""; 0]);
    assert_eq!(after(vec![off("true")], ME).await.len(), 1);
    let r = run().await;
    r.event(off("false"));
    r.event(new_message("C2", answer(D, ME, "<@U0> you")));
    assert_eq!(bodies(&r).await.len(), 1, "a mention still does");
}

#[tokio::test(start_paused = true)]
async fn muted_dnd_and_nothing_stay_silent() {
    let (f, gw) = fake();
    f.boot.lock().unwrap().muted =
        BTreeMap::from([("muted_channels".to_string(), vec!["C2".to_string()])]);
    let r = start(f, gw).await;
    r.event(new_message("C2", answer(D, ME, "muted")));
    assert_eq!(bodies(&r).await, [""; 0]);

    let dnd = Event::DndUpdated(DndInfo {
        snooze_enabled: true,
        snooze_end: Some(4_000_000_000),
        ..Default::default()
    });
    assert_eq!(after(vec![dnd], ME).await, [""; 0]);

    for prefs in [
        r#"{"global":{"global_desktop":"nothing"}}"#,
        r#"{"channels":{"C2":{"desktop":"nothing"}}}"#,
    ] {
        let off = Event::PrefChange {
            name: "all_notifications_prefs".into(),
            value: prefs.into(),
        };
        assert_eq!(after(vec![off], ME).await, [""; 0], "{prefs}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_open_focused_thread_stays_silent() {
    let r = run().await;
    r.open("C1", 2).await;
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    });
    r.settle().await;
    let to_a = |ts: &str| Message {
        parent_user_id: Some(ME.into()),
        ..reply(ts, A, "U2", "here")
    };
    r.event(new_message("C1", to_a(C)));
    assert_eq!(bodies(&r).await, [""; 0]);
    r.send(Command::WindowFocus(false));
    r.event(new_message("C1", to_a(D)));
    assert_eq!(bodies(&r).await, ["Peer U2: here"]);
}

#[tokio::test(start_paused = true)]
async fn a_redelivered_reply_notifies_once() {
    let r = run().await;
    r.event(new_message("C2", answer(D, ME, "answer")));
    r.event(new_message("C2", answer(D, ME, "answer")));
    assert_eq!(bodies(&r).await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn channel_wide_mentions_in_a_thread_need_following() {
    for word in ["<!channel>", "<!here>", "<!everyone>"] {
        let r = run().await;
        r.event(new_message("C2", answer(C, "U1", word)));
        assert_eq!(bodies(&r).await, [""; 0], "{word}: not following");
        r.event(subscribed(true));
        r.event(new_message("C2", answer(D, "U1", word)));
        assert_eq!(bodies(&r).await.len(), 1, "{word}: following");
    }
    // Sent to the channel too: as before.
    let r = run().await;
    let mut both = answer(C, "U1", "<!channel> all");
    both.subtype = Some("thread_broadcast".into());
    r.event(new_message("C2", both));
    assert_eq!(bodies(&r).await, ["Peer U2: @channel all"]);
}

/// The choices of this computer reach the notifications, and so does the thread in the pane.
#[tokio::test(start_paused = true)]
async fn the_local_switch_and_the_open_thread_keep_a_follow_quiet() {
    let mut off = Choices::default();
    off.notifications.thread_replies = false;
    let r = run().await;
    r.event(subscribed(true));
    r.send(Command::SetChoices(off));
    r.settle().await;
    r.event(new_message("C2", answer(D, "U1", "switched off")));
    assert_eq!(bodies(&r).await, [""; 0]);
    r.send(Command::SetChoices(Choices::default()));
    r.send(Command::OpenThread {
        channel: "C2".into(),
        ts: ROOT.into(),
    });
    r.settle().await;
    r.event(new_message("C2", answer(E, "U1", "on screen")));
    assert_eq!(bodies(&r).await, [""; 0]);
}
