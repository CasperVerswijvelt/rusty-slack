//! The unread bar: what it counts at open, where a click goes and what takes it away.

use crate::realtime_support::*;

/// C1 open, read up to A, with `history` as its newest page.
async fn unread(history: &[(&str, &str, &str)], has_more: bool, older: bool) -> Run {
    let (mut f, gw) = fake();
    *f.counts.lock().unwrap() = counts(&[("C1", true, 0, D, A)]);
    let newest = page(history, has_more);
    f.history.lock().unwrap().insert("C1".into(), newest);
    if older {
        let before = page(&[(A, "U1", "one")], false);
        f.older.insert(("C1".into(), A.into()), before);
        let after = page(
            &[(B, "U1", "two"), (C, ME, "mine"), (D, "U2", "four")],
            false,
        );
        f.older.insert(("C1".into(), String::new()), after);
    }
    let r = start(f, gw).await;
    r.open("C1", history.len()).await;
    r
}

const ALL: [(&str, &str, &str); 4] = [
    (A, "U1", "one"),
    (B, "U1", "two"),
    (C, ME, "mine"),
    (D, "U2", "four"),
];

async fn gone(r: &Run) {
    r.until(|v| v.unread_bar.is_none()).await;
}

#[tokio::test(start_paused = true)]
async fn it_counts_the_unread_of_others_and_a_click_scrolls_to_the_first() {
    let r = unread(&ALL, false, false).await;
    let bar = r.core.view().unread_bar.clone().unwrap();
    assert_eq!(
        (bar.count, bar.more, bar.first.as_deref()),
        (2, false, Some(B))
    );

    r.send(Command::JumpToUnread {
        channel: "C1".into(),
    });
    let v = r.until(|v| v.day_scroll.is_some()).await;
    let to = v.day_scroll.clone().unwrap();
    assert_eq!((to.to.as_deref(), to.row), (Some(B), true));
    // It leaves once the app says the message is on screen.
    assert!(v.unread_bar.is_some());
    r.send(Command::UnreadSeen {
        channel: "C1".into(),
    });
    gone(&r).await;
}

#[tokio::test(start_paused = true)]
async fn a_first_unread_that_is_not_loaded_is_fetched() {
    let r = unread(&[(C, ME, "mine"), (D, "U2", "four")], true, true).await;
    let bar = r.core.view().unread_bar.clone().unwrap();
    assert_eq!((bar.count, bar.more, bar.first), (1, true, None));

    r.send(Command::JumpToUnread {
        channel: "C1".into(),
    });
    let v = r.until(|v| v.day_scroll.is_some()).await;
    let to = v.day_scroll.clone().unwrap();
    assert_eq!((to.to.as_deref(), to.row), (Some(B), true));
    assert_eq!(v.unread_bar.clone().unwrap().first.as_deref(), Some(B));
    assert!(v.messages.iter().any(|m| m.ts == B && m.new_divider));
}

#[tokio::test(start_paused = true)]
async fn mark_as_read_takes_it() {
    let r = unread(&ALL, false, false).await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    gone(&r).await;
}

#[tokio::test(start_paused = true)]
async fn reading_elsewhere_takes_it() {
    let r = unread(&ALL, false, false).await;
    r.event(Event::Marked {
        channel: "C1".into(),
        ts: D.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    });
    gone(&r).await;
}
