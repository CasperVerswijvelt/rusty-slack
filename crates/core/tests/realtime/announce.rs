//! What a live message has the app say aloud.

use crate::realtime_support::*;

/// Timestamps after the fake's history.
const F: &str = "1700000501.000100";
const G: &str = "1700000502.000100";

/// C1 open and in sight.
async fn looking() -> Run {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::ConversationSeen(Some("C1".into())));
    r.settle().await;
    r
}

async fn said(r: &Run) -> Option<String> {
    r.settle().await;
    r.core.take_announcement()
}

#[tokio::test(start_paused = true)]
async fn the_conversation_in_sight_is_announced_once() {
    let r = looking().await;
    r.event(new_message("C1", msg(C, "U1", "*hi* <@U2>")));
    assert_eq!(said(&r).await.as_deref(), Some("Peer U1: hi @Peer U2"));
    // Taken, and a redelivery says nothing.
    r.event(new_message("C1", msg(C, "U1", "*hi* <@U2>")));
    assert_eq!(said(&r).await, None);
}

#[tokio::test(start_paused = true)]
async fn own_messages_other_conversations_and_edits_say_nothing() {
    let r = looking().await;
    r.event(new_message("C1", msg(C, ME, "from my phone")));
    r.event(new_message("C2", msg(D, "U1", "elsewhere")));
    r.event(new_message("D1", msg(E, "U1", "a DM notifies instead")));
    assert_eq!(said(&r).await, None);
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: msg(B, "U1", "two, edited"),
    });
    assert_eq!(said(&r).await, None);
}

#[tokio::test(start_paused = true)]
async fn an_unfocused_or_covered_window_says_nothing() {
    let r = looking().await;
    r.send(Command::WindowFocus(None));
    r.event(new_message("C1", msg(C, "U1", "away")));
    assert_eq!(said(&r).await, None);
    r.send(Command::WindowFocus(Some(Win::Main)));
    r.send(Command::ConversationSeen(None));
    r.event(new_message("C1", msg(D, "U1", "covered")));
    assert_eq!(said(&r).await, None);
}

#[tokio::test(start_paused = true)]
async fn several_at_once_are_a_count() {
    let r = looking().await;
    for ts in [C, D, E] {
        r.event(new_message("C1", msg(ts, "U1", "more")));
    }
    assert_eq!(said(&r).await.as_deref(), Some("3 new messages"));
    r.event(new_message("C1", msg(F, "U1", "one")));
    assert_eq!(said(&r).await.as_deref(), Some("Peer U1: one"));
}

#[tokio::test(start_paused = true)]
async fn a_long_text_is_shortened_and_no_text_names_the_file() {
    let r = looking().await;
    r.event(new_message("C1", msg(C, "U1", &"word ".repeat(60))));
    let long = said(&r).await.unwrap();
    assert_eq!(long.chars().count(), 150);
    assert!(long.ends_with('…'));
    let mut file = msg(D, "U1", "");
    file.files = Some(vec![slack_api::File::default()]);
    r.event(new_message("C1", file));
    assert_eq!(said(&r).await.as_deref(), Some("Peer U1 sent a file"));
    // The notification of a picture alone names it.
    let mut picture = msg("1700000600.000100", "U1", "");
    picture.files = Some(vec![slack_api::File {
        name: Some("cat.png".into()),
        mimetype: Some("image/png".into()),
        ..Default::default()
    }]);
    r.core.take_notifications();
    r.event(new_message("D1", picture));
    r.settle().await;
    let bodies: Vec<String> = (r.core.take_notifications().into_iter())
        .map(|n| n.body)
        .collect();
    assert_eq!(bodies, ["Peer U1: Sent a picture: cat.png"]);
    r.event(new_message("C1", msg(E, "U1", "")));
    assert_eq!(said(&r).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_thread_reply_is_announced_in_the_open_thread_only() {
    let r = looking().await;
    r.event(new_message("C1", reply(F, A, "U1", "closed")));
    assert_eq!(said(&r).await, None);
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    });
    r.until(|v| v.thread.is_some()).await;
    r.event(new_message("C1", reply(G, A, "U1", "open")));
    assert_eq!(said(&r).await.as_deref(), Some("Peer U1: open"));
}

#[tokio::test(start_paused = true)]
async fn joins_leaves_and_topic_changes_say_nothing() {
    let r = looking().await;
    for (ts, subtype) in [
        (C, "channel_join"),
        (D, "channel_leave"),
        (E, "channel_topic"),
    ] {
        let mut m = msg(ts, "U1", "<@U1> did something");
        m.subtype = Some(subtype.into());
        r.event(new_message("C1", m));
    }
    assert_eq!(said(&r).await, None);
    let mut bot = msg(F, "U1", "built");
    bot.subtype = Some("bot_message".into());
    r.event(new_message("C1", bot));
    assert_eq!(said(&r).await.as_deref(), Some("Peer U1: built"));
}

#[tokio::test(start_paused = true)]
async fn a_conversation_the_sidebar_lacks_says_nothing() {
    let r = looking().await;
    r.send(Command::ConversationSeen(Some("C9".into())));
    r.event(new_message("C9", msg(C, "U1", "no row")));
    assert_eq!(said(&r).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_jumped_window_with_newer_messages_says_nothing() {
    let (mut f, gw) = fake();
    *f.counts.lock().unwrap() = counts(&[("C1", true, 0, D, A)]);
    f.history.lock().unwrap().insert(
        "C1".into(),
        page(&[(C, ME, "mine"), (D, "U2", "four")], true),
    );
    f.older
        .insert(("C1".into(), A.into()), page(&[(A, "U1", "one")], false));
    f.older.insert(
        ("C1".into(), String::new()),
        page(&[(B, "U1", "two")], true),
    );
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::ConversationSeen(Some("C1".into())));
    r.send(Command::JumpToUnread {
        channel: "C1".into(),
    });
    r.until(|v| v.has_newer).await;
    r.event(new_message("C1", msg(F, "U1", "below the window")));
    assert_eq!(said(&r).await, None);
}
