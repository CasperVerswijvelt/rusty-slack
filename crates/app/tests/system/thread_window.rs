//! A thread in a window of its own.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Span, Status, TextStyle, WindowCommand, permalink, thread_window_key};
use std::sync::Arc;
use support::windows::{self, handed, in_window, read};
use support::{click, has_key, press, settle, settle_frames, type_text, wait};

/// Makes a link to `url` the text of the first message of the window of `w`, its thread's in a
/// thread's window, and clicks it.
fn follow(w: &mut Runtime<State>, url: &str) {
    let link = Span::Link {
        url: url.into(),
        text: "a link".into(),
        style: TextStyle::default(),
    };
    // A publish still on its way would take the link out again.
    windows::hold_core(w);
    w.update(|s, _| {
        s.edit_view(|v| {
            let row = match &mut v.thread {
                Some(thread) => thread.rows.first_mut(),
                None => v.messages.last_mut(),
            };
            // A new row, so that it is drawn again.
            let row = row.expect("a message");
            let mut with = (**row).clone();
            with.spans = vec![link];
            *row = Arc::new(with);
        })
    });
    w.invalidate();
    settle(w);
    click(w, url);
    w.state.core_held = false;
    w.update(|s, _| s.refresh());
    settle(w);
}

/// A link to message `ts` of the channel of window `of`, in thread `root`.
fn link_to(rt: &Runtime<State>, of: &str, ts: &str, root: Option<&str>) -> String {
    let channel = slack_core::window_parts(of).0;
    permalink(&rt.state.view_state().workspace_url, channel, ts, root)
}

/// Whether a link went to the main window.
fn went_to_main(rt: &Runtime<State>) -> bool {
    let sent = rt.state.sent_commands();
    sent.iter().any(|c| matches!(c, Command::OpenLinked { .. }))
}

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

/// Clicks a link to reply `nth` of the thread (0 is its first message), which stays.
fn follow_into_thread(nth: usize) {
    let (mut rt, root, of, key) = thread_beside();
    let thread = |s: &State| s.view_state().extra[&of].thread.clone();
    wait(&mut rt, "its replies", |s| {
        thread(s).is_some_and(|t| t.rows.len() > 1)
    });
    let ts = thread(&rt.state).unwrap().rows[nth].ts.clone();
    // Written out: `permalink` leaves the thread off its first message.
    let url = format!("{}?thread_ts={root}", link_to(&rt, &of, &ts, Some(&ts)));
    in_window(&mut rt, &key, |w| follow(w, &url));
    handed(&mut rt);
    assert!(!went_to_main(&rt));
    wait(&mut rt, "the thread still there", |s| {
        thread(s).is_some_and(|t| t.root_ts == root && t.rows.len() > 1)
    });
}

#[test]
fn a_link_to_a_reply_stays_in_its_thread_window() {
    follow_into_thread(1);
}

#[test]
fn a_link_to_the_first_message_leaves_the_thread_window_whole() {
    follow_into_thread(0);
}

#[test]
fn a_link_to_another_channel_leaves_the_thread_window() {
    let (mut rt, root, _, key) = thread_beside();
    let here = rt.state.view_state().workspace_url.clone();
    let url = permalink(&here, "CDEMOENG", &root, None);
    in_window(&mut rt, &key, |w| follow(w, &url));
    handed(&mut rt);
    wait(&mut rt, "that channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
}

/// The address "Copy link" gives for the thread's first message, from the More menu of the
/// window `rt` draws, in the pane with `prefix`.
fn copy_first(rt: &mut Runtime<State>, root: &str) -> String {
    settle(rt);
    support::hover(rt, &format!("thread-{root}"));
    settle(rt);
    click(rt, &format!("thread-more-{root}"));
    click(rt, "menu-copy-link");
    settle(rt);
    rt.take_copy_request().expect("copied").to_string()
}

#[test]
fn the_first_message_copied_in_a_thread_window_is_a_link_that_stays_there() {
    let (mut rt, root, of, key) = thread_beside();
    let plain = link_to(&rt, &of, &root, None);
    // Beside the channel it is the message's own link.
    assert_eq!(copy_first(&mut rt, &root), plain);
    let thread = |s: &State| s.view_state().extra[&of].thread.clone();
    wait(&mut rt, "its replies", |s| {
        thread(s).is_some_and(|t| t.rows.len() > 1)
    });
    let mut copied = String::new();
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        copied = copy_first(w, &root);
    });
    let channel = slack_core::window_parts(&of).0;
    assert_eq!(copied, format!("{plain}?thread_ts={root}&cid={channel}"));
    in_window(&mut rt, &key, |w| follow(w, &copied));
    handed(&mut rt);
    assert!(!went_to_main(&rt));
}

#[test]
fn a_profile_link_in_a_thread_window_opens_the_profile_in_the_main_one() {
    let (mut rt, _, _, key) = thread_beside();
    let here = rt.state.view_state().workspace_url.clone();
    let url = slack_core::profile_url(&here, "UDEMO6").unwrap();
    in_window(&mut rt, &key, |w| follow(w, &url));
    handed(&mut rt);
    wait(&mut rt, "the profile", |s| {
        let p = s.view_state().full_profile.as_ref();
        p.is_some_and(|p| p.user_id == "UDEMO6")
    });
    assert!(rt.take_url_requests().is_empty());
}

#[test]
fn a_profile_link_of_another_workspace_switches_to_it() {
    let (mut rt, _, _, key) = thread_beside();
    rt.state.add_second_demo();
    wait(&mut rt, "the second workspace", |s| {
        s.view_in("TDEMO2").is_some_and(|v| v.selected.is_some())
    });
    let there = rt.state.view_in("TDEMO2").unwrap().workspace_url.clone();
    // Nobody this workspace knows: the profile still opens and loads.
    let url = slack_core::profile_url(&there, "UNOBODY").unwrap();
    in_window(&mut rt, &key, |w| follow(w, &url));
    handed(&mut rt);
    wait(&mut rt, "their profile there", |s| {
        let v = s.view_state();
        let p = v.full_profile.as_ref();
        v.team_id == "TDEMO2" && p.is_some_and(|p| p.user_id == "UNOBODY")
    });
}

#[test]
fn a_link_to_another_workspace_leaves_the_thread_window() {
    let (mut rt, root, of, key) = thread_beside();
    rt.state.add_second_demo();
    wait(&mut rt, "the second workspace", |s| {
        s.view_in("TDEMO2").is_some_and(|v| v.selected.is_some())
    });
    // The same channel and thread, but of the other workspace.
    let there = rt.state.view_in("TDEMO2").unwrap().workspace_url.clone();
    let channel = slack_core::window_parts(&of).0;
    let url = permalink(&there, channel, &root, Some(&root));
    in_window(&mut rt, &key, |w| follow(w, &url));
    handed(&mut rt);
    wait(&mut rt, "the other workspace", |s| {
        s.view_state().team_id == "TDEMO2"
    });
}

#[test]
fn a_message_link_to_its_own_channel_stays_in_a_channel_window() {
    let mut rt = windows::launch();
    let of = "CDEMORND";
    let key = windows::open(&mut rt, of);
    let ts = rt.state.view_state().extra[of].messages[0].ts.clone();
    let url = link_to(&rt, of, &ts, None);
    in_window(&mut rt, &key, |w| follow(w, &url));
    handed(&mut rt);
    assert!(!went_to_main(&rt));
    wait(&mut rt, "the message", |s| {
        let shown = s.view_state().extra[of].highlight.as_ref();
        shown.is_some_and(|h| h.1 == ts)
    });
}

#[test]
fn signing_out_closes_a_thread_window() {
    let (mut rt, _, _, key) = thread_beside();
    let mut view = rt.state.view_state().clone();
    view.status = Status::SignedOut { by_user: false };
    rt.state.publish_view(Arc::new(view));
    rt.invalidate();
    settle(&mut rt);
    assert!(!windows::is_open(&rt, &key) && !rt.quitted());
}
