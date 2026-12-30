//! The threads of the Threads view follow what happens to them, and take actions.

use super::*;

fn list(v: &ViewState) -> &[ThreadItem] {
    let list = v.view.as_ref().and_then(|d| d.threads());
    list.map_or(&[], |l| &l.items)
}

fn item<'a>(v: &'a ViewState, root: &str) -> Option<&'a ThreadItem> {
    list(v).iter().find(|i| i.thread_ts == root)
}

fn text(m: &MessageRow) -> String {
    let words = m.spans.iter().map(|s| match s {
        Span::Text { text, .. } => text.clone(),
        other => format!("{other:?}"),
    });
    words.collect()
}

/// The replies of thread `root` as listed.
fn replies(v: &ViewState, root: &str) -> Vec<String> {
    item(v, root).map_or(vec![], |i| i.replies().iter().map(|m| text(m)).collect())
}

fn hidden(v: &ViewState, root: &str) -> Option<u32> {
    item(v, root).map(|i| i.hidden)
}

/// Listed message `ts` of thread `root`.
fn listed<'a>(v: &'a ViewState, root: &str, ts: &str) -> Option<&'a MessageRow> {
    let i = item(v, root)?;
    i.rows.iter().find(|m| m.ts == ts).map(|m| &**m)
}

/// C2 opened, then the Threads view with its first page: R3 unread, R2 unread, R1.
async fn listing(s: Shared) -> Run {
    let r = start_with(s, store_at(None)).await;
    r.open("C2").await;
    r.show(ViewKind::Threads).await;
    r.until(|v| threads(v).len() == 3).await;
    r
}

async fn loaded_list() -> Run {
    listing(Shared::default()).await
}

fn event(r: &Run, e: Event) {
    r.gw.send(GatewayEvent::Event(e)).unwrap();
}

fn reply(ts: &str, root: &str, user: &str, text: &str) -> Message {
    Message {
        thread_ts: Some(root.into()),
        ..msg(ts, user, text)
    }
}

fn arrives(r: &Run, m: Message) {
    let channel = "C1".into();
    event(
        r,
        Event::Message {
            channel,
            message: m,
        },
    );
}

fn deleted(r: &Run, ts: &str) {
    let (channel, ts) = ("C1".into(), ts.into());
    event(r, Event::MessageDeleted { channel, ts });
}

fn send(r: &Run, root: &str, text: &str) {
    r.send(Command::Send {
        channel: "C1".into(),
        thread_ts: Some(root.into()),
        text: text.into(),
        broadcast: false,
    });
}

fn react(r: &Run, ts: &str) {
    r.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: ts.into(),
        name: "eyes".into(),
    });
}

fn delete(r: &Run, ts: &str) {
    r.send(Command::Delete {
        channel: "C1".into(),
        ts: ts.into(),
    });
}

#[tokio::test(start_paused = true)]
async fn a_listed_row_takes_a_reaction_an_edit_and_a_delete() {
    let r = loaded_list().await;
    react(&r, T6);
    r.until(|v| listed(v, R3, T6).is_some_and(|m| m.reactions.len() == 1))
        .await;
    r.send(Command::Edit {
        channel: "C1".into(),
        ts: T6.into(),
        text: "better".into(),
    });
    r.until(|v| listed(v, R3, T6).is_some_and(|m| m.edited && text(m) == "better"))
        .await;
    assert_eq!(hidden(&r.core.view(), R3), Some(1));
    delete(&r, T6);
    let v = r.until(|v| listed(v, R3, T6).is_none()).await;
    // The root counts the deleted reply until Slack says otherwise.
    assert_eq!((hidden(&v, R3), threads(&v)[0].1), (Some(1), 1));
    r.settle().await;
    let sent = [
        format!("react C1 {T6} eyes"),
        format!("edit C1 {T6} better"),
        format!("delete C1 {T6}"),
    ];
    assert_eq!(*r.s.writes.lock().unwrap(), sent);
    let mut root = thread(R3, T2, true).root;
    root.reply_count = 2;
    let channel = "C1".into();
    event(
        &r,
        Event::MessageChanged {
            channel,
            message: root,
        },
    );
    r.settle().await;
    let v = r.core.view();
    assert_eq!((hidden(&v, R3), replies(&v, R3).len()), (Some(1), 1));
}

#[tokio::test(start_paused = true)]
async fn a_refused_change_of_a_listed_row_is_undone() {
    let r = loaded_list().await;
    r.s.refuse.store(true, Ordering::SeqCst);
    let before = list(&r.core.view()).to_vec();
    react(&r, T6);
    r.until(|v| v.toast.is_some()).await;
    r.send(Command::Edit {
        channel: "C1".into(),
        ts: T6.into(),
        text: "worse".into(),
    });
    r.settle().await;
    delete(&r, T6);
    r.settle().await;
    delete(&r, R3);
    r.settle().await;
    assert_eq!(r.s.writes.lock().unwrap().len(), 4);
    assert_eq!(list(&r.core.view()), before);
}

#[tokio::test(start_paused = true)]
async fn a_deleted_root_takes_its_item_until_its_tombstone_comes() {
    let r = loaded_list().await;
    delete(&r, R3);
    r.until(|v| item(v, R3).is_none()).await;
    let mut root = thread(R3, T6, true).root;
    root.subtype = Some("tombstone".into());
    root.text = "This message was deleted.".into();
    let channel = "C1".into();
    event(
        &r,
        Event::MessageChanged {
            channel,
            message: root,
        },
    );
    let v = r.until(|v| item(v, R3).is_some()).await;
    assert_eq!(replies(&v, R3).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_listed_thread_shows_what_happens_live() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let r = start_with(Shared::default(), store_at(Some(&path))).await;
    r.open("C2").await;
    r.show(ViewKind::Threads).await;
    r.until(|v| threads(v).len() == 3).await;
    let new = "1700000700.000000";
    arrives(&r, reply(new, R1, "U1", "news"));
    // R1 is unread now, and stays where it was.
    let order = [(R3.into(), 2), (R2.into(), 2), (R1.into(), 1)];
    let v = r.until(|v| threads(v) == order).await;
    assert_eq!(replies(&v, R1).last().unwrap(), "news");
    let root = |v: &ViewState| item(v, R1).map(|i| i.root().reply_count);
    assert_eq!((root(&v), hidden(&v, R1)), (Some(4), Some(1)));
    // Told twice: shown and counted once.
    arrives(&r, reply(new, R1, "U1", "news"));
    // Of a thread that is not listed: nothing changes.
    arrives(&r, reply("1700000701.000000", T1, "U1", "elsewhere"));
    r.settle().await;
    assert_eq!(threads(&r.core.view()), order);
    let (channel, ts) = (String::from("C1"), String::from(new));
    event(
        &r,
        Event::ReactionAdded {
            channel: channel.clone(),
            ts: ts.clone(),
            name: "eyes".into(),
            user: "U2".into(),
        },
    );
    // A listed message the cache never had.
    event(
        &r,
        Event::ReactionAdded {
            channel: channel.clone(),
            ts: T5.into(),
            name: "eyes".into(),
            user: "U2".into(),
        },
    );
    let mut edited = reply(new, R1, "U1", "old news");
    edited.edited = true;
    event(
        &r,
        Event::MessageChanged {
            channel,
            message: edited,
        },
    );
    r.until(|v| {
        let reacted = |ts| listed(v, R1, ts).is_some_and(|m| m.reactions.len() == 1);
        reacted(new) && reacted(T5) && replies(v, R1).last().unwrap() == "old news"
    })
    .await;
    // P5: what only a view fetched stays out of the cache.
    let other = Store::open(&path).unwrap();
    assert!(other.message("C1", new).unwrap().is_some());
    assert!(other.message("C1", T5).unwrap().is_none());
    assert!(other.message("C1", R1).unwrap().is_none());
    deleted(&r, new);
    let v = r.until(|v| threads(v)[2] == (R1.into(), 0)).await;
    assert_eq!((replies(&v, R1).len(), hidden(&v, R1)), (2, Some(1)));
}

#[tokio::test(start_paused = true)]
async fn a_busy_thread_shows_its_newest_replies() {
    let r = loaded_list().await;
    for n in 0..25 {
        let ts = format!("17000007{n:02}.000000");
        arrives(&r, reply(&ts, R1, "U1", &format!("n{n}")));
    }
    let v = r.until(|v| threads(v)[2].1 == 25).await;
    let shown = replies(&v, R1);
    assert_eq!((shown.len(), shown[19].as_str()), (20, "n24"));
    assert_eq!(hidden(&v, R1), Some(8));
}

/// A reply a full card pushed out while its delete was confirmed.
#[tokio::test(start_paused = true)]
async fn a_delete_without_a_loaded_copy_is_sent_and_counts_nothing_off() {
    let r = loaded_list().await;
    let ts = |n: u32| format!("17000007{n:02}.000000");
    for n in 0..25 {
        arrives(&r, reply(&ts(n), R1, "U1", &format!("n{n}")));
    }
    r.until(|v| threads(v)[2].1 == 25).await;
    delete(&r, &ts(0));
    r.settle().await;
    arrives(&r, reply(&ts(25), R1, "U1", "n25"));
    let v = r.until(|v| threads(v)[2].1 == 26).await;
    assert_eq!(hidden(&v, R1), Some(9));
    let sent = r.s.writes.lock().unwrap().clone();
    assert_eq!(sent, [format!("delete C1 {}", ts(0))]);
}

#[tokio::test(start_paused = true)]
async fn a_reply_to_a_listed_thread_is_pending_then_sent_once() {
    let r = loaded_list().await;
    r.s.posts_land.store(true, Ordering::SeqCst);
    hold(&r.s.post_gate);
    send(&r, R3, "mine");
    let v = r.until(|v| replies(v, R3).len() == 3).await;
    let row = item(&v, R3).unwrap().replies()[2].clone();
    assert_eq!(row.send_state, SendState::Pending);
    assert_eq!(hidden(&v, R3), Some(1));
    // Sent, not yet: the thread is as unread as before.
    assert_eq!(threads(&v)[0], (R3.into(), 2));
    // The socket is faster than the answer.
    arrives(&r, reply(POSTED, R3, ME, "mine"));
    r.until(|v| listed(v, R3, POSTED).is_some()).await;
    assert_eq!(replies(&r.core.view(), R3).len(), 3);
    release(&r.s.post_gate);
    // Sending marks the thread read, there too.
    r.until(|v| threads(v)[0] == (R3.into(), 0)).await;
    r.settle().await;
    let v = r.core.view();
    assert_eq!((replies(&v, R3).len(), hidden(&v, R3)), (3, Some(1)));
    let mark = ("C1".into(), R3.into(), POSTED.into(), true);
    assert_eq!(*r.s.thread_marks.lock().unwrap(), [mark]);
    // A read thread needs no mark.
    send(&r, R1, "also");
    r.until(|v| listed(v, R1, POSTED).is_some()).await;
    r.settle().await;
    assert_eq!(r.s.thread_marks.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_failed_reply_is_sent_again_or_dropped() {
    let r = loaded_list().await;
    let failed = |v: &ViewState| {
        let last = item(v, R3)?.replies().last()?;
        last.local_id
            .filter(|_| last.send_state == SendState::Failed)
    };
    send(&r, R3, "mine");
    let v = r.until(|v| failed(v).is_some()).await;
    assert_eq!(threads(&v)[0], (R3.into(), 2));
    let local_id = failed(&v).unwrap();
    r.s.posts_land.store(true, Ordering::SeqCst);
    r.send(Command::RetrySend { local_id });
    let v = r.until(|v| listed(v, R3, POSTED).is_some()).await;
    assert_eq!(replies(&v, R3).len(), 3);
    r.s.posts_land.store(false, Ordering::SeqCst);
    send(&r, R3, "again");
    let v = r.until(|v| failed(v).is_some()).await;
    let local_id = failed(&v).unwrap();
    r.send(Command::DiscardFailed { local_id });
    r.until(|v| failed(v).is_none()).await;
    assert_eq!(replies(&r.core.view(), R3).len(), 3);
}

/// The thread pane and the list show one thread: both change, and a pane fetch brings the list
/// what no event said.
#[tokio::test(start_paused = true)]
async fn a_thread_in_the_pane_and_listed_is_the_same_in_both() {
    let r = loaded_list().await;
    let page = thread(R1, T5, false);
    let mut msgs = vec![page.root.clone()];
    msgs.extend(page.latest_replies.clone());
    // T2 was deleted and T5 edited while no event could say so.
    msgs.remove(2);
    msgs[0].reply_count = 2;
    msgs[2].text = "edited meanwhile".into();
    (r.s.replies.lock().unwrap()).insert(R1.into(), msgs);
    hold(&r.s.replies_gate);
    r.send(Command::OpenThreadFromView {
        channel: "C1".into(),
        ts: R1.into(),
    });
    r.until(|v| v.thread.is_some()).await;
    r.show(ViewKind::Threads).await;
    r.settle().await;
    react(&r, R1);
    arrives(&r, reply(T6, R1, "U1", "meanwhile"));
    r.settle().await;
    release(&r.s.replies_gate);
    let v = r
        .until(|v| replies(v, R1) == ["edited meanwhile", "meanwhile"])
        .await;
    // The pane is open: its reply is no unread one.
    assert_eq!(item(&v, R1).unwrap().unread, 0);
    assert_eq!(item(&v, R1).unwrap().root().reactions.len(), 1);
    delete(&r, T6);
    let pane = |v: &ViewState| v.thread.as_ref().unwrap().rows.len();
    let v = r.until(|v| replies(v, R1).len() == 1).await;
    assert_eq!(pane(&v), 3);
    send(&r, R1, "mine");
    let v = r.until(|v| replies(v, R1).len() == 2).await;
    assert_eq!(pane(&v), 4);
}

#[tokio::test(start_paused = true)]
async fn a_late_page_does_not_undo_what_happened_meanwhile() {
    let r = loaded_list().await;
    r.open("C2").await;
    hold(&r.s.threads_gate);
    r.send(Command::OpenView(ViewKind::Threads));
    r.settle().await;
    react(&r, R3);
    deleted(&r, T6);
    arrives(&r, reply("1700000700.000000", R1, "U1", "news"));
    let (channel, thread_ts) = ("C1".into(), R2.into());
    let last_read = Some(T4.into());
    event(
        &r,
        Event::ThreadMarked {
            channel,
            thread_ts,
            last_read,
        },
    );
    r.settle().await;
    let before = r.core.view();
    release(&r.s.threads_gate);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(r.s.thread_pages.lock().unwrap().len(), 3);
    // Sorted again: R1 got the news.
    let order = [(R1.into(), 1), (R3.into(), 1), (R2.into(), 0)];
    assert_eq!(threads(&v), order);
    assert_eq!(listed(&v, R3, R3).unwrap().reactions.len(), 1);
    assert!(listed(&v, R3, T6).is_none());
    for root in [R1, R3] {
        assert_eq!(hidden(&v, root), hidden(&before, root), "{root}");
    }
    assert_eq!(replies(&v, R1).last().unwrap(), "news");
}

#[tokio::test(start_paused = true)]
async fn an_item_says_what_its_reply_box_needs() {
    let r = loaded_list().await;
    let v = r.core.view();
    let i = item(&v, R3).unwrap();
    assert!(i.can_reply && i.composer_bar.is_none());
    assert_eq!(i.broadcast_label, "Also send to ");
    assert_eq!(i.broadcast_target.as_deref(), Some("#general"));
    assert!(!v.audiences.contains_key("C1"));
    let (channel, thread_ts) = (String::from("C1"), String::from(R3));
    r.send(Command::Threads(ThreadsCommand::BoxOpened {
        channel: channel.clone(),
        thread_ts: thread_ts.clone(),
    }));
    // On screen: it sends, so the app hears who reads it.
    r.until(|v| v.audiences.contains_key("C1")).await;
    r.send(Command::Threads(ThreadsCommand::BoxClosed {
        channel: channel.clone(),
        thread_ts: R1.into(),
    }));
    r.settle().await;
    assert!(r.core.view().audiences.contains_key("C1"), "another box");
    r.open("C2").await;
    assert!(!r.core.view().audiences.contains_key("C1"));
    event(
        &r,
        Event::ChannelArchived {
            channel,
            archived: true,
        },
    );
    r.settle().await;
    r.show(ViewKind::Threads).await;
    let v = r.until(|v| threads(v).len() == 3).await;
    assert!(!item(&v, R3).unwrap().can_reply);
}

#[tokio::test(start_paused = true)]
async fn a_live_reply_reaches_a_second_window_and_the_list() {
    let r = loaded_list().await;
    let page = thread(R3, T6, true);
    let msgs: Vec<_> = std::iter::once(page.root.clone())
        .chain(page.latest_replies)
        .collect();
    (r.s.replies.lock().unwrap()).insert(R3.into(), msgs);
    r.send(Command::Window(WindowCommand::Open("C1".into())));
    r.until(|v| v.extra.contains_key("C1")).await;
    let open = Command::OpenThread {
        channel: "C1".into(),
        ts: R3.into(),
    };
    r.core.send_in(&Win::Conv("C1".into()), open);
    let pane = |v: &ViewState| {
        let thread = v.extra["C1"].thread.as_ref();
        thread.map_or(0, |t| t.rows.len())
    };
    r.until(|v| pane(v) == 4).await;
    arrives(&r, reply("1700000700.000000", R3, "U1", "news"));
    let v = r
        .until(|v| pane(v) == 5 && replies(v, R3).last().is_some_and(|t| t == "news"))
        .await;
    // That window is not in front: nobody read it.
    assert_eq!(item(&v, R3).unwrap().unread, 3);
}

const NEWS: &str = "1700000700.000000";

fn marked(r: &Run, root: &str, last_read: &str) {
    let (channel, thread_ts) = ("C1".into(), root.into());
    let last_read = Some(last_read.into());
    event(
        r,
        Event::ThreadMarked {
            channel,
            thread_ts,
            last_read,
        },
    );
}

#[tokio::test(start_paused = true)]
async fn the_threads_row_stays_bold_for_unread_threads_not_listed() {
    let s = Shared::default();
    s.threads_unread.store(true, Ordering::SeqCst);
    *s.read_threads.lock().unwrap() = [R2.into(), R3.into()].into();
    let r = listing(s).await;
    let bold = || r.core.view().top_items[1].bold;
    assert!(bold(), "the page has more");
    r.s.refuse.store(true, Ordering::SeqCst);
    delete(&r, T6);
    r.until(|v| v.toast.is_some()).await;
    assert!(bold(), "a refused delete");
    arrives(&r, reply(NEWS, R1, "U1", "news"));
    r.until(|v| threads(v)[1].1 == 1).await;
    deleted(&r, NEWS);
    r.until(|v| threads(v)[1].1 == 0).await;
    assert!(bold(), "a listed thread read again");
}

#[tokio::test(start_paused = true)]
async fn a_thread_without_its_newest_reply_is_read_up_to_the_one_before() {
    let r = loaded_list().await;
    deleted(&r, T4);
    marked(&r, R2, T2);
    r.until(|v| threads(v)[1] == (R2.into(), 0)).await;
    // The pane's fetch says that T6 is gone.
    let page = thread(R3, T6, true);
    let mut msgs = vec![page.root];
    msgs.extend(page.latest_replies.into_iter().filter(|m| m.ts != T6));
    (r.s.replies.lock().unwrap()).insert(R3.into(), msgs);
    r.send(Command::Window(WindowCommand::Open("C1".into())));
    r.until(|v| v.extra.contains_key("C1")).await;
    let (channel, ts) = ("C1".into(), R3.into());
    let open = Command::OpenThread { channel, ts };
    r.core.send_in(&Win::Conv("C1".into()), open);
    let v = r.until(|v| listed(v, R3, T6).is_none()).await;
    assert_eq!(threads(&v)[0], (R3.into(), 1));
    marked(&r, R3, T2);
    r.until(|v| threads(v)[0] == (R3.into(), 0)).await;
}

#[tokio::test(start_paused = true)]
async fn a_refused_delete_comes_back_after_another_reply_was_deleted() {
    let r = loaded_list().await;
    let before = r.core.view();
    arrives(&r, reply(NEWS, R3, "U1", "news"));
    r.until(|v| replies(v, R3).len() == 3).await;
    r.s.refuse.store(true, Ordering::SeqCst);
    hold(&r.s.delete_gate);
    delete(&r, T6);
    r.until(|v| replies(v, R3).len() == 2).await;
    deleted(&r, NEWS);
    let (channel, message) = ("C1".into(), thread(R3, T6, true).root);
    event(&r, Event::MessageChanged { channel, message });
    r.settle().await;
    release(&r.s.delete_gate);
    let v = r.until(|v| listed(v, R3, T6).is_some()).await;
    assert_eq!(replies(&v, R3), replies(&before, R3));
    assert_eq!((hidden(&v, R3), threads(&v)[0].1), (Some(1), 2));
}

#[tokio::test(start_paused = true)]
async fn a_reply_seen_in_the_pane_during_a_load_is_not_unread() {
    let r = loaded_list().await;
    r.send(Command::OpenThreadFromView {
        channel: "C1".into(),
        ts: R1.into(),
    });
    r.until(|v| v.thread.is_some()).await;
    hold(&r.s.threads_gate);
    r.show(ViewKind::Threads).await;
    r.settle().await;
    arrives(&r, reply(NEWS, R1, "U1", "news"));
    r.settle().await;
    release(&r.s.threads_gate);
    r.settle().await;
    let v = r.core.view();
    let order = [(R3.into(), 2), (R2.into(), 2), (R1.into(), 0)];
    assert_eq!(threads(&v), order);
    assert_eq!(replies(&v, R1).last().unwrap(), "news");
}

#[tokio::test(start_paused = true)]
async fn a_refused_mark_brings_back_every_unread_reply() {
    let s = Shared::default();
    s.no_unread_key.store(true, Ordering::SeqCst);
    s.posts_land.store(true, Ordering::SeqCst);
    let r = listing(s).await;
    let refusal = slack_api::Error::Slack { code: "no".into() };
    *r.s.thread_mark_error.lock().unwrap() = Some(refusal);
    hold(&r.s.mark_gate);
    send(&r, R3, "mine");
    r.until(|v| threads(v)[0] == (R3.into(), 0)).await;
    arrives(&r, reply("1700000950.000000", R3, "U1", "news"));
    r.until(|v| threads(v)[0].1 == 1).await;
    release(&r.s.mark_gate);
    r.settle().await;
    assert_eq!(threads(&r.core.view())[0].1, 4);
}

#[tokio::test(start_paused = true)]
async fn a_mark_from_elsewhere_wins_over_a_reply_seen_in_the_pane() {
    let s = Shared::default();
    *s.read_threads.lock().unwrap() = [R2.into(), R3.into()].into();
    let r = listing(s).await;
    r.send(Command::OpenThreadFromView {
        channel: "C1".into(),
        ts: R1.into(),
    });
    r.until(|v| v.thread.is_some()).await;
    hold(&r.s.threads_gate);
    r.show(ViewKind::Threads).await;
    r.settle().await;
    arrives(&r, reply(NEWS, R1, "U1", "news"));
    r.until(|v| replies(v, R1).len() == 3).await;
    let state = || {
        let v = r.core.view();
        (item(&v, R1).unwrap().unread, v.top_items[1].bold)
    };
    assert_eq!(state(), (0, false));
    marked(&r, R1, T5);
    r.settle().await;
    assert_eq!(state(), (1, true));
    // The page on its way does not bring back that it was seen.
    release(&r.s.threads_gate);
    r.settle().await;
    assert_eq!(state(), (1, true));
}

#[tokio::test(start_paused = true)]
async fn a_reply_after_counts_without_unread_threads_makes_the_row_bold() {
    let r = loaded_list().await;
    let bold = |v: &ViewState| v.top_items[1].bold;
    assert!(bold(&r.core.view()));
    // R3 and R2 were read elsewhere meanwhile.
    let retry_in = Duration::from_secs(1);
    r.gw.send(GatewayEvent::Disconnected { retry_in }).unwrap();
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.until(|v| !bold(v)).await;
    r.settle().await;
    arrives(&r, reply(NEWS, R1, "U1", "news"));
    r.until(|v| replies(v, R1).last().unwrap() == "news").await;
    assert!(bold(&r.core.view()));
}

/// Root R3 with 2 replies left, up to T2.
fn one_less(r: &Run) {
    let mut message = thread(R3, T2, true).root;
    message.reply_count = 2;
    let channel = "C1".into();
    event(r, Event::MessageChanged { channel, message });
}

#[tokio::test(start_paused = true)]
async fn a_fetch_before_the_answer_to_a_delete_does_not_bring_the_reply_back() {
    let r = loaded_list().await;
    hold(&r.s.delete_gate);
    delete(&r, T6);
    r.until(|v| replies(v, R3).len() == 1).await;
    let page = thread(R3, T6, true);
    let msgs = std::iter::once(page.root).chain(page.latest_replies);
    (r.s.replies.lock().unwrap()).insert(R3.into(), msgs.collect());
    hold(&r.s.replies_gate);
    let (channel, ts) = ("C1".into(), R3.into());
    r.send(Command::OpenThreadFromView { channel, ts });
    r.until(|v| v.thread.is_some()).await;
    r.show(ViewKind::Threads).await;
    r.settle().await;
    // Slack takes the delete, then the older fetch lands before the event.
    release(&r.s.delete_gate);
    r.settle().await;
    release(&r.s.replies_gate);
    r.settle().await;
    let state = || {
        let v = r.core.view();
        (replies(&v, R3).len(), hidden(&v, R3))
    };
    assert_eq!(state(), (1, Some(1)));
    deleted(&r, T6);
    one_less(&r);
    r.settle().await;
    assert_eq!(state(), (1, Some(1)));
}

#[tokio::test(start_paused = true)]
async fn a_page_older_than_a_delete_and_its_count_keeps_the_hidden_count() {
    let r = loaded_list().await;
    r.open("C2").await;
    hold(&r.s.threads_gate);
    r.send(Command::OpenView(ViewKind::Threads));
    r.settle().await;
    deleted(&r, T6);
    one_less(&r);
    r.settle().await;
    release(&r.s.threads_gate);
    r.settle().await;
    let v = r.core.view();
    assert_eq!((replies(&v, R3).len(), hidden(&v, R3)), (1, Some(1)));
}

fn reconnect(r: &Run) {
    let retry_in = Duration::ZERO;
    let off = GatewayEvent::Disconnected { retry_in };
    r.gw.send(off).unwrap();
    r.gw.send(GatewayEvent::Connected).unwrap();
}

fn asked(r: &Run) -> usize {
    r.s.thread_pages.lock().unwrap().len()
}

fn missed(r: &Run, root: &str, m: Message) {
    r.s.gap.lock().unwrap().insert(root.into(), vec![m]);
}

#[tokio::test(start_paused = true)]
async fn a_reply_from_the_gap_shows_in_place_after_a_reconnect() {
    let r = loaded_list().await;
    r.settle().await;
    let before = asked(&r);
    missed(&r, R1, reply(NEWS, R1, "U1", "gap"));
    // R3 was read elsewhere meanwhile.
    r.s.read_to.lock().unwrap().insert(R3.into(), T6.into());
    reconnect(&r);
    let order = [(R3.into(), 0), (R2.into(), 2), (R1.into(), 1)];
    let v = r.until(|v| threads(v) == order).await;
    assert_eq!(replies(&v, R1).last().unwrap(), "gap");
    assert_eq!((replies(&v, R1).len(), hidden(&v, R1)), (3, Some(1)));
    r.settle().await;
    assert_eq!(asked(&r), before + 1);
}

#[tokio::test(start_paused = true)]
async fn a_reconnect_with_the_view_closed_asks_for_no_threads() {
    let r = loaded_list().await;
    r.open("C2").await;
    r.settle().await;
    let before = asked(&r);
    reconnect(&r);
    r.settle().await;
    assert_eq!(asked(&r), before);
}

#[tokio::test(start_paused = true)]
async fn what_happens_while_the_reconnect_asks_survives_its_answer() {
    let r = loaded_list().await;
    r.settle().await;
    missed(&r, R1, reply(NEWS, R1, "U1", "gap"));
    hold(&r.s.threads_gate);
    reconnect(&r);
    r.settle().await;
    react(&r, R3);
    deleted(&r, T6);
    arrives(&r, reply("1700000701.000000", R1, "U1", "after"));
    marked(&r, R2, T4);
    r.settle().await;
    release(&r.s.threads_gate);
    let v = r.until(|v| replies(v, R1).iter().any(|t| t == "gap")).await;
    assert_eq!(replies(&v, R1)[2..], ["gap", "after"]);
    assert_eq!(listed(&v, R3, R3).unwrap().reactions.len(), 1);
    assert!(listed(&v, R3, T6).is_none());
    let order = [(R3.into(), 1), (R2.into(), 0), (R1.into(), 2)];
    assert_eq!(threads(&v), order);
}

#[tokio::test(start_paused = true)]
async fn an_answer_after_the_view_closed_changes_nothing() {
    let r = loaded_list().await;
    r.settle().await;
    missed(&r, R1, reply(NEWS, R1, "U1", "gap"));
    hold(&r.s.threads_gate);
    reconnect(&r);
    r.settle().await;
    r.open("C2").await;
    release(&r.s.threads_gate);
    r.settle().await;
    r.s.gap.lock().unwrap().clear();
    hold(&r.s.threads_gate);
    let v = r.show(ViewKind::Threads).await;
    assert!(!replies(&v, R1).iter().any(|t| t == "gap"));
}

/// The answer names a reply still being sent: it is one row, before and after.
#[tokio::test(start_paused = true)]
async fn a_reply_being_sent_is_not_doubled_by_the_reconnect() {
    let r = loaded_list().await;
    r.settle().await;
    r.s.posts_land.store(true, Ordering::SeqCst);
    hold(&r.s.post_gate);
    send(&r, R1, "mine");
    r.until(|v| replies(v, R1).len() == 3).await;
    // Slack's ts of it is after the send began.
    missed(&r, R1, reply("4000000000.000000", R1, ME, "mine"));
    reconnect(&r);
    r.settle().await;
    let mine = |v: &ViewState| replies(v, R1).iter().filter(|t| *t == "mine").count();
    assert_eq!(mine(&r.core.view()), 1);
    release(&r.s.post_gate);
    r.settle().await;
    let v = r.core.view();
    assert_eq!((mine(&v), item(&v, R1).unwrap().unread), (1, 0));
}
