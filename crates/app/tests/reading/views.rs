//! The Unreads and Threads views, rail Home and the view keys (phase 5 T9). Headless, on the
//! demo workspace.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, LaterTab, ViewBody, ViewKind, ViewStatus};
use std::sync::Arc;
use support::{demo_runtime_keys, has_key, has_text, press, settle, wait};

const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

fn shown(s: &State) -> Option<ViewKind> {
    s.view_state().view.as_ref().map(|d| d.kind)
}

fn unreads_loaded(s: &State) -> bool {
    s.view_state().view.as_ref().is_some_and(|d| {
        d.kind == ViewKind::Unreads
            && d.unreads().len() > 2
            && d.unreads().iter().all(|g| g.state == ViewStatus::Ready)
    })
}

fn threads_loaded(s: &State) -> bool {
    s.view_state().view.as_ref().is_some_and(|d| {
        d.kind == ViewKind::Threads
            && d.state == ViewStatus::Ready
            && d.threads().is_some_and(|t| !t.items.is_empty())
    })
}

fn open_unreads() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('a'), CMD_SHIFT);
    wait(&mut rt, "unreads", unreads_loaded);
    rt
}

fn open_threads() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('t'), CMD_SHIFT);
    wait(&mut rt, "threads", threads_loaded);
    rt
}

fn group_channels(rt: &Runtime<State>) -> Vec<String> {
    let d = rt.state.view_state().view.clone().unwrap();
    d.unreads().iter().map(|g| g.channel.clone()).collect()
}

#[test]
fn cmd_shift_a_opens_unreads() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('a'), CMD_SHIFT);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenView(ViewKind::Unreads)]
    );
    wait(&mut rt, "unreads", unreads_loaded);
    assert!(has_key(&rt, "view-unreads"));
    assert!(
        !has_key(&rt, "composer"),
        "the view replaces the message pane"
    );
}

#[test]
fn cmd_shift_t_opens_threads() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('t'), CMD_SHIFT);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenView(ViewKind::Threads)]
    );
    wait(&mut rt, "threads", threads_loaded);
    assert!(has_key(&rt, "view-threads"));
}

/// The title bar names the open conversation, then the view that replaces it.
#[test]
fn window_title_follows_the_main_pane() {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(rusty_slack::ui::poll);
    settle(&mut rt);
    let workspace = rt.state.view_state().workspace_name.clone();
    assert_eq!(
        rt.window_title(),
        Some(format!("firehose (Channel) - {workspace} - Rusty Slack").as_str())
    );
    press(&mut rt, Key::Command('t'), CMD_SHIFT);
    wait(&mut rt, "threads", threads_loaded);
    settle(&mut rt);
    assert_eq!(
        rt.window_title(),
        Some(format!("Threads - {workspace} - Rusty Slack").as_str())
    );
}

/// The modifier of the Home and More keys (`ui/keys.rs`).
const HOME_MODS: Mods = if cfg!(target_os = "macos") {
    Mods::CTRL
} else {
    Mods::ALT
};

#[test]
fn the_home_key_opens_home() {
    let mut rt = open_threads();
    rt.state.record_commands();
    press(&mut rt, Key::Text("1".into()), HOME_MODS);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenView(ViewKind::Home)]
    );
    // The key reaches the app as a command chord too.
    press(&mut rt, Key::Command('1'), HOME_MODS);
    assert_eq!(rt.state.sent_commands().len(), 2);
    wait(&mut rt, "home", |s| shown(s).is_none());
}

#[test]
fn unreads_esc_marks_focused_group() {
    let mut rt = open_unreads();
    let groups = group_channels(&rt);
    rt.state.record_commands();
    // The first group is focused when the view opens; Down moves to the next.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::MarkGroupRead {
            channel: groups[1].clone()
        }]
    );
    // Core drops the group; Esc again marks the one that took its place.
    wait(&mut rt, "group gone", |s| {
        s.view_state()
            .view
            .as_ref()
            .is_some_and(|d| d.unreads().len() == groups.len() - 1)
    });
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::MarkGroupRead {
            channel: groups[2].clone()
        })
    );
    // Up goes back to the first.
    press(&mut rt, Key::Up, Mods::NONE);
    press(&mut rt, Key::Up, Mods::NONE);
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::MarkGroupRead {
            channel: groups[0].clone()
        })
    );
}

#[test]
fn unreads_collapse_with_left_and_right() {
    let mut rt = open_unreads();
    let first = group_channels(&rt)[0].clone();
    let rows = |rt: &Runtime<State>| {
        let d = rt.state.view_state().view.clone().unwrap();
        d.unreads()[0].rows.len()
    };
    assert!(rows(&rt) > 0);
    let probe = format!("unread-row-{first}-{}", {
        let d = rt.state.view_state().view.clone().unwrap();
        d.unreads()[0].rows[0].ts.clone()
    });
    assert!(has_key(&rt, &probe));
    press(&mut rt, Key::Left, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, &probe), "collapsed");
    press(&mut rt, Key::Right, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, &probe), "opened again");
}

#[test]
fn unreads_esc_never_marks_hidden_conversation() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "a conversation", |s| {
        s.view_state().selected.is_some()
    });
    rt.state.record_commands();
    press(&mut rt, Key::Command('t'), CMD_SHIFT);
    wait(&mut rt, "threads", threads_loaded);
    press(&mut rt, Key::Escape, Mods::NONE);
    // Threads has no groups: Esc does nothing at all.
    let marks = |rt: &Runtime<State>| {
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| matches!(c, Command::MarkRead { .. } | Command::MarkGroupRead { .. }))
            .count()
    };
    assert_eq!(marks(&rt), 0, "Esc in Threads marks nothing");
    // Unreads with every group read: Esc still marks nothing.
    press(&mut rt, Key::Command('a'), CMD_SHIFT);
    wait(&mut rt, "unreads", unreads_loaded);
    for _ in 0..group_channels(&rt).len() {
        press(&mut rt, Key::Escape, Mods::NONE);
    }
    wait(&mut rt, "all read", |s| {
        s.view_state()
            .view
            .as_ref()
            .is_some_and(|d| d.kind == ViewKind::Unreads && d.unreads().is_empty())
    });
    let before = marks(&rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(marks(&rt), before, "no group left to mark");
    assert!(
        !rt.state
            .sent_commands()
            .iter()
            .any(|c| matches!(c, Command::MarkRead { .. })),
        "the hidden conversation is never marked"
    );
}

#[test]
fn unreads_mark_all_sends_command() {
    let mut rt = open_unreads();
    rt.state.record_commands();
    rt.click("unreads-mark-all");
    assert_eq!(rt.state.sent_commands(), [Command::MarkAllRead]);
    wait(&mut rt, "caught up", |s| {
        s.view_state()
            .view
            .as_ref()
            .is_some_and(|d| d.unreads().is_empty())
    });
    assert!(has_text(&rt, "You're all caught up"));
}

#[test]
fn unreads_group_button_marks_group() {
    let mut rt = open_unreads();
    let groups = group_channels(&rt);
    rt.state.record_commands();
    rt.click(&format!("unread-mark-{}", groups[0]));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::MarkGroupRead {
            channel: groups[0].clone()
        }]
    );
}

#[test]
fn unreads_message_click_jumps() {
    let mut rt = open_unreads();
    let d = rt.state.view_state().view.clone().unwrap();
    let (g, m) = (&d.unreads()[0], &d.unreads()[0].rows[0]);
    rt.state.record_commands();
    rt.click(&format!("unread-row-{}-{}", g.channel, m.ts));
    assert!(matches!(
        rt.state.sent_commands().first(),
        Some(Command::JumpToMessage { channel, ts, .. }) if *channel == g.channel && *ts == m.ts
    ));
}

#[test]
fn threads_view_opens_thread() {
    let mut rt = open_threads();
    let d = rt.state.view_state().view.clone().unwrap();
    let item = &d.threads().unwrap().items[0];
    rt.state.record_commands();
    rt.click(&format!("thread-item-{}-{}", item.channel, item.thread_ts));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenThreadFromView {
            channel: item.channel.clone(),
            ts: item.thread_ts.clone()
        }]
    );
}

/// Replaces the shown Threads list, as core's publish would.
fn publish_threads(rt: &mut Runtime<State>, f: impl FnOnce(&mut slack_core::ThreadList)) {
    let mut v = rt.state.view_state().clone();
    let mut data = (**v.view.as_ref().unwrap()).clone();
    if let ViewBody::Threads(t) = &mut data.body {
        f(t);
    }
    v.view = Some(Arc::new(data));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

fn load_more_count(rt: &Runtime<State>) -> usize {
    rt.state
        .sent_commands()
        .iter()
        .filter(|c| **c == Command::LoadMoreThreads)
        .count()
}

#[test]
fn threads_end_scroll_loads_more_once() {
    let mut rt = open_threads();
    settle(&mut rt);
    rt.state.record_commands();
    assert_eq!(load_more_count(&rt), 0, "no page waits in the demo");
    publish_threads(&mut rt, |t| t.has_more = true);
    assert_eq!(load_more_count(&rt), 1, "the end is showing: next page");
    publish_threads(&mut rt, |t| t.has_more = true);
    assert_eq!(load_more_count(&rt), 1, "one request per page");
    // The page lands: another item, and the end asks again.
    publish_threads(&mut rt, |t| {
        t.has_more = true;
        let mut extra = t.items[0].clone();
        extra.thread_ts = "1.000001".into();
        t.items.push(extra);
    });
    assert_eq!(load_more_count(&rt), 2);
}

#[test]
fn home_rail_returns_to_conversation() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "a conversation", |s| {
        s.view_state().selected.is_some()
    });
    let channel = rt.state.view_state().selected.clone();
    // Home is the current place: nothing to press.
    rt.state.record_commands();
    rt.click("rail-tile-Home");
    assert!(rt.state.sent_commands().is_empty());
    press(&mut rt, Key::Command('t'), CMD_SHIFT);
    wait(&mut rt, "threads", threads_loaded);
    rt.state.record_commands();
    rt.click("rail-tile-Home");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenView(ViewKind::Home)]
    );
    wait(&mut rt, "home", |s| shown(s).is_none());
    assert_eq!(rt.state.view_state().selected, channel);
    assert!(has_key(&rt, "composer"));
}

#[test]
fn top_row_opens_view() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "top rows", |s| {
        !s.view_state().top_items.is_empty()
    });
    rt.click("top-unreads");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenView(ViewKind::Unreads)]
    );
    wait(&mut rt, "unreads", unreads_loaded);
    rt.click("top-threads");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::OpenView(ViewKind::Threads))
    );
    wait(&mut rt, "threads", threads_loaded);
    rt.click("top-later");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::OpenView(ViewKind::Later(LaterTab::InProgress)))
    );
}

#[test]
fn opening_a_view_closes_search_text() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('f'), Mods::CMD);
    support::type_text(&mut rt, "deploy");
    assert!(rt.state.search_text().contains("deploy"));
    press(&mut rt, Key::Command('a'), CMD_SHIFT);
    support::settle(&mut rt);
    assert_eq!(rt.state.search_text(), "");
    assert!(!rt.state.search_focused());
}
