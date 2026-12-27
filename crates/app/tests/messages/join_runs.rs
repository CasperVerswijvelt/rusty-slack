//! A run of join and leave lines is one row: the keys, a jump and a live join.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{ChannelTab, Command, MessageRow, SearchView, UnreadBar, ViewState};
use std::sync::Arc;
use support::{count, demo_runtime_keys, has_key, info, pointer_away, press, settle, wait};

const CH: &str = "CDEMOANN";

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

fn open() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(CH);
    wait(&mut rt, "the channel", |s| {
        s.view_state().messages.iter().any(|m| m.run.is_some())
    });
    settle(&mut rt);
    rt
}

fn rows(rt: &Runtime<State>) -> Vec<Arc<MessageRow>> {
    rt.state.view_state().messages.clone()
}

/// The place of the newest run.
fn last_run(rows: &[Arc<MessageRow>]) -> usize {
    rows.iter().rposition(|m| m.run.is_some()).expect("a run")
}

fn focused(rt: &Runtime<State>) -> String {
    let ts = rt.state.focused_message();
    ts.expect("a focused message").to_string()
}

#[test]
fn the_arrow_keys_pass_a_run_in_one_step_and_no_message_key_applies() {
    let mut rt = open();
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    let all = rows(&rt);
    let run = last_run(&all);
    for _ in run + 1..all.len() {
        key(&mut rt, Key::Up);
    }
    assert_eq!(focused(&rt), all[run].ts);
    assert!(has_key(&rt, all[run].key()), "scrolled into view");
    rt.state.record_commands();
    for k in ['r', 'e', 't', 'u', 'a', 'p', 'f'] {
        key(&mut rt, Key::Command(k));
    }
    assert_eq!(rt.state.picker_message(), None);
    assert_eq!(rt.state.sent_commands(), Vec::<Command>::new());
    assert_eq!(focused(&rt), all[run].ts);
    key(&mut rt, Key::Up);
    assert_eq!(focused(&rt), all[run - 1].ts);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt), all[run + 1].ts);
}

/// All the names are in the tooltip, which the keyboard opens without the pointer.
#[test]
fn a_run_with_the_keyboard_focus_shows_all_its_names() {
    let mut rt = open();
    let all = rows(&rt);
    let run = last_run(&all);
    let names = all[run].run.as_ref().expect("a run").names.clone();
    let tip = |rt: &Runtime<State>| rt.help_tooltip().map(|t| t.0.to_string());
    assert_eq!(tip(&rt), None, "not as the app starts");
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    for _ in run + 1..all.len() {
        key(&mut rt, Key::Up);
    }
    assert_eq!(tip(&rt), Some(names.clone()));
    rt.window_focus(false);
    settle(&mut rt);
    assert_eq!(tip(&rt), None, "not while the window is in the back");
    rt.window_focus(true);
    settle(&mut rt);
    assert_eq!(tip(&rt), Some(names));
    key(&mut rt, Key::Up);
    assert_eq!(tip(&rt), None, "gone with the focus");
    // A click gives no row the focus.
    let mut rt = open();
    rt.click(all[run].key());
    pointer_away(&mut rt);
    settle(&mut rt);
    assert_eq!(tip(&rt), None);
}

#[test]
fn a_long_sentence_wraps_inside_a_small_window() {
    let mut rt = open();
    rt.set_viewport(slack_core::MIN_WINDOW, 1.0);
    let mut view = one_run(&rt);
    let mut row = (*view.messages[0]).clone();
    let run = row.run.as_mut().expect("a run");
    run.text = "Barbara Liskov and Ken Thompson joined, ".repeat(6);
    view.messages = vec![Arc::new(row)];
    lands(&mut rt, view);
    let list = info(&rt, "message-list").expect("the list").rect;
    let words = info(&rt, "join-words").expect("the sentence").rect;
    assert!(
        words[0] + words[2] <= list[0] + list[2] + 0.5,
        "{words:?} {list:?}"
    );
    assert!(words[3] > 30.0, "on more lines: {words:?}");
}

#[test]
fn a_jump_to_a_hidden_message_lands_on_its_row() {
    let mut rt = open();
    let all = rows(&rt);
    let run = &all[last_run(&all)];
    let hidden = run.oldest_ts().to_string();
    assert_ne!(hidden, run.ts);
    rt.state.send(Command::JumpToMessage {
        channel: CH.into(),
        ts: hidden,
        thread_ts: None,
    });
    wait(&mut rt, "the tint", |s| s.view_state().highlight.is_some());
    settle(&mut rt);
    let row = info(&rt, run.key()).expect("the run's row");
    let tint = info(&rt, "flash").expect("a tint");
    assert!(
        tint.path.starts_with(&row.path),
        "{} {}",
        tint.path,
        row.path
    );
}

#[test]
fn a_live_join_extends_the_row_in_place() {
    let mut rt = open();
    let before = rows(&rt).len();
    let team = rt.state.view_state().team_id.clone();
    let join = |rt: &mut Runtime<State>, n: usize| {
        rt.state.demo_tick_in(&team);
        wait(rt, "the join", |s| {
            let newest = s.view_state().messages.last().cloned();
            newest.is_some_and(|m| m.all_ts().count() == n)
                && s.view_state().messages.len() == before + 1
        });
        settle(rt);
        rows(rt).pop().expect("a row")
    };
    let one = join(&mut rt, 1);
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    let at = info(&rt, one.key()).expect("the single row").rect;
    let two = join(&mut rt, 2);
    assert_eq!(two.key(), one.key(), "the same row");
    assert_eq!(focused(&rt), two.ts, "the focus stays on it");
    let now = info(&rt, two.key()).expect("the run's row").rect;
    assert!(
        (now[1] + now[3] - (at[1] + at[3])).abs() < 1.0,
        "{at:?} {now:?}"
    );
    let three = join(&mut rt, 3);
    assert_eq!(three.key(), one.key());
}

fn lands(rt: &mut Runtime<State>, view: ViewState) {
    rt.update(|s, tx| s.wake_with(view, tx));
    settle(rt);
}

/// `row`, a run, with `n` more hidden messages before its oldest.
fn with_older(row: &MessageRow, n: usize) -> Arc<MessageRow> {
    let mut row = row.clone();
    let run = row.run.as_mut().expect("a run");
    let oldest: f64 = run.older.first().expect("hidden").parse().expect("a ts");
    let more = (1..=n).rev().map(|i| format!("{:.6}", oldest - i as f64));
    run.older.splice(0..0, more);
    Arc::new(row)
}

/// The open channel as one short run row with older history out there.
fn one_run(rt: &Runtime<State>) -> ViewState {
    let mut view = rt.state.view_state().clone();
    let run = view.messages[last_run(&view.messages)].clone();
    view.messages = vec![run];
    view.has_older = true;
    view
}

#[test]
fn older_history_keeps_loading_while_pages_collapse_into_a_run() {
    let mut rt = open();
    rt.state.record_commands();
    let older = |rt: &Runtime<State>| count(rt, |c| matches!(c, Command::LoadOlder));
    let mut view = one_run(&rt);
    lands(&mut rt, view.clone());
    let first = older(&rt);
    assert!(first >= 1, "the window is not filled");
    // Each page merges into the run: as many rows, the same geometry.
    for n in 1..=3 {
        view.messages = vec![with_older(&view.messages[0], 100)];
        lands(&mut rt, view.clone());
        assert_eq!(older(&rt), first + n, "page {n}");
        // The same view again asks nothing: one request per oldest message.
        lands(&mut rt, view.clone());
        assert_eq!(older(&rt), first + n, "no request loop");
    }
}

#[test]
fn the_unread_bar_goes_when_its_message_is_hidden_in_a_run_on_screen() {
    let mut rt = open();
    let mut view = one_run(&rt);
    let hidden = view.messages[0].oldest_ts().to_string();
    view.unread_bar = Some(UnreadBar {
        first: Some(hidden.clone()),
        count: 2,
        more: false,
        since: hidden,
    });
    lands(&mut rt, view);
    assert!(!has_key(&rt, "unread-bar"));
}

#[test]
fn page_up_counts_rows_not_the_messages_of_a_run() {
    let landing = |hidden: usize| {
        let mut rt = open();
        let mut view = rt.state.view_state().clone();
        let run = last_run(&view.messages);
        view.messages[run] = with_older(&view.messages[run], hidden);
        // More rows than a page, all older than the loaded ones.
        let plain = view.messages.last().expect("a row").clone();
        let filler = (0..60).map(|i| {
            let mut row = (*plain).clone();
            (row.ts, row.run, row.day) = (format!("{i}.000000"), None, None);
            Arc::new(row)
        });
        view.messages.splice(0..0, filler);
        lands(&mut rt, view);
        press(&mut rt, Key::Up, Mods::SHIFT);
        settle(&mut rt);
        key(&mut rt, Key::PageUp);
        focused(&rt)
    };
    let plain = landing(0);
    assert_ne!(plain, "0.000000", "a page does not reach the top");
    assert_eq!(landing(200), plain);
}

/// The oldest history page lands on `view`: it merges into the run.
fn page(view: &mut ViewState) {
    view.messages = vec![with_older(&view.messages[0], 100)];
}

fn older_asked(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::LoadOlder))
}

/// Scrolled to the top with a page asked: `cover` hides the list, the page lands, and no
/// further page is asked until `uncover` draws the list again.
fn a_hidden_list_asks_no_more(
    mut rt: Runtime<State>,
    cover: impl FnOnce(&mut Runtime<State>, &mut ViewState),
    uncover: impl FnOnce(&mut Runtime<State>, &mut ViewState),
) {
    rt.state.record_commands();
    let mut view = one_run(&rt);
    lands(&mut rt, view.clone());
    let first = older_asked(&rt);
    assert!(first >= 1, "the window is not filled");
    cover(&mut rt, &mut view);
    lands(&mut rt, view.clone());
    page(&mut view);
    lands(&mut rt, view.clone());
    lands(&mut rt, view.clone());
    assert_eq!(older_asked(&rt), first, "nothing while hidden");
    uncover(&mut rt, &mut view);
    lands(&mut rt, view.clone());
    assert_eq!(older_asked(&rt), first + 1, "still short of a window");
    lands(&mut rt, view);
    assert_eq!(older_asked(&rt), first + 1, "no request loop");
}

#[test]
fn older_history_waits_while_search_replaces_the_list() {
    a_hidden_list_asks_no_more(
        open(),
        |_, v| v.search = Some(SearchView::default()),
        |_, v| v.search = None,
    );
}

#[test]
fn older_history_waits_while_threads_replaces_the_list() {
    let mut other = demo_runtime_keys();
    press(&mut other, Key::Command('t'), Mods::CMD | Mods::SHIFT);
    wait(&mut other, "threads", |s| s.view_state().view.is_some());
    let threads = other.state.view_state().view.clone();
    a_hidden_list_asks_no_more(open(), |_, v| v.view = threads, |_, v| v.view = None);
}

#[test]
fn older_history_waits_under_the_files_tab() {
    a_hidden_list_asks_no_more(
        open(),
        |_, v| v.channel_tab = ChannelTab::Files,
        |_, v| v.channel_tab = ChannelTab::Messages,
    );
}

#[test]
fn older_history_waits_under_a_covering_thread() {
    let mut rt = open();
    rt.set_viewport((1400.0, 800.0), 1.0);
    let ts = rows(&rt).last().expect("a row").ts.clone();
    rt.state.send(Command::OpenThread {
        channel: CH.into(),
        ts,
    });
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    a_hidden_list_asks_no_more(
        rt,
        |rt, _| {
            rt.set_viewport((1000.0, 800.0), 1.0);
            settle(rt);
            assert!(has_key(rt, "thread-main"), "the thread covers the list");
        },
        // Widening uncovers the list: no view lands for it.
        |rt, _| {
            rt.set_viewport((1400.0, 800.0), 1.0);
            settle(rt);
        },
    );
}
