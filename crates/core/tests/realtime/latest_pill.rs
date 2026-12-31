//! The pill over a list you read back in: what counts as new below the view, in loaded rows
//! and in a window jumped into history.

use crate::realtime_support::*;
use crate::windows::{hold_next, send_in, three};
use crate::windows_live::start_with;

/// Between B and C.
const B2: &str = "1700000250.000100";
const F: &str = "1700000600.000100";
const G: &str = "1700000700.000100";

/// Reading far back.
const UP: PillPlace = PillPlace {
    at_bottom: false,
    from_end: 2000.0,
    view_h: 600.0,
};
const BOTTOM: PillPlace = PillPlace {
    at_bottom: true,
    from_end: 0.0,
    view_h: 600.0,
};

/// The reader saw down to `ts`.
fn seen(c: &ConvView, ts: &str) -> SeenTo {
    let mut s = SeenTo::default();
    s.shown(&c.pill, ts);
    s
}

fn at(c: &ConvView, ts: &str, place: PillPlace) -> Option<LatestPill> {
    pill(&c.messages, &c.pill, seen(c, ts), place)
}

/// Far up, having seen down to `ts`.
fn up(c: &ConvView, ts: &str) -> Option<LatestPill> {
    at(c, ts, UP)
}

fn new(n: u32) -> Option<LatestPill> {
    Some(LatestPill::New(n))
}

const LATEST: Option<LatestPill> = Some(LatestPill::Latest);

fn say(r: &Run, channel: &str, ts: &str, user: &str) {
    r.event(new_message(channel, msg(ts, user, "hello")));
}

fn delete(r: &Run, ts: &str) {
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: ts.into(),
    });
}

fn mark_read() -> Command {
    Command::MarkRead {
        channel: "C1".into(),
    }
}

fn jump(ts: &str) -> Command {
    Command::JumpToMessage {
        channel: "C1".into(),
        ts: ts.into(),
        thread_ts: None,
    }
}

fn latest(first_new: Option<&str>, focus: bool) -> Command {
    Command::JumpToLatest(LatestJump {
        channel: "C1".into(),
        first_new: first_new.map(Into::into),
        focus,
    })
}

/// A jump to A lands on A and B with more after them; the page after B holds `next`.
fn jumpable(f: &mut Fake, next: &[(&str, &str, &str)]) {
    let key = |k: &str| ("C1".to_string(), k.to_string());
    f.older.insert(key(A), page(&[(A, "U1", "one")], false));
    let after = page(&[(B, "U2", "two")], true);
    f.older.insert(key(&format!("after:{A}")), after);
    f.older.insert(key(&format!("after:{B}")), page(next, true));
}

async fn jumped(r: &Run) -> Arc<ViewState> {
    r.send(jump(A));
    r.until(|v| v.has_newer && v.messages.len() == 2 && !v.newer.loading)
        .await
}

#[tokio::test(start_paused = true)]
async fn it_counts_what_others_wrote_below_what_you_saw() {
    let (f, gw) = fake();
    let muted = vec!["C1".to_string()];
    f.boot.lock().unwrap().muted = [("muted_channels".to_string(), muted)].into();
    let r = start(f, gw).await;
    let v = r.open("C1", 2).await;
    assert_eq!(up(&v.open, B), LATEST);

    say(&r, "C1", C, "U1");
    say(&r, "C1", D, ME);
    let mut join = msg(E, "U1", "joined");
    join.subtype = Some("channel_join".into());
    r.event(new_message("C1", join));
    let mut bot = msg(F, "U2", "built");
    bot.subtype = Some("bot_message".into());
    r.event(new_message("C1", bot));
    let mut only_you = msg(G, "U2", "only you");
    only_you.is_ephemeral = true;
    r.event(new_message("C1", only_you));
    let v = r.until(|v| v.messages.len() == 6).await;
    r.settle().await;
    // Muted or not: C and the app's post.
    assert_eq!(up(&v.open, B), new(2));
    assert_eq!(first_new(&v.messages, &v.pill, seen(&v, B)), Some(C));

    // Seeing further down takes them off; it never rises again.
    let mut s = seen(&v, B);
    assert!(s.shown(&v.pill, C));
    assert!(!s.shown(&v.pill, A));
    assert_eq!(pill(&v.messages, &v.pill, s, UP), new(1));
    assert_eq!(first_new(&v.messages, &v.pill, s), Some(F));
    assert!(s.shown(&v.pill, F));
    assert_eq!(pill(&v.messages, &v.pill, s, UP), LATEST);
    assert_eq!(first_new(&v.messages, &v.pill, s), None);

    // None at the bottom, and "latest" only more than a view height from it.
    assert_eq!(at(&v, B, BOTTOM), None);
    let near = PillPlace {
        from_end: 600.0,
        at_bottom: false,
        ..UP
    };
    assert_eq!(at(&v, F, near), None);
    assert_eq!(at(&v, B, near), new(2));
}

#[tokio::test(start_paused = true)]
async fn a_delete_a_tombstone_and_a_failed_send_are_not_counted() {
    let (mut f, gw) = fake();
    f.post_fails = true;
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    say(&r, "C1", C, "U1");
    say(&r, "C1", D, "U2");
    let v = r.until(|v| v.messages.len() == 4).await;
    assert_eq!(up(&v.open, B), new(2));

    delete(&r, C);
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(up(&v.open, B), new(1));
    let mut gone = msg(D, "U2", "This message was deleted.");
    gone.subtype = Some("tombstone".into());
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: gone,
    });
    r.until(|v| up(&v.open, B) == LATEST).await;

    r.send(send_text("C1", "mine"));
    let v = r
        .until(|v| {
            let last = v.messages.last().unwrap();
            last.send_state == SendState::Failed
        })
        .await;
    assert_eq!(up(&v.open, B), LATEST);
}

#[tokio::test(start_paused = true)]
async fn mark_as_read_takes_the_count_off_and_the_bar_counts_more() {
    let (f, gw) = fake();
    *f.counts.lock().unwrap() = counts(&[("C1", true, 0, D, A)]);
    let rows = [
        (A, "U1", "one"),
        (B, "U1", "two"),
        (C, ME, "mine"),
        (D, "U2", "four"),
    ];
    f.history
        .lock()
        .unwrap()
        .insert("C1".into(), page(&rows, false));
    let r = start(f, gw).await;
    let v = r.open("C1", 4).await;
    // Unread as you opened is the bar's and the "New" line's, not the pill's.
    assert_eq!(up(&v.open, A), LATEST);

    say(&r, "C1", E, "U1");
    let v = r.until(|v| v.messages.len() == 5).await;
    let bar = v.unread_bar.as_ref().unwrap().count;
    assert_eq!((up(&v.open, A), bar), (new(1), 3));

    r.send(mark_read());
    r.until(|v| up(&v.open, A) == LATEST).await;
}

#[tokio::test(start_paused = true)]
async fn a_jumped_window_counts_what_arrives_once() {
    let (mut f, gw) = fake();
    jumpable(&mut f, &[(D, "U1", "hello")]);
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let v = jumped(&r).await;
    // The newer pages: the way back shows also at their end.
    assert_eq!(up(&v.open, A), LATEST);
    assert_eq!(at(&v, B, BOTTOM), LATEST);

    say(&r, "C1", D, "U1");
    say(&r, "C1", D, "U1");
    say(&r, "C1", E, ME);
    say(&r, "C1", F, "U2");
    let v = r.until(|v| up(&v.open, A) == new(2)).await;
    assert_eq!(v.messages.len(), 2);
    assert_eq!(first_new(&v.messages, &v.pill, seen(&v, B)), Some(D));
    delete(&r, F);
    r.until(|v| up(&v.open, A) == new(1)).await;

    // Its row loads by scrolling: still one.
    r.send(Command::LoadNewer {
        channel: "C1".into(),
    });
    let v = r.until(|v| v.messages.len() == 3).await;
    assert!(v.has_newer);
    assert_eq!(up(&v.open, A), new(1));
    assert_eq!(at(&v, D, BOTTOM), LATEST);

    r.send(mark_read());
    r.until(|v| up(&v.open, A) == LATEST).await;
}

#[tokio::test(start_paused = true)]
async fn jump_to_latest_loads_the_latest_page() {
    let (mut f, gw) = fake();
    jumpable(&mut f, &[]);
    let (history, older) = (f.history.clone(), f.older_gate.clone());
    let replies = thread_page((A, "one"), &[(B2, "re")]);
    f.threads.lock().unwrap().insert(A.into(), replies);
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    jumped(&r).await;
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    });
    say(&r, "C1", D, "U1");
    r.until(|v| v.thread.is_some() && up(&v.open, A) == new(1))
        .await;
    let all = [(A, "U1", "one"), (B, "U2", "two"), (D, "U1", "hello")];
    history
        .lock()
        .unwrap()
        .insert("C1".into(), page(&all, false));

    r.send(latest(Some(D), false));
    let v = r.until(|v| !v.has_newer && v.messages.len() == 3).await;
    let to = v.day_scroll.clone().unwrap();
    assert_eq!((to.to.as_deref(), to.row, to.focus), (Some(D), true, false));
    assert!(v.thread.is_some());
    // Still not seen.
    assert_eq!(up(&v.open, B), new(1));
    assert_eq!(at(&v, D, BOTTOM), None);

    // A jump whose answer is still out is dropped; End asks to focus the newest.
    let gate = hold_next(&older);
    r.send(jump(A));
    r.until(|v| v.has_newer).await;
    r.send(latest(None, true));
    let v = r.until(|v| !v.has_newer && v.messages.len() == 3).await;
    let to = v.day_scroll.clone().unwrap();
    assert_eq!((to.to.as_deref(), to.focus), (None, true));
    gate.add_permits(99);
    r.settle().await;
    let v = r.core.view();
    assert_eq!((v.has_newer, v.messages.len()), (false, 3));
}

/// C1's latest page without and with the message missed while jumped.
fn missed() -> (HistoryPage, HistoryPage) {
    let mut rows = vec![(A, "U1", "one"), (B, "U2", "two")];
    let before = page(&rows, false);
    rows.push((D, "U1", "missed"));
    (before, page(&rows, false))
}

/// A history refetch that lands while the latest page loads has the newer answer: the jump
/// still lands, and shows what the refetch brought.
#[tokio::test(start_paused = true)]
async fn a_refetch_during_the_jump_to_latest_does_not_drop_it() {
    let (mut f, gw) = fake();
    jumpable(&mut f, &[]);
    let (history, gate) = (f.history.clone(), f.history_gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    jumped(&r).await;
    let (before, after) = missed();

    let jumps = hold_next(&gate);
    r.send(latest(None, false));
    r.settle().await;
    history.lock().unwrap().insert("C1".into(), after);
    hold_next(&gate).add_permits(99);
    r.send(Command::Refresh);
    r.settle().await;
    history.lock().unwrap().insert("C1".into(), before);
    jumps.add_permits(99);
    r.settle().await;
    let v = r.core.view();
    assert!(!v.has_newer);
    assert_eq!(texts(&v.messages), ["one", "two", "missed"]);
    assert!(v.day_scroll.is_some());
}

/// The other order: a refetch begun while the latest page loads answers after it, and what was
/// missed still joins the list.
#[tokio::test(start_paused = true)]
async fn a_refetch_that_answers_after_the_jump_to_latest_joins() {
    let (mut f, gw) = fake();
    jumpable(&mut f, &[]);
    let (history, gate) = (f.history.clone(), f.history_gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    jumped(&r).await;
    let (_, after) = missed();

    let jumps = hold_next(&gate);
    r.send(latest(None, false));
    r.settle().await;
    let refetch = hold_next(&gate);
    r.send(Command::Refresh);
    r.settle().await;
    jumps.add_permits(99);
    r.until(|v| !v.has_newer && v.messages.len() == 2).await;
    history.lock().unwrap().insert("C1".into(), after);
    refetch.add_permits(99);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages), ["one", "two", "missed"]);
}

#[tokio::test(start_paused = true)]
async fn two_windows_on_one_channel_both_reach_the_latest() {
    let (mut f, gw) = three();
    jumpable(&mut f, &[]);
    let gate = f.history_gate.clone();
    let r = start_with(f, gw, &["C1"]).await;
    jumped(&r).await;
    send_in(&r, "C1", jump(A));
    r.until(|v| v.extra["C1"].has_newer && !v.extra["C1"].newer.loading)
        .await;

    let first = hold_next(&gate);
    r.send(latest(None, false));
    r.settle().await;
    let second = hold_next(&gate);
    send_in(&r, "C1", latest(None, false));
    r.settle().await;
    second.add_permits(99);
    r.settle().await;
    first.add_permits(99);
    r.settle().await;
    let v = r.core.view();
    assert!(!v.has_newer && !v.extra["C1"].has_newer);
}

/// Opened on an old message and still loading: a jump to the latest that fails shows the cached
/// page instead of nothing.
#[tokio::test(start_paused = true)]
async fn a_failed_jump_to_latest_shows_the_cached_page() {
    let (mut f, gw) = three();
    jumpable(&mut f, &[]);
    let (older, fails) = (f.older_gate.clone(), f.history_fails.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.open("C2", 2).await;
    let held = hold_next(&older);
    r.send(jump(A));
    r.until(|v| v.has_newer && v.messages.is_empty()).await;
    let offline = slack_api::Error::Slack {
        code: "internal_error".into(),
    };
    fails.lock().unwrap().insert("C1".into(), offline);
    r.send(latest(None, false));
    let v = r.until(|v| !v.messages.is_empty()).await;
    assert_eq!(texts(&v.messages), ["one", "two"]);
    assert!(!v.has_newer);
    held.add_permits(99);
}

#[tokio::test(start_paused = true)]
async fn a_bar_press_keeps_what_was_counted() {
    let (mut f, gw) = fake();
    *f.counts.lock().unwrap() = counts(&[("C1", true, 0, D, A)]);
    let newest = page(&[(C, "U1", "three"), (D, "U2", "four")], true);
    f.history.lock().unwrap().insert("C1".into(), newest);
    let key = |k: &str| ("C1".to_string(), k.to_string());
    f.older.insert(key(A), page(&[(A, "U1", "one")], false));
    let after = page(&[(B, "U1", "two")], true);
    f.older.insert(key(&format!("after:{A}")), after);
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    say(&r, "C1", E, "U1");
    r.until(|v| up(&v.open, A) == new(1)).await;

    r.send(Command::JumpToUnread {
        channel: "C1".into(),
    });
    let v = r.until(|v| v.has_newer && v.messages.len() == 2).await;
    assert_eq!(up(&v.open, A), new(1));
}

#[tokio::test(start_paused = true)]
async fn each_window_and_thread_counts_for_itself() {
    let (mut f, gw) = three();
    jumpable(&mut f, &[]);
    let replies = thread_page((A, "one"), &[(B2, "re")]);
    f.threads.lock().unwrap().insert(A.into(), replies);
    let r = start_with(f, gw, &["C1"]).await;
    jumped(&r).await;
    say(&r, "C1", D, "U1");
    let v = r.until(|v| v.extra["C1"].messages.len() == 3).await;
    let other = &v.extra["C1"];
    assert_eq!(v.messages.len(), 2);
    assert_eq!((up(&v.open, A), up(other, B)), (new(1), new(1)));
    assert_eq!(at(other, D, BOTTOM), None);
    assert_eq!(at(&v.open, B, BOTTOM), new(1));
    // What one window saw is not the other's.
    let elsewhere = seen(other, D);
    assert_eq!(pill(&v.messages, &v.pill, elsewhere, UP), new(1));

    // A thread counts from what it held as it opened; its pane has no read cursor.
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    });
    let thread = |v: &ViewState| {
        let t = v.thread.as_ref()?;
        t.latest_ts.as_ref()?;
        let mut s = SeenTo::default();
        s.shown(&t.pill, A);
        pill(&t.rows, &t.pill, s, UP)
    };
    r.until(|v| thread(v) == LATEST).await;
    r.event(new_message("C1", reply(E, A, "U2", "again")));
    r.until(|v| thread(v) == new(1)).await;
    // Not sent to the channel: not counted there.
    assert_eq!(up(&r.core.view().open, A), new(1));
}

#[test]
fn what_the_pill_says() {
    let words = |p: LatestPill| (p.text(), p.name());
    let both = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        words(LatestPill::New(1)),
        both("1 new message", "1 new message below, go to it")
    );
    assert_eq!(
        words(LatestPill::New(3)),
        both("3 new messages", "3 new messages below, go to them")
    );
    assert_eq!(words(LatestPill::New(99)).0, "99 new messages");
    assert_eq!(words(LatestPill::New(100)).0, "99+ new messages");
    assert_eq!(
        words(LatestPill::Latest),
        both("Latest messages", "Latest messages, go to them")
    );
}
