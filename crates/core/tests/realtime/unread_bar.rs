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

#[tokio::test(start_paused = true)]
async fn mark_as_read_in_a_jumped_window_reads_to_slacks_latest() {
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
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::JumpToUnread {
        channel: "C1".into(),
    });
    r.until(|v| v.has_newer).await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    gone(&r).await;
    r.settle().await;
    let v = r.core.view();
    assert!(!row(&v, "C1").unread);
    let calls = calls.lock().unwrap();
    assert!(calls.contains(&format!("mark C1 {D}")), "{calls:?}");
}

/// Mark all read in a jumped window, which ends before Slack's latest.
#[tokio::test(start_paused = true)]
async fn mark_all_read_in_a_jumped_window_reads_to_slacks_latest() {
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
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::JumpToUnread {
        channel: "C1".into(),
    });
    r.until(|v| v.has_newer).await;
    r.send(Command::MarkAllRead);
    gone(&r).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let calls = calls.lock().unwrap();
    assert!(calls.contains(&format!("mark C1 {D}")), "{calls:?}");
}

/// C1 open and read up to A, the window not focused. After a reconnect the latest page is
/// `newest`; `live` arrives before it does. B to D are what follows A.
async fn reconnected(newest: &[(&str, &str, &str)], has_more: bool, live: Option<&str>) -> Run {
    let (mut f, gw) = fake();
    let (history, server, gate) = (f.history.clone(), f.counts.clone(), f.history_gate.clone());
    *server.lock().unwrap() = counts(&[("C1", false, 0, A, A)]);
    let before = page(&[(A, "U1", "one")], false);
    history.lock().unwrap().insert("C1".into(), before.clone());
    f.older.insert(("C1".into(), A.into()), before);
    let after = page(
        &[(B, "U1", "two"), (C, "U1", "three"), (D, "U2", "four")],
        true,
    );
    f.older.insert(("C1".into(), String::new()), after);
    let r = start(f, gw).await;
    r.open("C1", 1).await;
    r.send(Command::WindowFocus(false));
    *server.lock().unwrap() = counts(&[("C1", true, 0, E, A)]);
    history
        .lock()
        .unwrap()
        .insert("C1".into(), page(newest, has_more));
    let hold = Arc::new(Semaphore::new(0));
    *gate.lock().unwrap() = Some(hold.clone());
    reconnect(&r).await;
    if let Some(ts) = live {
        arrives(&r, ts).await;
    }
    hold.add_permits(1);
    r.until(|v| v.messages.iter().any(|m| m.ts == D)).await;
    r.settle().await;
    r
}

/// The bar is at what was missed beyond the latest page, and a click goes to it.
async fn starts_before_the_page(r: &Run) {
    let v = r.core.view();
    let bar = v.unread_bar.clone().unwrap();
    assert_eq!((bar.first, bar.more, bar.since.as_str()), (None, true, A));
    let rows: Vec<&str> = v.messages.iter().map(|m| m.ts.as_str()).collect();
    assert_eq!(rows, [D, E], "no hole after the rows from before");
    r.send(Command::JumpToUnread {
        channel: "C1".into(),
    });
    let v = r.until(|v| v.day_scroll.is_some()).await;
    assert_eq!(v.day_scroll.clone().unwrap().to.as_deref(), Some(B));
    assert_eq!(starts(r), at(B));
}

#[tokio::test(start_paused = true)]
async fn more_missed_than_a_page_holds_starts_at_the_first_missed() {
    let r = reconnected(&[(D, "U2", "four"), (E, "U2", "later")], true, None).await;
    starts_before_the_page(&r).await;
}

#[tokio::test(start_paused = true)]
async fn a_live_message_before_the_catch_up_does_not_take_the_start() {
    let all = [
        (A, "U1", "one"),
        (B, "U1", "two"),
        (C, "U1", "three"),
        (D, "U2", "four"),
        (E, "U2", "later"),
    ];
    let r = reconnected(&all, false, Some(E)).await;
    assert_eq!(starts(&r), at(B));
    assert_eq!(r.core.view().unread_bar.clone().unwrap().count, 4);
    // Also when the page does not reach the rows.
    let r = reconnected(&all[3..], true, Some(E)).await;
    starts_before_the_page(&r).await;
}

/// A day jump before the catch-up page lands replaces the rows: the newest row from before
/// the disconnect no longer bounds what a later page must reach.
#[tokio::test(start_paused = true)]
async fn a_jump_forgets_where_the_rows_ended_before_it() {
    let (mut f, gw) = fake();
    let (history, gate) = (f.history.clone(), f.history_gate.clone());
    history
        .lock()
        .unwrap()
        .insert("C1".into(), page(&[(B, "U1", "two")], true));
    f.older.insert(
        ("C1".into(), "0.000001".into()),
        page(&[(A, "U1", "one")], false),
    );
    let after = page(
        &[(B, "U1", "two"), (C, "U1", "three"), (D, "U2", "four")],
        false,
    );
    f.older.insert(("C1".into(), String::new()), after);
    let r = start(f, gw).await;
    r.open("C1", 1).await;
    let hold = Arc::new(Semaphore::new(0));
    *gate.lock().unwrap() = Some(hold.clone());
    reconnect(&r).await;
    r.settle().await;
    r.send(Command::JumpToDate {
        channel: "C1".into(),
        target: JumpTarget::Beginning,
        now: Default::default(),
        tz: chrono_tz::Tz::UTC,
    });
    r.until(|v| v.messages.len() == 4).await;
    hold.add_permits(1);
    r.settle().await;
    *gate.lock().unwrap() = None;
    // More than a page later, the latest one starts after B.
    let later = page(&[(D, "U2", "four"), (E, "U2", "later")], true);
    history.lock().unwrap().insert("C1".into(), later);
    reconnect(&r).await;
    let v = r.until(|v| v.messages.iter().any(|m| m.ts == E)).await;
    let rows: Vec<&str> = v.messages.iter().map(|m| m.ts.as_str()).collect();
    assert_eq!(rows, [A, B, C, D, E]);
}

/// Read on the phone while asleep: `counts` says so.
async fn read_on_the_phone(by: fn(&Run)) {
    let (f, gw) = fake();
    let server = f.counts.clone();
    *server.lock().unwrap() = counts(&[("C1", true, 0, D, A)]);
    f.history
        .lock()
        .unwrap()
        .insert("C1".into(), page(&ALL, false));
    let r = start(f, gw).await;
    r.open("C1", ALL.len()).await;
    assert!(r.core.view().unread_bar.is_some());
    *server.lock().unwrap() = counts(&[("C1", false, 0, D, D)]);
    by(&r);
    gone(&r).await;
}

#[tokio::test(start_paused = true)]
async fn a_read_elsewhere_found_after_a_reconnect_takes_it() {
    read_on_the_phone(|r| {
        r.gateway(GatewayEvent::Disconnected {
            retry_in: Duration::from_secs(1),
        });
        r.gateway(GatewayEvent::Connected);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_read_elsewhere_found_by_a_full_sync_takes_it() {
    read_on_the_phone(|r| r.send(Command::Refresh)).await;
}

/// The bar's first unread and the row under the "New" line.
fn starts(r: &Run) -> (Option<String>, Option<String>) {
    let v = r.core.view();
    let first = v.unread_bar.as_ref().and_then(|b| b.first.clone());
    let line = v.messages.iter().find(|m| m.new_divider);
    (first, line.map(|m| m.ts.clone()))
}

fn at(ts: &str) -> (Option<String>, Option<String>) {
    (Some(ts.to_string()), Some(ts.to_string()))
}

async fn arrives(r: &Run, ts: &str) {
    r.event(new_message("C1", msg(ts, "U2", "later")));
    r.until(|v| v.messages.iter().any(|m| m.ts == ts)).await;
}

#[tokio::test(start_paused = true)]
async fn it_starts_again_at_the_first_message_that_arrived_while_away() {
    let r = unread(&ALL, false, false).await;
    r.send(Command::UnreadSeen {
        channel: "C1".into(),
    });
    gone(&r).await;
    r.send(Command::WindowFocus(false));
    arrives(&r, E).await;
    assert_eq!(starts(&r), at(E));
    arrives(&r, "1700000600.000100").await;
    assert_eq!(starts(&r), at(E), "the first one while away");
}

#[tokio::test(start_paused = true)]
async fn a_stretch_still_showing_keeps_its_start() {
    let r = unread(&ALL, false, false).await;
    r.send(Command::WindowFocus(false));
    arrives(&r, E).await;
    assert_eq!(starts(&r), at(B));
}

#[tokio::test(start_paused = true)]
async fn nothing_starts_again_while_you_watch() {
    let r = unread(&ALL, false, false).await;
    r.send(Command::UnreadSeen {
        channel: "C1".into(),
    });
    gone(&r).await;
    arrives(&r, E).await;
    assert_eq!(starts(&r), (None, Some(B.to_string())));
}

#[tokio::test(start_paused = true)]
async fn messages_caught_up_while_away_start_it_again() {
    let (f, gw) = fake();
    let history = f.history.clone();
    let server = f.counts.clone();
    *server.lock().unwrap() = counts(&[("C1", false, 0, A, A)]);
    history
        .lock()
        .unwrap()
        .insert("C1".into(), page(&[(A, "U1", "one")], false));
    let r = start(f, gw).await;
    r.open("C1", 1).await;
    r.send(Command::WindowFocus(false));
    *server.lock().unwrap() = counts(&[("C1", true, 0, B, A)]);
    let caught = page(&[(A, "U1", "one"), (B, "U1", "two")], false);
    history.lock().unwrap().insert("C1".into(), caught);
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    r.gateway(GatewayEvent::Connected);
    r.until(|v| v.unread_bar.is_some()).await;
    assert_eq!(starts(&r), at(B));
}

const F: &str = "1700000600.000100";

/// C1 with `ALL`, open in a focused window with its "New" line at B and the bar seen
/// (`line`), or read to D with neither. Then the link drops and is back, and the catch-up
/// page (`newest`) waits for [`Dropped::land`].
struct Dropped {
    r: Run,
    calls: Arc<Mutex<Vec<String>>>,
    history: Arc<Mutex<HashMap<String, HistoryPage>>>,
    gate: Gate,
}

impl Dropped {
    async fn new(line: bool, newest: HistoryPage) -> Self {
        let (mut f, gw) = fake();
        let read = if line { A } else { D };
        *f.counts.lock().unwrap() = counts(&[("C1", line, 0, D, read)]);
        let (history, calls, gate) = (f.history.clone(), f.calls.clone(), f.history_gate.clone());
        history
            .lock()
            .unwrap()
            .insert("C1".into(), page(&ALL, newest.has_more));
        f.older
            .insert(("C1".into(), "0.000001".into()), page(&ALL[..1], false));
        let mut all = ALL.to_vec();
        all.push((E, "U1", "missed"));
        f.older
            .insert(("C1".into(), String::new()), page(&all, false));
        let r = start(f, gw).await;
        r.open("C1", ALL.len()).await;
        r.settle().await;
        if line {
            r.send(Command::UnreadSeen {
                channel: "C1".into(),
            });
            gone(&r).await;
        }
        let d = Dropped {
            r,
            calls,
            history,
            gate,
        };
        d.drop_link(newest).await;
        d
    }

    async fn drop_link(&self, newest: HistoryPage) {
        self.history.lock().unwrap().insert("C1".into(), newest);
        hold(&self.gate);
        reconnect(&self.r).await;
        self.r.settle().await;
    }

    /// The catch-up page lands. Returns what core asks, before any answer.
    async fn land(&self) -> Option<u64> {
        release(&self.gate);
        self.r.settle().await;
        self.r.core.view().rows_asked
    }

    /// The app answers `ask` with the rows on screen.
    async fn shows(&self, ask: Option<u64>, shown: &[&str]) {
        self.r.send(Command::RowsShown {
            ask: ask.expect("core asks for the rows"),
            shown: shown.iter().map(|s| s.to_string()).collect(),
        });
        self.r.settle().await;
    }

    /// The list is at its end: long enough for the read mark.
    async fn viewed(&self) {
        self.r.send(Command::ViewedLatest {
            channel: "C1".into(),
        });
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    fn marked(&self, ts: &str) -> bool {
        let calls = self.calls.lock().unwrap();
        calls.contains(&format!("mark C1 {ts}"))
    }
}

/// `ALL`, then `missed` of U1.
fn and_missed(missed: &[&'static str]) -> HistoryPage {
    let mut all = ALL.to_vec();
    all.extend(missed.iter().map(|ts| (*ts, "U1", "missed")));
    page(&all, false)
}

const NONE: (Option<String>, Option<String>) = (None, None);

/// The window is focused: whether the first missed message is on screen decides.
#[tokio::test(start_paused = true)]
async fn missed_while_focused_starts_it_only_when_not_on_screen() {
    // At the end of a long miss the first is above, scrolled up it is below.
    for shown in [&[F][..], &[A, B], &[]] {
        let d = Dropped::new(false, and_missed(&[E, F])).await;
        let ask = d.land().await;
        assert_eq!(starts(&d.r), NONE, "nothing before the answer");
        d.shows(ask, shown).await;
        assert_eq!(starts(&d.r), at(E), "{shown:?}");
        assert_eq!(d.r.core.view().rows_asked, None);
    }
    let d = Dropped::new(false, and_missed(&[E, F])).await;
    let ask = d.land().await;
    d.shows(ask, &[D, E, F]).await;
    assert_eq!(starts(&d.r), NONE);
    assert_eq!(d.r.core.view().rows_asked, None);
}

#[tokio::test(start_paused = true)]
async fn an_older_new_line_moves_only_when_the_missed_are_not_on_screen() {
    let old = (None, Some(B.to_string()));
    let d = Dropped::new(true, and_missed(&[E, F])).await;
    let ask = d.land().await;
    assert_eq!(starts(&d.r), old);
    d.shows(ask, &[D, E, F]).await;
    assert_eq!(starts(&d.r), old);
    let d = Dropped::new(true, and_missed(&[E, F])).await;
    let ask = d.land().await;
    d.shows(ask, &[F]).await;
    assert_eq!(starts(&d.r), at(E));
}

/// A live message at the end of the list is marked read, before the page with the missed ones
/// lands or after.
#[tokio::test(start_paused = true)]
async fn a_read_mark_does_not_hide_the_missed() {
    let d = Dropped::new(false, and_missed(&[E, F])).await;
    arrives(&d.r, F).await;
    assert_eq!(starts(&d.r), NONE, "no line at the live one either");
    d.viewed().await;
    assert!(d.marked(F));
    let ask = d.land().await;
    d.shows(ask, &[F]).await;
    assert_eq!(starts(&d.r), at(E));

    let d = Dropped::new(false, and_missed(&[E, F])).await;
    let ask = d.land().await;
    d.viewed().await;
    assert!(d.marked(F));
    d.shows(ask, &[F]).await;
    assert_eq!(starts(&d.r), at(E));
    assert!(!row(&d.r.core.view(), "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn a_second_reconnect_keeps_the_first_missed_and_asks_again() {
    let d = Dropped::new(false, and_missed(&[E])).await;
    let first = d.land().await;
    d.drop_link(and_missed(&[E, F])).await;
    let second = d.land().await;
    assert_ne!(first, second);
    // Reported before the newer rows came: says nothing about them.
    d.shows(first, &[D, E]).await;
    assert_eq!(d.r.core.view().rows_asked, second);
    d.shows(second, &[F]).await;
    assert_eq!(starts(&d.r), at(E));
}

/// Marking another conversation read says nothing about what was missed in the open one.
#[tokio::test(start_paused = true)]
async fn a_read_mark_elsewhere_keeps_the_missed() {
    let d = Dropped::new(false, and_missed(&[E])).await;
    let ask = d.land().await;
    d.r.send(Command::MarkRead {
        channel: "C2".into(),
    });
    d.r.settle().await;
    d.shows(ask, &[]).await;
    assert_eq!(starts(&d.r), at(E));
}

/// The page lands after the link went down again: what it brought was seen, so the next
/// catch-up starts after it.
#[tokio::test(start_paused = true)]
async fn seen_messages_are_not_missed_again() {
    let d = Dropped::new(false, and_missed(&[E])).await;
    d.r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    d.r.settle().await;
    let ask = d.land().await;
    d.shows(ask, &[D, E]).await;
    d.history
        .lock()
        .unwrap()
        .insert("C1".into(), and_missed(&[E, F]));
    d.r.gateway(GatewayEvent::Connected);
    let v = d.r.until(|v| v.messages.last().unwrap().ts == F).await;
    d.shows(v.rows_asked, &[A, B]).await;
    assert_eq!(starts(&d.r), at(F));
}

#[tokio::test(start_paused = true)]
async fn leaving_before_the_answer_settles_it() {
    // The window loses the focus, or a jump replaces the rows: not seen.
    let d = Dropped::new(false, and_missed(&[E])).await;
    d.land().await;
    d.r.send(Command::WindowFocus(false));
    d.r.settle().await;
    assert_eq!(starts(&d.r), at(E));
    let mut newest = and_missed(&[E]);
    newest.has_more = true;
    let d = Dropped::new(false, newest).await;
    d.land().await;
    d.r.send(Command::JumpToDate {
        channel: "C1".into(),
        target: JumpTarget::Beginning,
        now: Default::default(),
        tz: chrono_tz::Tz::UTC,
    });
    d.r.settle().await;
    assert_eq!(starts(&d.r), at(E));
    // Another conversation opens: a late answer does nothing there.
    let d = Dropped::new(false, and_missed(&[E])).await;
    let ask = d.land().await;
    d.r.open("D1", 1).await;
    d.shows(ask, &[]).await;
    assert_eq!(starts(&d.r), NONE);
}

#[tokio::test(start_paused = true)]
async fn read_on_the_phone_before_the_answer_is_not_missed() {
    let d = Dropped::new(false, and_missed(&[E])).await;
    let ask = d.land().await;
    d.r.event(Event::Marked {
        channel: "C1".into(),
        ts: E.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    });
    d.r.settle().await;
    assert_eq!(d.r.core.view().rows_asked, None);
    d.shows(ask, &[]).await;
    assert_eq!(starts(&d.r), NONE);
}

#[tokio::test(start_paused = true)]
async fn nothing_or_only_your_own_missed_asks_nothing() {
    let mut own = ALL.to_vec();
    own.push((E, ME, "from the phone"));
    for newest in [page(&ALL, false), page(&own, false)] {
        let d = Dropped::new(false, newest).await;
        assert_eq!(d.land().await, None);
        assert_eq!(starts(&d.r), NONE);
    }
}

/// More missed than a page holds: the first is not even loaded, so nothing is asked.
#[tokio::test(start_paused = true)]
async fn missed_beyond_the_page_starts_at_once() {
    let d = Dropped::new(false, page(&[(F, "U1", "missed")], true)).await;
    assert_eq!(d.land().await, None);
    let bar = d.r.core.view().unread_bar.clone().unwrap();
    assert_eq!((bar.first, bar.since.as_str()), (None, D));
}
