//! "When I view a channel": which marks each choice sends, and which it never does.

use super::*;

const T4: &str = "1700000400.000000";

async fn start_as(on_view: OnView) -> Run {
    let r = start().await;
    choose(&r, on_view);
    r.settle().await;
    r
}

fn choose(r: &Run, on_view: OnView) {
    r.send(Command::SetChoices(Choices {
        on_view,
        ..Choices::default()
    }));
}

fn seen(r: &Run, channel: Option<&str>) {
    r.send(Command::ConversationSeen(channel.map(Into::into)));
}

fn viewed(r: &Run, channel: &str) {
    r.send(Command::ViewedLatest {
        channel: channel.into(),
    });
}

fn read(r: &Run, channel: &str) {
    r.send(Command::MarkRead {
        channel: channel.into(),
    });
}

fn arrives(r: &Run, message: Message) {
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "C1".into(),
        message,
    }))
    .unwrap();
}

async fn ms(n: u64) {
    tokio::time::sleep(Duration::from_millis(n)).await;
}

fn c1(r: &Run) -> (bool, u32) {
    let v = r.core.view();
    let row = row(&v, "C1");
    (row.unread, row.mentions)
}

#[tokio::test(start_paused = true)]
async fn newest_waits_for_the_newest_message_and_ignores_seen() {
    let r = start().await;
    r.open("C1").await;
    seen(&r, Some("C1"));
    ms(3000).await;
    assert!(r.marks().is_empty(), "seen alone marks nothing");
    viewed(&r, "C1");
    ms(3000).await;
    assert_eq!(sent(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn newest_unread_never_marks_by_itself() {
    let r = start_as(OnView::NewestUnread).await;
    r.open("C1").await;
    seen(&r, Some("C1"));
    viewed(&r, "C1");
    ms(3000).await;
    // The focus comes back, a message arrives, the link drops and comes back.
    r.send(Command::WindowFocus(None));
    r.send(Command::WindowFocus(Some(Win::Main)));
    arrives(&r, mention(T4));
    viewed(&r, "C1");
    ms(3000).await;
    r.gw.send(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    })
    .unwrap();
    r.gw.send(GatewayEvent::Connected).unwrap();
    viewed(&r, "C1");
    ms(3000).await;
    r.open("C3").await;
    r.open("C1").await;
    viewed(&r, "C1");
    ms(3000).await;
    assert!(r.marks().is_empty(), "{:?}", r.marks());
    assert!(c1(&r).0);
}

#[tokio::test(start_paused = true)]
async fn newest_unread_sends_what_the_user_asks() {
    let r = start_as(OnView::NewestUnread).await;
    r.open("C1").await;
    read(&r, "C1");
    ms(500).await;
    assert_eq!(sent(&r, "C1"), [T3]);
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    ms(500).await;
    assert_eq!(sent(&r, "C1").len(), 2);
    r.send(Command::MarkAllRead);
    ms(9000).await;
    assert_eq!(landed(&r, "C1").last().map(String::as_str), Some(T3));
    assert!(unread_ids(&r.core.view()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn newest_unread_counts_a_message_in_the_open_conversation() {
    let r = start_as(OnView::NewestUnread).await;
    r.open("C1").await;
    read(&r, "C1");
    ms(500).await;
    viewed(&r, "C1");
    arrives(&r, mention(T4));
    r.until(|v| row(v, "C1").unread && row(v, "C1").mentions == 1)
        .await;
    // Your own post marks nothing and counts nothing.
    read(&r, "C1");
    ms(500).await;
    arrives(&r, msg("1700000500.000000", ME));
    viewed(&r, "C1");
    ms(3000).await;
    assert_eq!(sent(&r, "C1"), [T3, T4]);
    assert_eq!(c1(&r), (false, 0));
}

#[tokio::test(start_paused = true)]
async fn left_off_reads_after_a_second_in_sight_wherever_the_list_is() {
    let r = start_as(OnView::LeftOff).await;
    r.open("C1").await;
    ms(3000).await;
    assert!(r.marks().is_empty(), "not in sight yet");
    seen(&r, Some("C1"));
    ms(900).await;
    assert!(r.marks().is_empty());
    // At the bottom and away again: neither ends nor doubles it.
    viewed(&r, "C1");
    r.send(Command::ScrolledAway {
        channel: "C1".into(),
    });
    ms(200).await;
    assert_eq!(sent(&r, "C1"), [T3]);
    ms(3000).await;
    assert_eq!(sent(&r, "C1"), [T3]);
    assert_eq!(c1(&r), (false, 0));
    // The bar and the "New" line stay.
    assert!(divider(&r.core.view()).is_some());
    assert!(r.core.view().unread_bar.is_some());
}

/// The target is the newest message at the opening: what comes during the second stays unread.
#[tokio::test(start_paused = true)]
async fn left_off_never_reads_past_the_newest_at_opening() {
    let r = start_as(OnView::LeftOff).await;
    r.open("C1").await;
    seen(&r, Some("C1"));
    ms(500).await;
    arrives(&r, mention(T4));
    ms(1000).await;
    assert_eq!(sent(&r, "C1"), [T3]);
    assert_eq!(c1(&r), (true, 1));
    // Scrolled up, more stays unread; at the bottom it is read.
    arrives(&r, msg("1700000500.000000", "U1"));
    ms(3000).await;
    assert_eq!(sent(&r, "C1"), [T3]);
    viewed(&r, "C1");
    ms(1500).await;
    assert_eq!(sent(&r, "C1"), [T3, "1700000500.000000"]);
    assert_eq!(c1(&r), (false, 0));
}

/// Mentions known at the opening are read, also when a plain message came since.
#[tokio::test(start_paused = true)]
async fn left_off_drops_the_mentions_it_read() {
    let r = start_as(OnView::LeftOff).await;
    r.open("C2").await;
    seen(&r, Some("C2"));
    ms(500).await;
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "C2".into(),
        message: msg(T4, "U1"),
    }))
    .unwrap();
    ms(1000).await;
    let v = r.core.view();
    assert_eq!((row(&v, "C2").unread, row(&v, "C2").mentions), (true, 0));
    assert_eq!(sent(&r, "C2"), [T3]);
}

/// A read that leaves newer messages unread still failed as a read.
#[tokio::test(start_paused = true)]
async fn a_refused_partial_read_says_so() {
    let r = start_as(OnView::LeftOff).await;
    r.s.fail.lock().unwrap().insert("C1".into());
    r.open("C1").await;
    seen(&r, Some("C1"));
    arrives(&r, msg(T4, "U1"));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't mark as read. Slack had a problem. Please try again."
    );
}

#[tokio::test(start_paused = true)]
async fn left_off_starts_the_second_again_when_sight_is_lost() {
    let r = start_as(OnView::LeftOff).await;
    r.open("C1").await;
    seen(&r, Some("C1"));
    ms(700).await;
    // The window lost the focus, or a thread or the search covers it.
    seen(&r, None);
    ms(3000).await;
    assert!(r.marks().is_empty());
    arrives(&r, msg(T4, "U1"));
    seen(&r, Some("C1"));
    ms(700).await;
    assert!(r.marks().is_empty(), "the whole second again");
    ms(500).await;
    assert_eq!(sent(&r, "C1"), [T3], "the same target");
}

#[tokio::test(start_paused = true)]
async fn left_off_forgets_a_conversation_left_within_the_second() {
    let r = start_as(OnView::LeftOff).await;
    r.open("C1").await;
    seen(&r, Some("C1"));
    ms(500).await;
    r.open("C2").await;
    seen(&r, Some("C2"));
    ms(300).await;
    r.open("C1").await;
    seen(&r, Some("C1"));
    ms(700).await;
    assert!(r.marks().is_empty(), "{:?}", r.marks());
    ms(500).await;
    assert_eq!(r.marks(), [("C1".to_string(), T3.to_string())]);
}

#[tokio::test(start_paused = true)]
async fn left_off_gives_way_to_what_the_user_does() {
    // Marked unread within the second, a view over it, and a jump to a message.
    let covers = [
        Command::MarkUnread {
            channel: "C1".into(),
            ts: T2.into(),
        },
        Command::OpenView(ViewKind::Threads),
        Command::JumpToMessage {
            channel: "C1".into(),
            ts: T1.into(),
            thread_ts: None,
        },
    ];
    for cmd in covers {
        let r = start_as(OnView::LeftOff).await;
        r.open("C1").await;
        seen(&r, Some("C1"));
        ms(500).await;
        r.send(cmd.clone());
        ms(3000).await;
        assert!(!sent(&r, "C1").contains(&T3.to_string()), "{cmd:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn left_off_never_moves_back_a_read_on_another_device() {
    let r = start_as(OnView::LeftOff).await;
    r.open("C1").await;
    seen(&r, Some("C1"));
    arrives(&r, msg(T4, "U1"));
    arrives(&r, msg("1700000500.000000", "U1"));
    r.settle().await;
    echo(&r, "C1", T4, 1);
    ms(3000).await;
    assert!(r.marks().is_empty(), "{:?}", r.marks());
    assert!(c1(&r).0);
}

#[tokio::test(start_paused = true)]
async fn a_new_choice_stops_a_mark_it_refuses() {
    let r = start().await;
    r.open("C1").await;
    viewed(&r, "C1");
    ms(500).await;
    choose(&r, OnView::NewestUnread);
    ms(3000).await;
    assert!(r.marks().is_empty());

    let r = start_as(OnView::LeftOff).await;
    r.open("C1").await;
    seen(&r, Some("C1"));
    ms(500).await;
    choose(&r, OnView::NewestUnread);
    ms(3000).await;
    assert!(r.marks().is_empty());
}

/// There and back within the second: the first timer does not count, the app reports again.
#[tokio::test(start_paused = true)]
async fn a_choice_changed_back_starts_the_second_again() {
    let r = start().await;
    r.open("C1").await;
    viewed(&r, "C1");
    ms(500).await;
    choose(&r, OnView::NewestUnread);
    choose(&r, OnView::Newest);
    viewed(&r, "C1");
    ms(700).await;
    assert!(r.marks().is_empty());
    ms(500).await;
    assert_eq!(sent(&r, "C1"), [T3]);
}

/// A mark Slack rate limits was asked for: a new choice does not drop it.
#[tokio::test(start_paused = true)]
async fn a_queued_mark_survives_a_change_of_choice() {
    let r = start().await;
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(5));
    r.open("C1").await;
    read(&r, "C1");
    r.settle().await;
    choose(&r, OnView::NewestUnread);
    ms(9000).await;
    assert_eq!(landed(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn left_off_leaves_a_held_conversation_unread() {
    let r = start_as(OnView::LeftOff).await;
    r.open("C3").await;
    seen(&r, Some("C3"));
    r.send(Command::MarkUnread {
        channel: "C3".into(),
        ts: T2.into(),
    });
    viewed(&r, "C3");
    ms(3000).await;
    assert_eq!(sent(&r, "C3").len(), 1, "only the mark unread");
}

/// An empty pane shows nothing to read: the second starts once the history is in, and its
/// target stays the newest message known at the opening.
#[tokio::test(start_paused = true)]
async fn left_off_waits_for_the_rows() {
    let r = start_as(OnView::LeftOff).await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.history_gate.lock().unwrap() = Some(gate.clone());
    r.send(Command::OpenChannel("C1".into()));
    seen(&r, Some("C1"));
    ms(3000).await;
    assert!(r.core.view().messages.is_empty());
    arrives(&r, mention(T4));
    ms(3000).await;
    assert!(r.marks().is_empty(), "{:?}", r.marks());
    gate.add_permits(1);
    r.until(|v| v.messages.len() == 4).await;
    ms(900).await;
    assert!(r.marks().is_empty(), "the whole second with the rows");
    ms(200).await;
    assert_eq!(sent(&r, "C1"), [T3]);
    assert_eq!(c1(&r), (true, 1));
}

/// A history that does not come reads nothing. Loaded later, the newest message in view does.
#[tokio::test(start_paused = true)]
async fn left_off_without_a_history_marks_nothing() {
    let r = start_as(OnView::LeftOff).await;
    r.s.history_fail.lock().unwrap().insert("C1".into());
    r.send(Command::OpenChannel("C1".into()));
    seen(&r, Some("C1"));
    ms(3000).await;
    // Sight lost and back: no timer starts for the empty pane either.
    seen(&r, None);
    seen(&r, Some("C1"));
    ms(3000).await;
    assert!(r.marks().is_empty(), "{:?}", r.marks());
    assert!(c1(&r).0);
    r.s.history_fail.lock().unwrap().clear();
    r.open("C1").await;
    viewed(&r, "C1");
    ms(1100).await;
    assert_eq!(sent(&r, "C1"), [T3]);
}

/// The cache lacks the newest message of C1: the counts of a reconnect tell of it.
async fn counts_tell_of(r: &Run, latest: &str, c: ConversationCounts) {
    let mentions = c.mention_count;
    *r.s.counts_payload.lock().unwrap() = Some(Counts {
        channels: vec![ConversationCounts {
            latest: Some(latest.into()),
            ..c
        }],
        mpims: vec![],
        ims: vec![],
        threads: Default::default(),
    });
    r.gw.send(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    })
    .unwrap();
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.until(|v| row(v, "C1").unread && row(v, "C1").mentions == mentions)
        .await;
    r.settle().await;
}

/// Some unread rows are cached, the newest are not: the mark waits for the page that has them,
/// and a page that does not come reads nothing.
#[tokio::test(start_paused = true)]
async fn left_off_waits_for_the_page_with_the_newest() {
    const T9: &str = "1700009000.000000";
    for fails in [true, false] {
        let r = start_as(OnView::LeftOff).await;
        r.open("C1").await;
        r.open("C3").await;
        counts_tell_of(&r, T9, counts("C1", true, 7, Some(T1))).await;
        let gate = Arc::new(Semaphore::new(0));
        *r.s.history_gate.lock().unwrap() = Some(gate.clone());
        *r.s.history_newest.lock().unwrap() = Some(T9.into());
        if fails {
            r.s.history_fail.lock().unwrap().insert("C1".into());
        }
        r.open("C1").await;
        assert_eq!(r.core.view().messages.len(), 3, "the cached rows");
        seen(&r, Some("C1"));
        ms(3000).await;
        assert!(r.marks().is_empty(), "waiting: {:?}", r.marks());
        gate.add_permits(9);
        ms(900).await;
        assert!(r.marks().is_empty(), "{:?}", r.marks());
        ms(3000).await;
        if fails {
            assert!(r.marks().is_empty(), "failed: {:?}", r.marks());
            assert_eq!(c1(&r), (true, 7));
        } else {
            assert_eq!(r.core.view().messages.len(), 4);
            assert_eq!(sent(&r, "C1"), [T9]);
            assert_eq!(c1(&r), (false, 0));
        }
    }
}

/// With the newest message in the cache nothing waits for Slack's history.
#[tokio::test(start_paused = true)]
async fn left_off_reads_a_cached_channel_without_its_history() {
    let r = start_as(OnView::LeftOff).await;
    r.open("C1").await;
    r.open("C3").await;
    *r.s.history_gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));
    r.open("C1").await;
    seen(&r, Some("C1"));
    ms(900).await;
    assert!(r.marks().is_empty(), "{:?}", r.marks());
    ms(200).await;
    assert_eq!(sent(&r, "C1"), [T3]);
}

/// Cached rows that were all read before show none of what the mark would read.
#[tokio::test(start_paused = true)]
async fn left_off_does_not_count_rows_already_read() {
    let r = start_as(OnView::LeftOff).await;
    r.open("C1").await;
    read(&r, "C1");
    r.open("C3").await;
    counts_tell_of(&r, T4, counts("C1", true, 0, Some(T3))).await;
    r.s.history_fail.lock().unwrap().insert("C1".into());
    let gate = Arc::new(Semaphore::new(0));
    *r.s.history_gate.lock().unwrap() = Some(gate.clone());
    r.open("C1").await;
    seen(&r, Some("C1"));
    ms(3000).await;
    assert_eq!(sent(&r, "C1"), [T3], "only the read asked for");
    gate.add_permits(9);
    ms(3000).await;
    assert_eq!(sent(&r, "C1"), [T3]);
}

/// Between the two choices that mark read, the waiting mark goes and the next report waits anew.
#[tokio::test(start_paused = true)]
async fn another_choice_that_marks_read_loses_no_mark() {
    for (from, to) in [
        (OnView::Newest, OnView::LeftOff),
        (OnView::LeftOff, OnView::Newest),
    ] {
        let r = start_as(from).await;
        r.open("C1").await;
        viewed(&r, "C1");
        ms(500).await;
        choose(&r, to);
        viewed(&r, "C1");
        ms(700).await;
        assert!(r.marks().is_empty(), "{to:?}: the whole second again");
        ms(500).await;
        assert_eq!(sent(&r, "C1"), [T3], "{to:?}");
    }
}

/// `--snap --settle` waits for the loads: a row marked read a second later is one of them.
#[tokio::test(start_paused = true)]
async fn a_viewed_channel_is_pending_until_marked_read() {
    let r = start().await;
    r.open("C1").await;
    r.settle().await;
    assert!(c1(&r).0 && r.core.pending_loads() == 0);
    viewed(&r, "C1");
    ms(100).await;
    assert!(c1(&r).0 && r.core.pending_loads() > 0);
    ms(1000).await;
    assert!(!c1(&r).0 && r.core.pending_loads() == 0);
}
