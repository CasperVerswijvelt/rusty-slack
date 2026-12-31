//! "When I view a channel" and what the app reports for it: where the list opens, which
//! conversation is in sight, and a new choice for what is on screen. Headless, on demo data.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State, theme};
use slack_core::{Command, UnreadFilter, first_unread_ts};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{
    channel, demo_runtime_keys, demo_state, focused_key, has_key, has_text, info, launch, press,
    settle, step, wait,
};

/// 300 unread messages: the first one is not loaded at open.
const FIREHOSE: &str = "CDEMOFIRE";
/// 6 unread messages, which fit the window.
const ENGINEERING: &str = "CDEMOENG";

/// Picks the choice whose row is `key` in Preferences, then closes them.
fn choose(rt: &mut Runtime<State>, key: &str) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    rt.click("prefs-nav-mark-read");
    settle(rt);
    rt.click(key);
    settle(rt);
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

/// Takes core's views as the host does, until `done`.
fn woken(rt: &mut Runtime<State>, what: &str, done: impl Fn(&Runtime<State>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(rt) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
        rt.update(|s, tx| s.wake_refresh(tx, false));
        step(rt, 1.0 / 60.0);
    }
    settle(rt);
}

/// Opens `id` and waits until its first unread message is drawn in the list.
fn open_left_off(rt: &mut Runtime<State>, id: &str) -> String {
    rt.state.open_channel(id);
    let first = |rt: &Runtime<State>| {
        let v = rt.state.view_state();
        let first = first_unread_ts(v)?;
        (v.selected.as_deref() == Some(id) && info(rt, &first).is_some()).then_some(first)
    };
    woken(rt, "the first unread", |rt| first(rt).is_some());
    first(rt).unwrap()
}

fn seen(rt: &Runtime<State>) -> Vec<Option<&str>> {
    let sent = rt.state.sent_seen().iter();
    sent.filter_map(|c| match c {
        Command::ConversationSeen(id) => Some(id.as_deref()),
        Command::Notices(_) => None,
        c => panic!("{c:?}"),
    })
    .collect()
}

#[test]
fn left_off_opens_with_the_new_line_in_view() {
    // The demo starts on this channel: not focused, so the start does not read it.
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.window_focus(false);
    settle(&mut rt);
    choose(&mut rt, "prefs-view-left-off");
    open_left_off(&mut rt, ENGINEERING);
    rt.window_focus(true);
    let first = open_left_off(&mut rt, FIREHOSE);
    let list = info(&rt, "message-list").unwrap().rect;
    let row = info(&rt, &first).unwrap().rect;
    assert!(
        row[1] >= list[1] && row[1] < list[1] + 80.0,
        "{row:?} in {list:?}"
    );
}

/// Few unread, all in view: the list stands at its end and follows what arrives.
#[test]
fn left_off_follows_new_messages_when_all_unread_fit() {
    let mut rt = demo_runtime_keys();
    choose(&mut rt, "prefs-view-left-off");
    open_left_off(&mut rt, ENGINEERING);
    // The same place once more in the list that is there, as when its history comes later.
    let mut view = rt.state.view_state().clone();
    let place = view.day_scroll.as_mut().expect("a place");
    place.seq += 1;
    rt.state.publish_view(Arc::new(view));
    rt.update(|s, tx| s.wake_refresh(tx, false));
    settle(&mut rt);
    let last = rt.state.view_state().messages.last().unwrap().clone();
    let bottom = |rt: &Runtime<State>, ts: &str| {
        let list = info(rt, "message-list").unwrap().rect;
        let row = info(rt, ts)
            .unwrap_or_else(|| panic!("{ts} not drawn"))
            .rect;
        (list[1] + list[3]) - (row[1] + row[3])
    };
    let gap = bottom(&rt, &last.ts);
    assert!((0.0..60.0).contains(&gap), "not at the end: {gap}");
    let mut ts = String::new();
    for n in 0..3 {
        rt.state.edit_view(|v| {
            let mut m = (*last).clone();
            m.ts = format!(
                "{}{n}",
                last.ts.split('.').next().unwrap().to_owned() + ".90000"
            );
            ts = m.ts.clone();
            v.messages.push(Arc::new(m));
        });
        rt.invalidate();
        settle(&mut rt);
    }
    assert!((bottom(&rt, &ts) - gap).abs() < 1.0, "{}", bottom(&rt, &ts));
}

#[test]
fn a_conversation_is_in_sight_wherever_the_list_stands() {
    let mut rt = demo_runtime_keys();
    settle(&mut rt);
    let open = channel(&rt);
    rt.state.record_commands();
    for _ in 0..10 {
        rt.wheel(600.0, 300.0, 120.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert_eq!(seen(&rt), [], "a scroll says nothing");

    // Out of sight: another window, the New message pane, the search results.
    rt.window_focus(false);
    rt.window_focus(true);
    press(&mut rt, Key::Command('n'), Mods::CMD);
    press(&mut rt, Key::Escape, Mods::NONE);
    let back = Some(open.as_str());
    assert_eq!(seen(&rt), [None, back, None, back]);

    rt.state.open_channel(FIREHOSE);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(FIREHOSE)
    });
    assert_eq!(seen(&rt).last(), Some(&Some(FIREHOSE)));
}

#[test]
fn a_covering_thread_takes_it_out_of_sight() {
    let mut rt = demo_runtime_keys();
    rt.set_viewport(theme::MIN_WINDOW, 1.0);
    settle(&mut rt);
    let open = channel(&rt);
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    rt.state.notification_clicked(&open, Some(&ts));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    assert_eq!(seen(&rt).last(), Some(&None));
}

#[test]
fn a_hidden_workspace_shows_nothing() {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = launch(state, true);
    settle(&mut rt);
    let first = channel(&rt);
    rt.state.record_commands();
    press(&mut rt, Key::Command('2'), Mods::CMD);
    settle(&mut rt);
    let second = channel(&rt);
    assert_ne!(first, second);
    press(&mut rt, Key::Command('1'), Mods::CMD);
    settle(&mut rt);
    // `sent_seen` lists what each workspace was told, in order.
    let (first, second) = (Some(first.as_str()), Some(second.as_str()));
    assert_eq!(seen(&rt), [None, second, None, first]);
}

/// The list stands at its end already: a new choice hears that again.
#[test]
fn a_new_choice_applies_to_what_is_on_screen() {
    let mut rt = launch(demo_state(), true);
    settle(&mut rt);
    let viewed = |rt: &Runtime<State>| {
        let reads = rt.state.sent_reads().iter();
        reads
            .filter(|c| matches!(c, Command::ViewedLatest { .. }))
            .count()
    };
    assert_eq!(viewed(&rt), 1);
    choose(&mut rt, "prefs-view-unread");
    choose(&mut rt, "prefs-view-newest");
    assert_eq!(viewed(&rt), 3);
}

/// The switch that asks before everything is marked read.
fn ask_first(rt: &mut Runtime<State>) {
    choose(rt, "prefs-confirm-mark-all");
    rt.state.record_commands();
}

#[test]
fn a_cancelled_mark_all_marks_nothing() {
    let mut rt = demo_runtime_keys();
    ask_first(&mut rt);
    press(&mut rt, Key::Escape, Mods::SHIFT);
    settle(&mut rt);
    assert!(info(&rt, "mark-all-confirm").is_some(), "it asks");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(info(&rt, "mark-all-confirm").is_none(), "it closed");
    assert_eq!(rt.state.sent_commands(), []);
    // The box has the focus again.
    press(&mut rt, Key::Text("hello".into()), Mods::NONE);
    assert_eq!(rt.state.composer_text(), "hello");
}

#[test]
fn a_confirmed_mark_all_is_sent_once_and_asks_only_with_unread() {
    let mut rt = demo_runtime_keys();
    ask_first(&mut rt);
    press(&mut rt, Key::Escape, Mods::SHIFT);
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    // The dialog is over the messages, which says so.
    let sent = rt.state.sent_commands().iter();
    let sent = sent.filter(|c| !matches!(c, Command::ReaderActive(_)));
    assert_eq!(sent.collect::<Vec<_>>(), [&Command::MarkAllRead]);
    wait(&mut rt, "all read", |s| !s.view_state().any_unread);
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::SHIFT);
    settle(&mut rt);
    assert!(info(&rt, "mark-all-confirm").is_none(), "nothing to ask");
}

#[test]
fn the_unreads_button_asks_too() {
    let mut rt = demo_runtime_keys();
    ask_first(&mut rt);
    let shift = Mods {
        shift: true,
        ..Mods::CMD
    };
    press(&mut rt, Key::Command('a'), shift);
    wait(&mut rt, "unreads", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| !d.unreads().is_empty())
    });
    settle(&mut rt);
    rt.state.record_commands();
    rt.click("unreads-mark-all");
    settle(&mut rt);
    assert_eq!(rt.state.sent_commands(), []);
    rt.click("mark-all-confirm-ok");
    assert_eq!(rt.state.sent_commands(), [Command::MarkAllRead]);
}

#[test]
fn a_mark_button_that_goes_leaves_the_keys_on_the_filter() {
    for ask in [true, false] {
        mark_by_keys(ask);
    }
}

fn mark_by_keys(ask: bool) {
    let mut rt = demo_runtime_keys();
    // The dialog hands the focus back there.
    rt.poll = Some(ui::poll);
    if ask {
        ask_first(&mut rt);
    }
    let shift = Mods {
        shift: true,
        ..support::primary()
    };
    press(&mut rt, Key::Command('a'), shift);
    wait(&mut rt, "unreads", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| !d.unreads().is_empty())
    });
    settle(&mut rt);
    for _ in 0..200 {
        if focused_key(&rt).as_deref() == Some("unreads-mark-all") {
            break;
        }
        press(&mut rt, Key::Tab, Mods::NONE);
    }
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    if ask {
        assert!(info(&rt, "mark-all-confirm").is_some(), "it asks");
        press(&mut rt, Key::Enter, Mods::NONE);
    }
    wait(&mut rt, "all read", |s| !s.view_state().any_unread);
    settle(&mut rt);
    assert!(!has_key(&rt, "unreads-mark-all"), "nothing left to mark");
    let at = focused_key(&rt);
    assert_eq!(at.as_deref(), Some("unreads-filter"), "ask {ask}");
}

#[test]
fn a_filtered_mark_asks_about_what_it_shows() {
    let mut rt = demo_runtime_keys();
    ask_first(&mut rt);
    let shift = Mods {
        shift: true,
        ..Mods::CMD
    };
    press(&mut rt, Key::Command('a'), shift);
    wait(&mut rt, "unreads", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| !d.unreads().is_empty())
    });
    settle(&mut rt);
    rt.click("unreads-filter");
    settle(&mut rt);
    rt.click("unreads-filter-1");
    wait(&mut rt, "channels", |s| {
        let view = s.view_state().view.as_ref();
        let list = view.and_then(|d| d.unread_list());
        list.is_some_and(|l| l.filter == UnreadFilter::Channels)
    });
    settle(&mut rt);
    rt.state.record_commands();
    rt.click("unreads-mark-all");
    settle(&mut rt);
    assert_eq!(rt.state.sent_commands(), []);
    assert!(has_text(&rt, "Mark channels as read?"));
    rt.click("mark-all-confirm-ok");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::MarkShownRead(UnreadFilter::Channels.into())]
    );
}
