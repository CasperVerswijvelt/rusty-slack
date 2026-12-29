//! The demo's simulated events (D23) through the normal core loop. Paused tokio time, no
//! network.

use slack_core::*;
use std::time::Duration;

fn start(live: bool) -> Core {
    Core::start_demo_in_runtime(
        live,
        DemoWorkspace::Main,
        chrono_tz::Europe::Brussels,
        || {},
    )
}

/// Lets every queued command and event run to the end.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(50)).await;
}

async fn ready(live: bool) -> Core {
    let core = start(live);
    settle().await;
    assert_eq!(core.view().status, Status::Ready);
    core
}

fn rows(v: &ViewState) -> impl Iterator<Item = &ChannelRow> {
    v.sections.iter().flat_map(|s| &s.rows)
}

/// Every row without the parts that follow the clock.
fn signature(v: &ViewState) -> Vec<String> {
    let sidebar = rows(v).map(|r| format!("{} {} {}", r.id, r.unread, r.mentions));
    let messages = v.messages.iter().map(|m| {
        format!(
            "{}|{:?}|{}|{}|{:?}|{}",
            m.author, m.spans, m.edited, m.reply_count, m.reactions, m.broadcast
        )
    });
    sidebar.chain(messages).collect()
}

fn reactions(v: &ViewState) -> u32 {
    v.messages
        .iter()
        .flat_map(|m| &m.reactions)
        .map(|r| r.count)
        .sum()
}

fn replies(v: &ViewState) -> u32 {
    v.messages.iter().map(|m| m.reply_count).sum()
}

#[tokio::test(start_paused = true)]
async fn demo_tick_delivers_events_through_realtime_path() {
    // Live is off: only ticks emit.
    let core = ready(false).await;
    let v0 = core.view();
    assert_eq!(v0.messages.len(), 10_000);
    // Everything else is read, so a message elsewhere shows as the one unread row.
    for r in rows(&v0).filter(|r| r.id != v0.selected.clone().unwrap()) {
        core.send(Command::MarkRead {
            channel: r.id.clone(),
        });
    }
    settle().await;
    let v0 = core.view();
    assert!(rows(&v0).all(|r| !r.unread || Some(&r.id) == v0.selected.as_ref()));

    // 1. A message in another conversation: unread.
    core.send(Command::DemoTick);
    settle().await;
    let v1 = core.view();
    let unread: Vec<_> = rows(&v1)
        .filter(|r| r.unread && Some(&r.id) != v1.selected.as_ref())
        .collect();
    assert_eq!(unread.len(), 1, "one conversation became unread");
    assert_eq!(v1.messages.len(), 10_000);

    // 2. A message in the open conversation, by someone else.
    core.send(Command::DemoTick);
    settle().await;
    let v2 = core.view();
    assert_eq!(v2.messages.len(), 10_001);
    assert!(!v2.messages.last().unwrap().is_own);

    // 3. A reaction.
    core.send(Command::DemoTick);
    settle().await;
    let v3 = core.view();
    assert_eq!(reactions(&v3), reactions(&v2) + 1);

    // 4. An edit by another user: one row changed, now edited.
    core.send(Command::DemoTick);
    settle().await;
    let v4 = core.view();
    let changed: Vec<_> = v3
        .messages
        .iter()
        .zip(&v4.messages)
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(changed.len(), 1);
    assert!(changed[0].1.edited && !changed[0].1.is_own);

    // 5. A thread reply: a parent gains a reply.
    core.send(Command::DemoTick);
    settle().await;
    let v5 = core.view();
    assert_eq!(replies(&v5), replies(&v4) + 1);
}

#[tokio::test(start_paused = true)]
async fn demo_live_off_emits_nothing() {
    let core = ready(false).await;
    let before = core.view();
    tokio::time::sleep(Duration::from_secs(60)).await;
    settle().await;
    assert_eq!(*core.view(), *before);
}

#[tokio::test(start_paused = true)]
async fn demo_live_emits_every_five_seconds() {
    let core = ready(true).await;
    let before = core.view();
    // The first event (elsewhere) lands at 5 s, the second (open conversation) at 10 s.
    tokio::time::sleep(Duration::from_millis(4_900)).await;
    assert_eq!(*core.view(), *before);
    tokio::time::sleep(Duration::from_millis(5_300)).await;
    assert_eq!(core.view().messages.len(), before.messages.len() + 1);
}

fn start_second(live: bool) -> Core {
    Core::start_demo_in_runtime(live, DemoWorkspace::Second, chrono_tz::UTC, || {})
}

/// The second workspace ticks every 9 s.
#[tokio::test(start_paused = true)]
async fn second_demo_live_ticks_slower() {
    let core = start_second(true);
    settle().await;
    let before = core.view();
    assert_eq!(before.team_id, "TDEMO2");
    // The first event (elsewhere) lands at 9 s, the second (open conversation) at 18 s.
    tokio::time::sleep(Duration::from_millis(17_900)).await;
    assert_eq!(core.view().messages.len(), before.messages.len());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(core.view().messages.len(), before.messages.len() + 1);
}

/// Each kind of event acts on the second workspace's data, none falls back to a plain message.
#[tokio::test(start_paused = true)]
async fn second_demo_ticks_cover_each_event_kind() {
    let core = start_second(false);
    settle().await;
    assert_eq!(core.view().status, Status::Ready);
    let tick = async || {
        core.send(Command::DemoTick);
        settle().await;
        core.view()
    };
    // 1. Elsewhere, 2. a message in the open conversation.
    let v0 = core.view();
    let v1 = tick().await;
    assert_eq!(v1.messages.len(), v0.messages.len());
    let v2 = tick().await;
    assert_eq!(v2.messages.len(), v0.messages.len() + 1);
    // 3. A reaction.
    let v3 = tick().await;
    assert_eq!(v3.messages.len(), v2.messages.len());
    assert_eq!(reactions(&v3), reactions(&v2) + 1);
    // 4. An edit by another user.
    let v4 = tick().await;
    assert_eq!(v4.messages.len(), v3.messages.len());
    let changed: Vec<_> = v3
        .messages
        .iter()
        .zip(&v4.messages)
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(changed.len(), 1);
    assert!(changed[0].1.edited && !changed[0].1.is_own);
    // 5. A thread reply.
    let v5 = tick().await;
    assert_eq!(replies(&v5), replies(&v4) + 1);
}

#[tokio::test(start_paused = true)]
async fn demo_ticks_are_deterministic() {
    let mut runs = Vec::new();
    for _ in 0..2 {
        let core = ready(false).await;
        for _ in 0..12 {
            core.send(Command::DemoTick);
            settle().await;
        }
        runs.push(signature(&core.view()));
    }
    assert_eq!(runs[0], runs[1]);
    // The ticks changed something.
    let plain = signature(&ready(false).await.view());
    assert_ne!(runs[0], plain);
}

#[tokio::test(start_paused = true)]
async fn demo_live_notifies_only_unfocused_and_rarely() {
    let core = ready(true).await;
    tokio::time::sleep(Duration::from_secs(300)).await;
    assert!(core.take_notifications().is_empty(), "focused window");
    core.send(Command::WindowFocus(None));
    tokio::time::sleep(Duration::from_secs(300)).await;
    let n = core.take_notifications().len();
    assert!((1..=10).contains(&n), "{n} notifications in 5 minutes");
}

fn dm_presence(v: &ViewState) -> Vec<(String, Option<Presence>)> {
    rows(v)
        .filter(|r| r.kind == ChannelKind::Im)
        .map(|r| (r.id.clone(), r.presence))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn demo_live_emits_presence_and_typing() {
    let core = ready(true).await;
    let v0 = core.view();
    let open = v0.selected.clone().unwrap();
    // Everyone has a presence from the start, some are away.
    assert_eq!(v0.self_presence, Some(Presence::Active));
    let p0 = dm_presence(&v0);
    assert!(p0.iter().all(|(_, p)| p.is_some()), "{p0:?}");
    assert!(p0.iter().any(|(_, p)| *p == Some(Presence::Away)), "{p0:?}");
    assert!(v0.typing.is_empty());

    // The first tick (5 s) flips someone's presence.
    tokio::time::sleep(Duration::from_millis(5_100)).await;
    assert_ne!(dm_presence(&core.view()), p0);

    // About 2 s before the message in the open conversation (10 s), its author types.
    tokio::time::sleep(Duration::from_millis(3_000)).await;
    let v = core.view();
    let line = v
        .typing_line(&open, None)
        .expect("typing before the message");
    let n = v.messages.len();
    tokio::time::sleep(Duration::from_millis(2_000)).await;
    let v = core.view();
    assert_eq!(v.messages.len(), n + 1);
    let author = &v.messages.last().unwrap().author;
    assert_eq!(line, format!("{author} is typing…"));
    // The message ends the typing.
    assert_eq!(v.typing_line(&open, None), None);
}

/// Typing shows in the open conversation; when another opens before the message, the message
/// still lands where the typing showed.
#[tokio::test(start_paused = true)]
async fn demo_typed_message_lands_where_typing_showed() {
    let core = ready(true).await;
    let v0 = core.view();
    let typed_in = v0.selected.clone().unwrap();
    let other = rows(&v0)
        .find(|r| r.id != typed_in && r.kind == ChannelKind::Channel)
        .unwrap()
        .id
        .clone();
    tokio::time::sleep(Duration::from_millis(8_100)).await;
    assert!(core.view().typing_line(&typed_in, None).is_some());
    core.send(Command::OpenChannel(other.clone()));
    settle().await;
    let v = core.view();
    assert_eq!(v.selected.as_deref(), Some(other.as_str()));
    let n = v.messages.len();
    tokio::time::sleep(Duration::from_millis(2_000)).await;
    let v = core.view();
    assert_eq!(
        v.messages.len(),
        n,
        "nothing new in the conversation opened since"
    );
    assert!(v.typing.is_empty(), "the message ended the typing");
    let row = rows(&v).find(|r| r.id == typed_in).unwrap();
    assert!(row.unread, "the message landed where the typing showed");
}

/// Polls the published view until `pred` holds.
async fn wait(core: &Core, pred: impl Fn(&ViewState) -> bool) -> std::sync::Arc<ViewState> {
    for _ in 0..400 {
        let v = core.view();
        if pred(&v) {
            return v;
        }
        settle().await;
    }
    panic!("no matching view; last: {:?}", core.view().view);
}

#[tokio::test(start_paused = true)]
async fn demo_later_and_files() {
    let core = ready(false).await;
    let later = |v: &ViewState| v.side.as_ref().and_then(|d| d.later()).map(<[_]>::to_vec);
    core.send(Command::OpenView(ViewKind::Later(LaterTab::InProgress)));
    let v = wait(&core, |v| {
        later(v).is_some_and(|l| l.len() == 3 && l.iter().all(|i| i.message.is_some()))
    })
    .await;
    let l = later(&v).unwrap();
    assert!(l[0].overdue, "{l:?}");
    assert_eq!(l[1].due_label.as_deref(), Some("Due tomorrow at 9:00"));
    assert!(l[2].due.is_none());
    // Writes succeed in memory.
    let (channel, ts) = (l[2].channel.clone(), l[2].ts.clone());
    core.send(Command::CompleteSaved { channel, ts });
    wait(&core, |v| later(v).is_some_and(|l| l.len() == 2)).await;
    for (tab, n) in [(LaterTab::Completed, 2), (LaterTab::Archived, 1)] {
        core.send(Command::OpenView(ViewKind::Later(tab)));
        wait(&core, |v| {
            v.side.as_ref().unwrap().kind == ViewKind::Later(tab)
                && later(v).is_some_and(|l| l.len() == n && l.iter().all(|i| i.message.is_some()))
        })
        .await;
    }
    settle().await;
    assert!(core.view().toast.as_ref().is_some_and(|t| t.undo.is_some()));
    core.send(Command::OpenView(ViewKind::Files));
    let files = |v: &ViewState| v.view.as_ref().and_then(|d| d.files()).map(<[_]>::to_vec);
    let v = wait(&core, |v| files(v).is_some_and(|f| f.len() == 50)).await;
    let f = files(&v).unwrap();
    let kinds: std::collections::HashSet<&str> = f.iter().map(|f| f.kind_label.as_str()).collect();
    assert!(kinds.len() >= 3, "{kinds:?}");
    assert!(
        f.iter()
            .all(|f| !f.sharer.is_empty() && !f.title.is_empty())
    );
}

#[tokio::test(start_paused = true)]
async fn demo_threads_take_a_reaction_and_a_reply() {
    let core = ready(false).await;
    let items = || {
        let v = core.view();
        v.view.as_ref().unwrap().threads().unwrap().items.clone()
    };
    let open = async || {
        core.send(Command::OpenView(ViewKind::Threads));
        settle().await;
    };
    open().await;
    let before = items().remove(0);
    // Once read it goes below the unread ones when the list loads again.
    let listed = || {
        let mut items = items().into_iter();
        items.find(|i| i.thread_ts == before.thread_ts).unwrap()
    };
    let (channel, root) = (before.channel.clone(), before.thread_ts.clone());
    core.send(Command::ToggleReaction {
        channel: channel.clone(),
        ts: root.clone(),
        name: "yo-yo".into(),
    });
    core.send(Command::Send {
        channel: channel.clone(),
        thread_ts: Some(root),
        text: "On it".into(),
        broadcast: false,
    });
    settle().await;
    let live = listed();
    assert_eq!(live.replies().len(), before.replies().len() + 1);
    assert_eq!((live.unread, live.hidden), (0, before.hidden));
    assert_eq!(
        live.root().reactions.len(),
        before.root().reactions.len() + 1
    );
    let mine = live.replies().last().unwrap().ts.clone();
    // Asked again, the demo says the same.
    core.send(Command::OpenView(ViewKind::Home));
    open().await;
    let again = listed();
    assert_eq!(again.root(), live.root());
    assert_eq!(
        (again.unread, &again.replies().last().unwrap().ts),
        (0, &mine)
    );
    core.send(Command::Delete { channel, ts: mine });
    settle().await;
    let live = listed();
    open().await;
    let again = listed();
    assert_eq!(again.root().reply_count, before.root().reply_count);
    assert_eq!(
        live.replies().len() as u32 + live.hidden,
        again.root().reply_count
    );
}
