//! Conversations in windows of their own, beside the main window's.

use crate::realtime_support::*;

/// C1 with A and B, C2 with C and D, G1 with E; each has an older page.
pub fn three() -> (Fake, UnboundedSender<GatewayEvent>) {
    let (mut f, gw) = fake();
    {
        let mut h = f.history.lock().unwrap();
        h.insert(
            "C1".into(),
            page(&[(A, "U1", "one"), (B, "U2", "two")], true),
        );
        h.insert(
            "C2".into(),
            page(&[(C, "U1", "three"), (D, "U2", "four")], true),
        );
        h.insert("G1".into(), page(&[(E, "U1", "five")], false));
    }
    let old = |text| page(&[("1700000050.000100", "U1", text)], false);
    f.older = HashMap::from([
        (("C1".into(), A.into()), old("before one")),
        (("C2".into(), C.into()), old("before three")),
    ]);
    (f, gw)
}

pub fn open(channel: &str) -> Command {
    Command::Window(WindowCommand::Open(channel.into()))
}

pub fn close(channel: &str) -> Command {
    Command::Window(WindowCommand::Close(channel.into()))
}

/// Sends to the window of `channel`.
pub fn send_in(r: &Run, channel: &str, cmd: Command) {
    r.core.send_in(&Win::Conv(channel.into()), cmd);
}

pub fn thread(channel: &str, ts: &str) -> Command {
    Command::OpenThread {
        channel: channel.into(),
        ts: ts.into(),
    }
}

/// The texts in the window of `channel`; `None` when there is none.
pub fn extra(v: &ViewState, channel: &str) -> Option<Vec<String>> {
    v.extra.get(channel).map(|c| texts(&c.messages))
}

/// Holds the calls from now on behind a gate of their own.
pub fn hold_next(gate: &Gate) -> Arc<Semaphore> {
    hold(gate);
    gate.lock().unwrap().clone().unwrap()
}

#[tokio::test(start_paused = true)]
async fn two_conversations_load_with_answers_in_swapped_order() {
    let (f, gw) = three();
    let (history, older) = (f.history_gate.clone(), f.older_gate.clone());
    let r = start(f, gw).await;
    let first = hold_next(&history);
    r.send(open("C2"));
    r.settle().await;
    let second = hold_next(&history);
    r.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    second.add_permits(9);
    let v = r.until(|v| v.messages.len() == 2).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
    assert_eq!(extra(&v, "C2"), Some(vec![]));
    first.add_permits(9);
    let v = r.until(|v| extra(v, "C2") != Some(vec![])).await;
    assert_eq!(extra(&v, "C2").unwrap(), ["three", "four"]);
    assert_eq!(v.extra["C2"].channel_title, "#news");
    assert_eq!(texts(&v.messages), ["one", "two"]);

    let first = hold_next(&older);
    r.send(Command::LoadOlder);
    r.settle().await;
    let second = hold_next(&older);
    send_in(&r, "C2", Command::LoadOlder);
    r.settle().await;
    second.add_permits(9);
    let v = r.until(|v| v.extra["C2"].messages.len() == 3).await;
    assert_eq!(v.messages.len(), 2);
    first.add_permits(9);
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(texts(&v.messages), ["before one", "one", "two"]);
    let two = extra(&v, "C2").unwrap();
    assert_eq!(two, ["before three", "three", "four"]);
}

#[tokio::test(start_paused = true)]
async fn an_answer_after_a_close_is_dropped() {
    let (f, gw) = three();
    let (gate, answers) = (f.history_gate.clone(), f.history.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let first = hold_next(&gate);
    r.send(open("G1"));
    r.settle().await;
    r.send(close("G1"));
    r.until(|v| v.extra.is_empty()).await;
    first.add_permits(9);
    r.settle().await;
    let v = r.core.view();
    assert!(v.extra.is_empty());
    assert_eq!(texts(&v.messages), ["one", "two"]);

    // Closed and opened again: only the second opening's answer counts.
    let old = hold_next(&gate);
    r.send(open("C2"));
    r.settle().await;
    r.send(close("C2"));
    let new = hold_next(&gate);
    r.send(open("C2"));
    r.settle().await;
    old.add_permits(9);
    r.settle().await;
    assert_eq!(extra(&r.core.view(), "C2"), Some(vec![]));
    let fresh = page(&[(E, "U1", "fresh")], false);
    answers.lock().unwrap().insert("C2".into(), fresh);
    new.add_permits(9);
    r.until(|v| extra(v, "C2") == Some(vec!["fresh".into()]))
        .await;
}

#[tokio::test(start_paused = true)]
async fn one_channel_in_two_windows_pages_apart() {
    let (f, gw) = three();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(open("C1"));
    r.until(|v| v.extra.get("C1").is_some_and(|c| c.messages.len() == 2))
        .await;
    send_in(&r, "C1", Command::LoadOlder);
    let v = r.until(|v| v.extra["C1"].messages.len() == 3).await;
    assert_eq!(texts(&v.messages), ["one", "two"]);
    // Opening it again changes nothing.
    r.send(open("C1"));
    r.settle().await;
    assert_eq!(r.core.view().extra["C1"].messages.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_thread_in_a_window_leaves_the_main_one_alone() {
    let (f, gw) = three();
    f.threads.lock().unwrap().extend([
        (A.to_string(), thread_page((A, "one"), &[(B, "to one")])),
        (C.to_string(), thread_page((C, "three"), &[(D, "to three")])),
    ]);
    let gate = f.replies_gate.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(open("C2"));
    r.until(|v| extra(v, "C2").is_some_and(|t| t.len() == 2))
        .await;
    // The answers come in the other order.
    let first = hold_next(&gate);
    r.send(thread("C1", A));
    r.settle().await;
    let second = hold_next(&gate);
    send_in(&r, "C2", thread("C2", C));
    r.settle().await;
    second.add_permits(9);
    r.settle().await;
    first.add_permits(9);
    r.settle().await;
    let said = |c: &ConvView| texts(&c.thread.as_ref().unwrap().rows);
    let v = r.core.view();
    assert_eq!(said(&v.open), ["one", "to one"]);
    assert_eq!(said(&v.extra["C2"]), ["three", "to three"]);

    // A view over the main conversation stays, and so does its search.
    r.send(Command::OpenView(ViewKind::Unreads));
    r.send(Command::Search {
        query: "one".into(),
        tab: SearchTab::Messages,
        page: 1,
    });
    r.until(|v| v.view.is_some() && v.search.is_some()).await;
    let jump = Command::JumpToMessage {
        channel: "C2".into(),
        ts: C.into(),
        thread_ts: None,
    };
    send_in(&r, "C2", jump);
    send_in(&r, "C2", Command::CloseThread);
    let v = r.until(|v| v.extra["C2"].thread.is_none()).await;
    assert_eq!(said(&v.open), ["one", "to one"]);
    assert!(v.view.is_some() && v.search.is_some());
    assert_eq!(v.selected.as_deref(), Some("C1"));
    assert_eq!(v.recents, ["C1"]);
}

/// The second that marks an opened conversation read runs apart in each window, in front only.
#[tokio::test(start_paused = true)]
async fn the_open_timers_do_not_end_each_other() {
    let (f, gw) = three();
    *f.counts.lock().unwrap() = counts(&[("C1", true, 0, B, A), ("C2", true, 0, D, C)]);
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.send(Command::SetChoices(Choices {
        on_view: OnView::LeftOff,
        ..Choices::default()
    }));
    r.send(Command::OpenChannel("C1".into()));
    r.send(Command::ConversationSeen(Some("C1".into())));
    r.send(open("C2"));
    send_in(&r, "C2", Command::ConversationSeen(Some("C2".into())));
    let v = r.until(|v| !row(v, "C1").unread).await;
    assert!(row(&v, "C2").unread);
    r.send(Command::WindowFocus(Some(Win::Conv("C2".into()))));
    r.until(|v| !row(v, "C2").unread).await;
    r.settle().await;
    let mut marks = calls.lock().unwrap().clone();
    marks.retain(|c| c.starts_with("mark "));
    marks.sort();
    assert_eq!(marks, [format!("mark C1 {B}"), format!("mark C2 {D}")]);
}

#[tokio::test(start_paused = true)]
async fn a_channel_left_or_archived_closes_only_its_window() {
    let (f, gw) = three();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let left = |channel: String| Event::Left { channel };
    let archived = |channel| Event::ChannelArchived {
        channel,
        archived: true,
    };
    for gone in [&left as &dyn Fn(String) -> Event, &archived] {
        r.send(open("C2"));
        r.send(open("G1"));
        r.until(|v| v.extra.len() == 2 && has_row(v, "C2")).await;
        r.event(gone("C2".into()));
        let v = r.until(|v| !v.extra.contains_key("C2")).await;
        assert_eq!(extra(&v, "G1").unwrap(), ["five"]);
        assert_eq!(v.selected.as_deref(), Some("C1"));
        // Joined again elsewhere.
        r.send(Command::Refresh);
        r.until(|v| has_row(v, "C2")).await;
    }
    // What is not known opens nothing.
    r.send(open("C9"));
    let v = r.until(|v| v.toast.is_some()).await;
    assert!(!v.extra.contains_key("C9"));
    assert_eq!(v.selected.as_deref(), Some("C1"));
}

#[tokio::test(start_paused = true)]
async fn a_dm_a_sync_lacks_keeps_its_window() {
    let (f, gw) = three();
    let (boot, boot_gate) = (f.boot.clone(), f.boot_gate.clone());
    let r = start(f, gw).await;
    r.send(open("D1"));
    let v = r
        .until(|v| extra(v, "D1").is_some_and(|t| t.len() == 1))
        .await;
    let title = v.extra["D1"].channel_title.clone();
    assert!(!title.is_empty());
    // Closed on another device.
    list_open(&boot, "D1", false);
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    r.send(Command::Refresh);
    r.settle().await;
    let v = r.core.view();
    assert!(!has_row(&v, "D1"));
    assert_eq!(extra(&v, "D1").unwrap(), ["hi"]);
    assert_eq!(v.extra["D1"].channel_title, title);

    // Closed here, and opened in a window during a sync that read it as closed.
    r.send(Command::CloseConversation {
        channel: "G1".into(),
    });
    r.settle().await;
    hold(&boot_gate);
    r.send(Command::Refresh);
    r.settle().await;
    r.send(open("G1"));
    r.settle().await;
    release(&boot_gate);
    r.settle().await;
    let v = r.core.view();
    assert!(has_row(&v, "G1"));
    assert_eq!(extra(&v, "G1").unwrap(), ["five"]);
}

/// The app draws a window from this: its own conversation, nothing the main window has over it.
#[tokio::test(start_paused = true)]
async fn a_windows_view_shows_its_conversation_only() {
    let (f, gw) = three();
    let r = start(f, gw).await;
    r.send(open("C2"));
    r.send(Command::OpenView(ViewKind::Threads));
    let v = r
        .until(|v| v.view.is_some() && extra(v, "C2").is_some_and(|t| t.len() == 2))
        .await;
    let own = v.for_window((*v.extra["C2"]).clone());
    assert_eq!(own.selected.as_deref(), Some("C2"));
    assert_eq!(texts(&own.messages), ["three", "four"]);
    assert!(own.view.is_none() && own.extra.is_empty());
    assert_eq!(own.team_id, v.team_id);
}

fn slash(channel: &str, text: &str) -> Command {
    Command::RunSlash {
        conversation: channel.into(),
        thread: None,
        doc: slack_core::Doc::from_mrkdwn(text),
    }
}

/// `/msg` opens its conversation in the main window, which is then to come forward. A command
/// says which window it was sent from.
#[tokio::test(start_paused = true)]
async fn a_command_from_a_window_says_so_and_what_it_opens_brings_the_main_one_forward() {
    let (f, gw) = three();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(open("C2"));
    r.until(|v| extra(v, "C2").is_some_and(|c| c.len() == 2))
        .await;
    let opened = |v: &ViewState| {
        let o = v.slash_open.clone();
        o.map(|o| (o.seq, o.open, o.window))
    };

    // Its own conversation: nothing opens.
    send_in(&r, "C2", slash("C2", "/msg #news here"));
    r.until(|v| extra(v, "C2").unwrap().contains(&"here".into()))
        .await;
    let v = r.core.view();
    assert_eq!((opened(&v), v.selected.as_deref()), (None, Some("C1")));

    // Another view in the main window meanwhile cancels nothing.
    send_in(&r, "C2", slash("C2", "/browse"));
    let from = Some("C2".to_string());
    let v = r.until(|v| v.slash_open.is_some()).await;
    assert_eq!(opened(&v), Some((1, SlashOpen::Channels, from.clone())));
    r.open("G1", 1).await;
    send_in(&r, "C2", slash("C2", "/msg #general there"));
    let v = r.until(|v| v.selected.as_deref() == Some("C1")).await;
    assert_eq!(opened(&v), Some((2, SlashOpen::MainWindow, from)));
    r.send(slash("C1", "/browse"));
    let v = r.until(|v| opened(v).is_some_and(|o| o.0 == 3)).await;
    assert_eq!(opened(&v), Some((3, SlashOpen::Channels, None)));
}
