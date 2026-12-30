//! A thread in a window of its own.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, WindowCommand, thread_window_key};
use support::windows::{self, in_window, read};
use support::{click, has_key, press, settle, settle_frames, type_text, wait};

/// Opens a thread of the open conversation in the pane, then in a window of its own. Returns
/// its root and the window's two keys: core's and the app's.
fn thread_beside() -> (Runtime<State>, String, String, String) {
    let mut rt = windows::launch();
    let view = rt.state.view_state();
    let channel = view.selected.clone().unwrap();
    let parent = view.messages.iter().rev().find(|m| m.reply_count > 0);
    let root = parent.expect("a thread").ts.clone();
    rt.state.send(Command::OpenThread {
        channel: channel.clone(),
        ts: root.clone(),
    });
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    click(&mut rt, "thread-open-window");
    let of = thread_window_key(&channel, &root);
    let key = windows::opened(&mut rt, &of);
    (rt, root, of, key)
}

fn reply_text(rt: &mut Runtime<State>) -> String {
    read(rt, |s| s.thread_composer_text().to_string())
}

#[test]
fn a_thread_opens_filling_its_window_and_takes_a_reply_there() {
    let (mut rt, root, of, key) = thread_beside();
    let replies = |s: &State| {
        let thread = s.view_state().extra[&of].thread.as_ref();
        thread.map_or(0, |t| t.rows.len())
    };
    wait(&mut rt, "its replies", |s| replies(s) > 1);
    let before = replies(&rt.state);
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        assert!(!has_key(w, "composer-input"), "no channel box");
        assert!(!has_key(w, "thread-close"));
        assert_eq!(
            read(w, |s| s.view_state().thread.clone().unwrap().root_ts),
            root
        );
        // The keys start in the reply box.
        type_text(w, "from its own window");
        assert_eq!(reply_text(w), "from its own window");
        press(w, Key::Enter, Mods::NONE);
        assert_eq!(reply_text(w), "");
    });
    wait(&mut rt, "the reply", |s| replies(s) > before);
    let read_there = |c: &Command| {
        matches!(c, Command::Window(WindowCommand::In(_, c))
            if matches!(**c, Command::ViewedLatest { .. }))
    };
    assert!(!rt.state.sent_commands().iter().any(read_there));
}

#[test]
fn a_reply_draft_survives_closing_the_thread_window() {
    let (mut rt, _, of, key) = thread_beside();
    in_window(&mut rt, &key, |w| {
        click(w, "thread-composer-input");
        type_text(w, "half written");
    });
    assert!(rt.request_close_window(&key));
    wait(&mut rt, "it to go", |s| {
        !s.view_state().extra.contains_key(&of)
    });
    rt.window_focus(true);
    settle(&mut rt);
    let again = windows::open(&mut rt, &of);
    in_window(&mut rt, &again, |w| {
        settle_frames(w);
        assert_eq!(reply_text(w), "half written");
    });
}

#[test]
fn asking_for_a_thread_window_twice_gives_one() {
    let (mut rt, _, of, _) = thread_beside();
    let windows = rt.shared_window_keys().len();
    rt.window_focus(true);
    settle(&mut rt);
    click(&mut rt, "thread-open-window");
    settle(&mut rt);
    assert_eq!(rt.shared_window_keys().len(), windows);
    assert_eq!(rt.state.view_state().extra.len(), 1);
    assert!(rt.state.view_state().extra.contains_key(&of));
}
