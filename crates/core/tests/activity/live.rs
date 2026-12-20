use super::*;

/// A live message in #general, newer than its read cursor.
fn live(ts: &str, text: &str) -> GatewayEvent {
    GatewayEvent::Event(Event::Message {
        channel: "C1".into(),
        message: msg(ts, "U1", text),
    })
}

/// The live timestamp `n`, after everything the fake already has.
fn live_ts(n: u32) -> String {
    format!("17000004{n:02}.000000")
}

/// Puts a new unread mention at the top of the fake's page 1.
fn new_mention(r: &Run, n: u32) -> String {
    let ts = live_ts(n);
    let key = format!("at_user-C1-{ts}");
    let mut i = item(&key, "at_user", &ts, true);
    i.author = Some("U1".into());
    r.s.extra.lock().unwrap().insert(0, i);
    key
}

fn feed_calls(r: &Run) -> usize {
    r.s.feeds.lock().unwrap().len()
}

#[tokio::test(start_paused = true)]
async fn mention_event_refreshes_activity_badge() {
    let r = start().await;
    r.until(|v| v.activity_unread == 2).await;
    new_mention(&r, 1);
    r.gw.send(live(&live_ts(1), "hey <@U0>")).unwrap();
    r.until(|v| v.activity_unread == 3).await;
}

#[tokio::test(start_paused = true)]
async fn activity_badge_refresh_is_coalesced() {
    let r = start().await;
    r.until(|v| v.activity_unread == 2).await;
    let before = feed_calls(&r);
    for n in 1..=5 {
        new_mention(&r, n);
        r.gw.send(live(&live_ts(n), "hey <@U0>")).unwrap();
    }
    r.until(|v| v.activity_unread == 7).await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before + 1);
    // Mentions while a reload waits out the window: one more after it, not one each.
    let before = feed_calls(&r);
    for n in 6..=8 {
        new_mention(&r, n);
        r.gw.send(live(&live_ts(n), "hey <@U0>")).unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    r.until(|v| v.activity_unread == 10).await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before + 2);
}

#[tokio::test(start_paused = true)]
async fn plain_message_does_not_refresh_activity() {
    let r = start().await;
    r.until(|v| v.activity_unread == 2).await;
    let before = feed_calls(&r);
    r.gw.send(live(&live_ts(1), "just chatting")).unwrap();
    r.until(|v| {
        v.sections
            .iter()
            .flat_map(|s| &s.rows)
            .any(|c| c.id == "C1" && c.unread)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before);
}

#[tokio::test(start_paused = true)]
async fn badge_refresh_keeps_loaded_pages() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::LoadMoreActivity);
    r.until(|v| list(v).is_some_and(|l| l.items.len() == 4 && !l.has_more))
        .await;
    let key = new_mention(&r, 1);
    r.gw.send(live(&live_ts(1), "hey <@U0>")).unwrap();
    let v = r
        .until(|v| list(v).is_some_and(|l| l.items.len() == 5))
        .await;
    let l = list(&v).unwrap();
    // Newest first, the second page kept, no page left to load.
    assert_eq!(l.items[0].key, key);
    assert_eq!(l.items[4].key, KEY_M2);
    assert!(!l.has_more);
    assert_eq!(v.activity_unread, 3);
}

#[tokio::test(start_paused = true)]
async fn badge_refresh_keeps_a_read_mark_made_during_it() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.feed_gate.lock().unwrap() = Some(gate.clone());
    new_mention(&r, 1);
    r.gw.send(live(&live_ts(1), "hey <@U0>")).unwrap();
    // The reload has its page, with KEY_M still unread, when the mark is made.
    r.s.feed_entered.notified().await;
    *r.s.feed_gate.lock().unwrap() = None;
    r.send(Command::ActivityMarkRead {
        key: KEY_M.into(),
        read: true,
    });
    r.until(|v| unread_of(v, KEY_M) == Some(false)).await;
    gate.add_permits(1);
    let v = r
        .until(|v| list(v).is_some_and(|l| l.items.len() == 4))
        .await;
    assert_eq!(unread_of(&v, KEY_M), Some(false));
    assert_eq!(v.activity_unread, 2);
}

#[tokio::test(start_paused = true)]
async fn badge_refresh_keeps_bodies_when_messages_list_fails() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.s.fail_list.store(true, Ordering::SeqCst);
    let key = new_mention(&r, 1);
    r.gw.send(live(&live_ts(1), "hey <@U0>")).unwrap();
    let v = r
        .until(|v| list(v).is_some_and(|l| l.items.len() == 4))
        .await;
    for i in &list(&v).unwrap().items {
        assert_eq!(i.message.is_some(), i.key != key, "{}", i.key);
    }
}

#[tokio::test(start_paused = true)]
async fn failed_activity_load_recovers_at_live_trigger() {
    let s = Shared::default();
    s.fail_feed.store(true, Ordering::SeqCst);
    let r = start_with(s).await;
    r.send(Command::OpenView(ViewKind::Activity(ActivityFilter::All)));
    r.until(|v| {
        v.side
            .as_ref()
            .is_some_and(|d| matches!(d.state, ViewStatus::Error(_)))
    })
    .await;
    r.s.fail_feed.store(false, Ordering::SeqCst);
    new_mention(&r, 1);
    r.gw.send(live(&live_ts(1), "hey <@U0>")).unwrap();
    let v = r
        .until(|v| v.side.as_ref().unwrap().state == ViewStatus::Ready)
        .await;
    let l = list(&v).unwrap();
    assert_eq!(l.items.len(), 4);
    // Page 1 came from the reload: its cursor pages on.
    assert!(l.has_more);
    assert_eq!(v.activity_unread, 3);
}

#[tokio::test(start_paused = true)]
async fn others_reaction_to_own_message_refreshes_activity() {
    let r = start().await;
    r.until(|v| v.activity_unread == 2).await;
    r.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.selected.as_deref() == Some("C1") && v.messages.len() == 2)
        .await;
    let react = |user: &str| {
        GatewayEvent::Event(Event::ReactionAdded {
            channel: "C1".into(),
            ts: T1.into(),
            name: "tada".into(),
            user: user.into(),
        })
    };
    let before = feed_calls(&r);
    r.gw.send(react(ME)).unwrap();
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before);
    r.gw.send(react("U2")).unwrap();
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before + 1);
}

#[tokio::test(start_paused = true)]
async fn thread_marked_event_refreshes_activity() {
    let r = start().await;
    r.until(|v| v.activity_unread == 2).await;
    let before = feed_calls(&r);
    r.gw.send(GatewayEvent::Event(Event::ThreadMarked {
        channel: "C1".into(),
        thread_ts: R1.into(),
        last_read: Some(T2.into()),
    }))
    .unwrap();
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before + 1);
}
