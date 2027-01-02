//! What counts as read with several windows: only what the one in front shows.

use crate::realtime_support::*;
use crate::windows::*;
use crate::windows_live::{both, start_with};

const F: &str = "1700000600.000100";

pub fn front(r: &Run, win: Option<Win>) {
    r.send(Command::WindowFocus(win));
}

fn conv(channel: &str) -> Option<Win> {
    Some(Win::Conv(channel.into()))
}

pub fn viewed(channel: &str) -> Command {
    let channel = channel.into();
    Command::ViewedLatest { channel }
}

fn seen(channel: &str) -> Command {
    Command::ConversationSeen(Some(channel.into()))
}

/// C1 with B unread, C2 read.
pub fn unread() -> (Fake, UnboundedSender<GatewayEvent>, Calls) {
    let (f, gw) = three();
    *f.counts.lock().unwrap() = counts(&[("C1", true, 0, B, A), ("C2", false, 0, D, D)]);
    let calls = Calls(f.calls.clone());
    (f, gw, calls)
}

pub struct Calls(pub Arc<Mutex<Vec<String>>>);

impl Calls {
    /// The marks sent once every delay is over.
    pub async fn marks(&self) -> Vec<String> {
        tokio::time::sleep(Duration::from_secs(3)).await;
        self.now()
    }

    /// The marks sent so far.
    pub fn now(&self) -> Vec<String> {
        let mut calls = self.0.lock().unwrap().clone();
        calls.retain(|c| c.starts_with("mark "));
        calls
    }
}

/// The channels of the notifications since the last call.
async fn notified(r: &Run) -> Vec<String> {
    r.settle().await;
    let notes = r.core.take_notifications().into_iter();
    notes.map(|n| n.channel).collect()
}

/// The first unread of the bar, and the row under the "New" line.
fn starts(c: &ConvView) -> (Option<&str>, Option<&str>) {
    let line = c.messages.iter().find(|m| m.new_divider);
    let bar = c.unread_bar.as_ref().and_then(|b| b.first.as_deref());
    (bar, line.map(|m| m.ts.as_str()))
}

#[tokio::test(start_paused = true)]
async fn only_the_window_in_front_reads_and_stays_silent() {
    let (f, gw, calls) = unread();
    let r = start_with(f, gw, &["C2"]).await;
    let named = |channel, ts| new_message(channel, msg(ts, "U1", "<@U0> hi"));
    let state = |id| {
        let v = r.core.view();
        (row(&v, id).unread, row(&v, id).mentions)
    };
    front(&r, conv("C2"));
    // A view over the main window is not over the other one.
    r.send(Command::OpenView(ViewKind::Unreads));
    send_in(&r, "C2", viewed("C2"));
    send_in(&r, "C2", seen("C2"));
    r.settle().await;
    r.event(named("C1", E));
    r.event(named("C2", E));
    assert_eq!(notified(&r).await, ["C1"]);
    assert!(r.core.take_announcement().is_some());
    assert_eq!((state("C1"), state("C2")), ((true, 1), (false, 0)));
    send_in(&r, "C2", viewed("C2"));
    assert_eq!(calls.marks().await, [format!("mark C2 {E}")]);

    // The other way round. The covered window changes nothing by what it still says.
    r.send(Command::OpenView(ViewKind::Home));
    front(&r, Some(Win::Main));
    r.send(viewed("C1"));
    send_in(&r, "C2", viewed("C2"));
    r.settle().await;
    r.event(named("C2", F));
    r.event(named("C1", F));
    assert_eq!(notified(&r).await, ["C2"]);
    assert_eq!(state("C2"), (true, 1));
    r.send(viewed("C1"));
    let sent = calls.marks().await;
    assert_eq!(sent[1..], [format!("mark C1 {F}")]);
    assert_eq!((state("C1"), state("C2")), ((false, 0), (true, 1)));
}

/// Both the mark for the newest message and the one for an opened conversation.
#[tokio::test(start_paused = true)]
async fn a_mark_does_not_outlive_its_window_in_front() {
    let (f, gw, calls) = unread();
    let r = start_with(f, gw, &["C2"]).await;
    r.send(Command::OpenChannel("G1".into()));
    r.send(Command::SetChoices(Choices {
        on_view: OnView::LeftOff,
        ..Choices::default()
    }));
    r.open("C1", 2).await;
    r.send(seen("C1"));
    r.send(viewed("C1"));
    tokio::time::sleep(Duration::from_millis(500)).await;
    front(&r, conv("C2"));
    assert_eq!(calls.marks().await, [""; 0]);
    front(&r, Some(Win::Main));
    assert_eq!(calls.marks().await, [format!("mark C1 {B}")]);
}

#[tokio::test(start_paused = true)]
async fn one_channel_in_two_windows_is_read_once_for_both() {
    let (f, gw, calls) = unread();
    let r = start_with(f, gw, &["C1"]).await;
    let v = r.core.view();
    assert!(both(&v).iter().all(|c| starts(c) == (Some(B), Some(B))));
    front(&r, conv("C1"));
    send_in(&r, "C1", viewed("C1"));
    r.send(viewed("C1"));
    assert_eq!(calls.marks().await, [format!("mark C1 {B}")]);
    let v = r.core.view();
    // The bar in front stays until its message is seen; the other one has nothing to say.
    assert_eq!(starts(&v.extra["C1"]), (Some(B), Some(B)));
    assert_eq!(starts(&v.open), (None, Some(B)));
    let channel = || "C1".to_string();
    send_in(&r, "C1", Command::UnreadSeen { channel: channel() });

    // Seen in front as it comes: new in neither.
    r.event(new_message("C1", msg(C, "U1", "watched")));
    r.settle().await;
    let v = r.core.view();
    assert!(both(&v).iter().all(|c| starts(c) == (None, Some(B))));
    assert!(!row(&v, "C1").unread);

    // Both covered: new in both, told once.
    front(&r, None);
    r.event(new_message("C1", msg(D, "U1", "<@U0> away")));
    assert_eq!(notified(&r).await, ["C1"]);
    let v = r.core.view();
    assert!(both(&v).iter().all(|c| starts(c) == (Some(D), Some(D))));
    assert_eq!(row(&v, "C1").mentions, 1);

    // Read on the phone.
    r.event(Event::Marked {
        channel: channel(),
        ts: D.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    });
    let v = r.until(|v| !row(v, "C1").unread).await;
    assert!(both(&v).iter().all(|c| starts(c) == (None, Some(D))));
}

#[tokio::test(start_paused = true)]
async fn marked_unread_in_one_window_stays_so_in_the_other() {
    let (f, gw, calls) = unread();
    let r = start_with(f, gw, &["C1"]).await;
    let channel = || "C1".to_string();
    r.send(Command::MarkRead { channel: channel() });
    let v = r.until(|v| !row(v, "C1").unread).await;
    assert!(both(&v).iter().all(|c| c.unread_bar.is_none()));
    let ts = B.to_string();
    send_in(
        &r,
        "C1",
        Command::MarkUnread {
            channel: channel(),
            ts,
        },
    );
    r.send(viewed("C1"));
    assert_eq!(calls.marks().await.len(), 2);
    let v = r.core.view();
    assert!(row(&v, "C1").unread);
    assert!(both(&v).iter().all(|c| starts(c) == (Some(B), Some(B))));
    // Opened again, it is looked at.
    r.open("C2", 2).await;
    r.open("C1", 2).await;
    r.send(viewed("C1"));
    assert_eq!(calls.marks().await[2..], [format!("mark C1 {B}")]);
}

#[tokio::test(start_paused = true)]
async fn a_page_for_one_window_marks_nothing_for_the_other() {
    let (f, gw, calls) = unread();
    let gate = f.history_gate.clone();
    let r = start(f, gw).await;
    r.send(Command::SetChoices(Choices {
        on_view: OnView::LeftOff,
        ..Choices::default()
    }));
    let page = hold_next(&gate);
    r.send(Command::OpenChannel("C1".into()));
    r.send(seen("C1"));
    front(&r, conv("C1"));
    r.send(open("C1"));
    r.settle().await;
    page.add_permits(9);
    r.until(|v| v.messages.len() == 2 && v.extra["C1"].messages.len() == 2)
        .await;
    assert_eq!(calls.marks().await, [""; 0]);
    front(&r, Some(Win::Main));
    assert_eq!(calls.marks().await, [format!("mark C1 {B}")]);
}

#[tokio::test(start_paused = true)]
async fn leaving_one_window_keeps_the_take_back_of_the_other() {
    let (f, gw, _) = unread();
    let r = start_with(f, gw, &["C2"]).await;
    r.send(send_text("C1", "one more"));
    send_in(&r, "C2", send_text("C2", "two more"));
    r.until(|v| v.messages.len() == 3 && v.extra["C2"].messages.len() == 3)
        .await;
    r.settle().await;
    front(&r, conv("C2"));
    send_in(&r, "C2", Command::ConversationSeen(None));
    send_in(&r, "C2", Command::TakeBack("C2".into()));
    r.send(Command::TakeBack("C1".into()));
    let v = r.until(|v| v.taken_back == 1).await;
    assert_eq!((v.messages.len(), v.extra["C2"].messages.len()), (2, 3));
}

/// Opened with nothing unread, so no bar or line is there to stay.
#[tokio::test(start_paused = true)]
async fn seen_in_front_is_new_in_no_covered_window() {
    let (f, gw) = three();
    *f.counts.lock().unwrap() = counts(&[("C1", false, 0, B, B)]);
    let r = start_with(f, gw, &["C1"]).await;
    front(&r, conv("C1"));
    send_in(&r, "C1", viewed("C1"));
    r.settle().await;
    r.event(new_message("C1", msg(C, "U1", "watched")));
    let v = r
        .until(|v| both(v).iter().all(|c| c.messages.len() == 3))
        .await;
    assert_eq!(starts(&v.open), (None, None));
    front(&r, None);
    r.event(new_message("C1", msg(D, "U1", "away")));
    let v = r
        .until(|v| both(v).iter().all(|c| c.messages.len() == 4))
        .await;
    assert_eq!(starts(&v.open), (Some(D), Some(D)));
}

#[tokio::test(start_paused = true)]
async fn mark_all_read_ends_the_bar_in_every_window() {
    let (f, gw, _) = unread();
    let r = start_with(f, gw, &["C1"]).await;
    let v = r.core.view();
    assert!(both(&v).iter().all(|c| c.unread_bar.is_some()));
    r.send(Command::MarkAllRead);
    let v = r.until(|v| !row(v, "C1").unread).await;
    assert!(both(&v).iter().all(|c| c.unread_bar.is_none()));
}

#[tokio::test(start_paused = true)]
async fn a_window_opened_again_is_not_in_front_by_itself() {
    let (f, gw, calls) = unread();
    let r = start_with(f, gw, &["C1"]).await;
    front(&r, conv("C1"));
    r.send(close("C1"));
    r.until(|v| v.extra.is_empty()).await;
    r.send(open("C1"));
    r.until(|v| extra(v, "C1").is_some_and(|t| t.len() == 2))
        .await;
    send_in(&r, "C1", viewed("C1"));
    assert_eq!(calls.marks().await, [""; 0]);
    r.event(new_message("C1", msg(C, "U1", "<@U0> hi")));
    assert_eq!(notified(&r).await, ["C1"]);
}

/// The sidebar shows it read at once, so Slack is told also when the window leaves before the
/// second is over.
#[tokio::test(start_paused = true)]
async fn what_counted_as_read_is_marked_as_its_window_leaves() {
    let (f, gw) = three();
    *f.counts.lock().unwrap() = counts(&[("C1", false, 0, B, B), ("C2", false, 0, D, D)]);
    let calls = Calls(f.calls.clone());
    let r = start_with(f, gw, &["C2"]).await;
    front(&r, conv("C2"));
    send_in(&r, "C2", viewed("C2"));
    r.settle().await;
    r.event(new_message("C2", msg(E, "U1", "watched")));
    r.settle().await;
    send_in(&r, "C2", viewed("C2"));
    r.send(close("C2"));
    assert_eq!(calls.marks().await, [format!("mark C2 {E}")]);

    front(&r, Some(Win::Main));
    r.send(viewed("C1"));
    r.settle().await;
    r.event(new_message("C1", msg(E, "U1", "watched")));
    r.settle().await;
    // Not even reported yet.
    front(&r, None);
    assert_eq!(calls.marks().await[1..], [format!("mark C1 {E}")]);

    // Marked unread within the second: nothing but that goes out.
    front(&r, Some(Win::Main));
    r.send(viewed("C1"));
    r.settle().await;
    r.event(new_message("C1", msg(F, "U1", "later")));
    r.settle().await;
    r.send(viewed("C1"));
    let (channel, ts) = ("C1".into(), F.into());
    r.send(Command::MarkUnread { channel, ts });
    front(&r, None);
    assert_eq!(calls.marks().await.len(), 3);
    assert!(row(&r.core.view(), "C1").unread);
}

/// C1 and C2 read; `E` came to C1 while its end was in view, so the second still runs. The last
/// is what Slack counts.
pub async fn watched() -> (
    Run,
    UnboundedSender<GatewayEvent>,
    Calls,
    Arc<Mutex<Counts>>,
) {
    watched_on(three()).await
}

pub async fn watched_on(
    (f, gw): (Fake, UnboundedSender<GatewayEvent>),
) -> (
    Run,
    UnboundedSender<GatewayEvent>,
    Calls,
    Arc<Mutex<Counts>>,
) {
    *f.counts.lock().unwrap() = counts(&[("C1", false, 0, B, B), ("C2", false, 0, D, D)]);
    let slack = f.counts.clone();
    let calls = Calls(f.calls.clone());
    let r = start_with(f, gw.clone(), &[]).await;
    front(&r, Some(Win::Main));
    r.send(viewed("C1"));
    r.settle().await;
    r.event(new_message("C1", msg(E, "U1", "watched")));
    r.settle().await;
    r.send(viewed("C1"));
    (r, gw, calls, slack)
}

pub fn scrolled_away(channel: &str) -> Command {
    let channel = channel.into();
    Command::ScrolledAway { channel }
}

#[tokio::test(start_paused = true)]
async fn what_counted_as_read_is_marked_after_scrolling_up() {
    let (r, _gw, calls, _) = watched().await;
    r.send(scrolled_away("C1"));
    r.settle().await;
    r.event(new_message("C1", msg(F, "U1", "<@U0> not seen")));
    assert_eq!(calls.marks().await, [format!("mark C1 {E}")]);
    let v = r.core.view();
    assert_eq!((row(&v, "C1").unread, row(&v, "C1").mentions), (true, 1));
}

#[tokio::test(start_paused = true)]
async fn what_counted_as_read_is_marked_after_switching() {
    for leave in [
        Command::OpenChannel("C2".into()),
        Command::OpenView(ViewKind::Unreads),
    ] {
        let (r, _gw, calls, _) = watched().await;
        r.send(leave);
        r.settle().await;
        r.event(new_message("C1", msg(F, "U1", "not seen")));
        assert_eq!(calls.marks().await, [format!("mark C1 {E}")]);
        assert!(row(&r.core.view(), "C1").unread);
    }
}

#[tokio::test(start_paused = true)]
async fn marked_unread_and_left_stays_unread() {
    let (r, _gw, calls, _) = watched().await;
    let (channel, ts) = ("C1".into(), E.into());
    r.send(Command::MarkUnread { channel, ts });
    r.send(Command::OpenChannel("C2".into()));
    r.send(Command::OpenChannel("C1".into()));
    assert_eq!(calls.marks().await.len(), 1);
    assert!(row(&r.core.view(), "C1").unread);
}

/// What another device said since, in the second or after it, ends what was owed.
#[tokio::test(start_paused = true)]
async fn marked_unread_on_another_device_is_owed_no_more() {
    let switch = |channel: &str| Command::OpenChannel(channel.into());
    let phone = || Event::Marked {
        channel: "C1".into(),
        ts: B.into(),
        unread_count: Some(1),
        mention_count: Some(0),
    };
    // Within the second, then left.
    let (r, _gw, calls, _) = watched().await;
    r.event(phone());
    r.settle().await;
    r.send(switch("C2"));
    assert_eq!(calls.marks().await, [""; 0]);

    // After the mark went out, then passed through.
    let (r, _gw, calls, _) = watched().await;
    assert_eq!(calls.marks().await.len(), 1);
    r.event(phone());
    r.settle().await;
    r.send(switch("C2"));
    r.send(switch("C1"));
    r.send(viewed("C1"));
    r.send(switch("C2"));
    assert_eq!(calls.marks().await.len(), 1);

    // Learned from the counts after a lost link.
    let (r, _gw, calls, slack) = watched().await;
    *slack.lock().unwrap() = counts(&[("C1", true, 0, E, B)]);
    reconnect(&r).await;
    r.until(|v| row(v, "C1").unread).await;
    r.send(switch("C2"));
    assert_eq!(calls.marks().await, [""; 0]);
}

/// A page asked for before the link was lost answers first after it is back.
#[tokio::test(start_paused = true)]
async fn a_page_from_before_a_lost_link_leaves_the_gap_open() {
    let (f, gw) = three();
    *f.counts.lock().unwrap() = counts(&[("C1", false, 0, B, B)]);
    let (history, gate) = (f.history.clone(), f.history_gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    front(&r, Some(Win::Main));
    let older = hold_next(&gate);
    r.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    let newer = hold_next(&gate);
    reconnect(&r).await;
    r.settle().await;
    older.add_permits(1);
    r.settle().await;
    let missed = page(&[(B, "U2", "two"), (F, "U1", "missed")], true);
    history.lock().unwrap().insert("C1".into(), missed);
    newer.add_permits(1);
    let v = r.until(|v| v.messages.len() == 3).await;
    let ask = v.rows_asked.expect("core asks for the rows");
    r.send(Command::RowsShown { ask, shown: vec![] });
    r.settle().await;
    assert_eq!(starts(&r.core.view().open), (Some(F), Some(F)));
}

/// Nor does such a page start the second of an opened conversation.
#[tokio::test(start_paused = true)]
async fn a_page_from_before_a_lost_link_starts_no_open_mark() {
    let (f, gw, calls) = unread();
    let gate = f.history_gate.clone();
    let r = start(f, gw).await;
    r.send(Command::SetChoices(Choices {
        on_view: OnView::LeftOff,
        ..Choices::default()
    }));
    front(&r, Some(Win::Main));
    let older = hold_next(&gate);
    r.send(Command::OpenChannel("C1".into()));
    r.send(seen("C1"));
    r.settle().await;
    let newer = hold_next(&gate);
    reconnect(&r).await;
    r.settle().await;
    older.add_permits(1);
    r.until(|v| v.messages.len() == 2).await;
    assert_eq!(calls.marks().await, [""; 0]);
    newer.add_permits(1);
    assert_eq!(calls.marks().await, [format!("mark C1 {B}")]);
}
