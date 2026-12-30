//! A second window on the same state: what is open or typed in one is not in the other.

use crate::support;
use rune::{ImageCache, Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, InviteState, MediaKey, TextLoad, WindowCommand};
use std::sync::Arc;
use support::windows::{self, in_window, is_open, read};
use support::{click, has_key, hover, info, press, settle, settle_frames, type_text, wait};

/// #random, open in a window of its own beside the main one.
const OTHER: &str = "CDEMORND";

/// The app with both windows, and the key of the second.
fn two_windows() -> (Runtime<State>, String) {
    beside(OTHER)
}

/// The same with conversation `id` in the second.
fn beside(id: &str) -> (Runtime<State>, String) {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, id);
    (rt, key)
}

/// The newest message of the window of `rt`.
fn newest(rt: &mut Runtime<State>) -> String {
    read(rt, |s| s.view_state().messages.last().unwrap().ts.clone())
}

/// Sends a message from the second window and starts its edit there. Returns its ts.
fn edit_in(rt: &mut Runtime<State>, key: &str) -> String {
    in_window(rt, key, |w| {
        click(w, "composer-input");
        type_text(w, "sent beside");
        assert_eq!(read(w, |s| s.composer_text().to_string()), "sent beside");
        press(w, Key::Enter, Mods::NONE);
        assert_eq!(read(w, |s| s.composer_text().to_string()), "");
    });
    wait(rt, "the sent message", |s| {
        let last = s.view_state().extra[OTHER].messages.last().unwrap();
        last.local_id.is_none()
            && last
                .edit_doc
                .as_ref()
                .is_some_and(|d| d.to_draft().ends_with("sent beside"))
    });
    in_window(rt, key, |w| {
        settle_frames(w);
        press(w, Key::Up, Mods::NONE);
        settle_frames(w);
        type_text(w, ", edited");
        newest(w)
    })
}

#[test]
fn what_is_done_in_one_window_stays_in_it() {
    let (mut rt, key) = two_windows();
    let channel = rt.state.view_state().selected.clone();
    assert_ne!(channel.as_deref(), Some(OTHER));

    // Its composer, and a command that acts in the window it came from.
    let ts = edit_in(&mut rt, &key);
    let sent = |s: &State, f: fn(&Command) -> bool| {
        let mut all = s.sent_commands().iter();
        all.any(|c| matches!(c, Command::Window(WindowCommand::In(id, c)) if id == OTHER && f(c)))
    };
    assert!(sent(&rt.state, |c| matches!(c, Command::SendDoc { .. })));
    assert_eq!(rt.state.composer_text(), "");

    // Its edit.
    let edit = |s: &State| {
        let text = s.edit_field_text().map(str::to_string);
        (s.editing().map(str::to_string), text)
    };
    let theirs = in_window(&mut rt, &key, |w| read(w, edit));
    assert_eq!(
        theirs,
        (Some(ts.clone()), Some("sent beside, edited".into()))
    );
    assert_eq!(edit(&rt.state), (None, None));

    // Its menu, while the main window's list and composer go on.
    let row = in_window(&mut rt, &key, |w| {
        press(w, Key::Escape, Mods::NONE);
        settle_frames(w);
        let row = newest(w);
        hover(w, &row);
        click(w, &format!("more-{row}"));
        assert!(read(w, State::menu_open));
        row
    });
    assert!(!rt.state.menu_open());
    type_text(&mut rt, "typed here");
    assert_eq!(rt.state.composer_text(), "typed here");
    in_window(&mut rt, &key, |w| {
        assert!(
            read(w, State::menu_open),
            "a key in the main window left it"
        );
        assert_eq!(read(w, |s| s.composer_text().to_string()), "");
        press(w, Key::Escape, Mods::NONE);
        settle_frames(w);
        // Its thread.
        hover(w, &row);
        click(w, &format!("reply-{row}"));
    });
    wait(&mut rt, "the thread beside", |s| {
        s.view_state().extra[OTHER].thread.is_some()
    });
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        assert!(has_key(w, "thread-composer-input"));
    });
    assert!(rt.state.view_state().thread.is_none());
}

#[test]
fn typing_redraws_another_window_only_when_it_shows_the_same_box() {
    let (mut rt, key) = two_windows();
    // From here on only the keys themselves can redraw a window.
    windows::hold_core(&mut rt);
    settle(&mut rt);
    let beside = |rt: &mut Runtime<State>| in_window(rt, &key, |w| w.stats.commits);
    let still = |rt: &mut Runtime<State>| {
        in_window(rt, &key, settle_frames);
        settle_frames(rt);
        in_window(rt, &key, settle_frames);
    };

    // In another conversation, from either side. The first letter starts a draft, which may
    // redraw both.
    click(&mut rt, "composer-input");
    type_text(&mut rt, "o");
    still(&mut rt);
    let before = beside(&mut rt);
    type_text(&mut rt, "nly here");
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle_frames(&mut rt);
    in_window(&mut rt, &key, settle_frames);
    assert_eq!(rt.state.composer_text(), "only her");
    assert_eq!(beside(&mut rt), before);
    in_window(&mut rt, &key, |w| {
        click(w, "composer-input");
        type_text(w, "o");
        settle_frames(w);
    });
    still(&mut rt);
    let before = rt.stats.commits;
    in_window(&mut rt, &key, |w| {
        type_text(w, "nly there");
        settle_frames(w);
    });
    settle_frames(&mut rt);
    assert_eq!(rt.stats.commits, before);

    // In the same one: the box beside shows each key.
    rt.state.core_held = false;
    rt.state.send(Command::OpenChannel(OTHER.into()));
    wait(&mut rt, "the same conversation", |s| {
        s.view_state().selected.as_deref() == Some(OTHER)
    });
    windows::hold_core(&mut rt);
    let shown = |rt: &mut Runtime<State>| {
        settle_frames(rt);
        info(rt, "composer-input").and_then(|i| i.text)
    };
    assert_eq!(shown(&mut rt).as_deref(), Some("only there"));
    in_window(&mut rt, &key, |w| type_text(w, "!"));
    assert_eq!(shown(&mut rt).as_deref(), Some("only there!"));
    click(&mut rt, "composer-input");
    press(&mut rt, Key::End, Mods::NONE);
    type_text(&mut rt, "?");
    let there = in_window(&mut rt, &key, shown);
    assert_eq!(there.as_deref(), Some("only there!?"));
}

#[test]
fn a_window_keeps_its_conversation_and_hands_back_its_edit() {
    let (mut rt, key) = two_windows();
    let ts = edit_in(&mut rt, &key);
    wait(&mut rt, "both workspaces", |s| {
        s.workspace_teams().0.len() == 2
    });

    // The main window shows the other workspace.
    press(&mut rt, Key::Command('2'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        assert!(has_key(w, &ts), "its rows are still there");
        let shown = read(w, |s| s.view_state().selected.clone());
        assert_eq!(shown.as_deref(), Some(OTHER));
        type_text(w, " twice");
        assert_eq!(
            read(w, |s| s.editing().map(str::to_string)),
            Some(ts.clone())
        );
    });

    // Its conversation closes: its state goes, and the edit waits for the message to show again.
    press(&mut rt, Key::Command('1'), Mods::CMD);
    settle(&mut rt);
    rt.state
        .send(Command::Window(WindowCommand::Close(OTHER.into())));
    wait(&mut rt, "it closed", |s| s.view_state().extra.is_empty());
    assert_eq!(rt.state.window_of(OTHER), None);
    assert!(!is_open(&rt, &key));
    rt.state.send(Command::OpenChannel(OTHER.into()));
    wait(&mut rt, "it in the main window", |s| s.editing().is_some());
    assert_eq!(
        rt.state.edit_field_text(),
        Some("sent beside, edited twice")
    );
}

#[test]
fn a_text_file_opens_large_in_its_window() {
    // The demo's log, in the DM with Grace.
    let (mut rt, key) = beside("DDEMO2");
    in_window(&mut rt, &key, |w| click(w, "file-open-FDEMOTEXT2"));
    wait(&mut rt, "the text", |s| {
        let text = s.view_state().text_view.as_ref();
        text.is_some_and(|t| matches!(t.load, TextLoad::Ready(_)))
    });
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        assert!(has_key(w, "text-row-0"));
    });
}

/// Mentions Barbara, who is in no channel, in the window `f` runs in, and presses "Invite and
/// send" in the question.
fn invite(rt: &mut Runtime<State>, id: &str, in_it: impl Fn(&mut Runtime<State>, Step)) {
    in_it(rt, |w| {
        click(w, "composer-input");
        type_text(w, " @barbara");
        press(w, Key::Enter, Mods::NONE);
        type_text(w, "look");
        let doc = read(w, State::composer_doc);
        assert!(!slack_core::mentioned_people(&doc).is_empty());
    });
    wait(rt, &format!("the member list of {id}"), |s| {
        let audience = s.view_state().audiences.get(id);
        audience.is_some_and(|a| a.roster.is_some())
    });
    in_it(rt, |w| {
        settle_frames(w);
        press(w, Key::Enter, Mods::NONE);
        settle_frames(w);
        click(w, "absent-invite");
    });
}

type Step = fn(&mut Runtime<State>);

#[test]
fn an_invite_waits_for_its_own_answer_in_each_window() {
    let (mut rt, key) = two_windows();
    const MAIN: &str = "CDEMODSN";
    rt.state.send(Command::OpenChannel(MAIN.into()));
    wait(&mut rt, "the main window's channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(MAIN) && !v.messages.is_empty()
    });
    settle(&mut rt);
    invite(&mut rt, MAIN, |rt, f| f(rt));
    wait(&mut rt, "the first invite", |s| {
        s.view_state().absent_invite.state == InviteState::Done
    });
    invite(&mut rt, OTHER, |rt, f| in_window(rt, &key, f));
    let asked: Vec<u64> = (rt.state.sent_commands().iter())
        .filter_map(|c| match c {
            Command::InviteAbsent { request, .. } => Some(*request),
            Command::Window(WindowCommand::In(_, c)) => match &**c {
                Command::InviteAbsent { request, .. } => Some(*request),
                _ => None,
            },
            _ => None,
        })
        .collect();
    // With the number of the first, its answer would send the second message at once.
    assert_eq!(asked, [1, 2]);
}

#[test]
fn a_message_deleted_under_the_focus_is_said_by_its_window() {
    let (mut rt, key) = two_windows();
    let ts = edit_in(&mut rt, &key);
    in_window(&mut rt, &key, |w| {
        press(w, Key::Escape, Mods::NONE);
        press(w, Key::Up, Mods::SHIFT);
        settle(w);
        w.take_announcements();
    });
    rt.state.send(Command::Delete {
        channel: OTHER.into(),
        ts: ts.clone(),
    });
    wait(&mut rt, "the delete", |s| {
        let extra = &s.view_state().extra[OTHER];
        !extra.messages.iter().any(|m| m.ts == ts)
    });
    let said = in_window(&mut rt, &key, |w| {
        settle_frames(w);
        w.take_announcements()
    });
    assert!(said.iter().any(|a| a.0 == "Message deleted"), "{said:?}");
}

/// How often the window keyed `key` was built, after it and the main one had their frames.
fn builds(rt: &mut Runtime<State>, key: &str) -> u64 {
    settle(rt);
    in_window(rt, key, |w| {
        settle_frames(w);
        w.stats.commits
    })
}

#[test]
fn a_change_in_the_conversation_of_another_window_reaches_it() {
    let (mut rt, key) = two_windows();
    let before = builds(&mut rt, &key);
    assert_ne!(rt.state.view_state().selected.as_deref(), Some(OTHER));
    rt.state.send(Command::Send {
        channel: OTHER.into(),
        thread_ts: None,
        text: "for the other window".into(),
        broadcast: false,
    });
    wait(&mut rt, "the message beside", |s| {
        let last = s.view_state().extra[OTHER].messages.last().unwrap();
        last.local_id.is_none()
    });
    assert!(builds(&mut rt, &key) > before);
    let ts = in_window(&mut rt, &key, |w| {
        let last = read(w, newest_key);
        assert!(has_key(w, &last), "the new row is not drawn");
        last
    });
    assert!(rt.state.view_state().messages.iter().all(|m| m.ts != ts));
}

fn newest_key(s: &State) -> String {
    s.view_state().messages.last().unwrap().key().to_string()
}

#[test]
fn an_event_elsewhere_does_not_rebuild_another_window() {
    // #design: the demo's events of these two rounds (a fixed sequence) do not post there.
    let (mut rt, key) = beside("CDEMODSN");
    // Once round the demo's events first: their pictures arrive, which may redraw both.
    let round = |rt: &mut Runtime<State>| {
        for _ in 0..5 {
            rt.state.demo_tick();
            settle(rt);
        }
    };
    round(&mut rt);
    let before = builds(&mut rt, &key);
    let shown = rt.state.view_state().messages.last().unwrap().ts.clone();
    round(&mut rt);
    assert_ne!(rt.state.view_state().messages.last().unwrap().ts, shown);
    assert_eq!(builds(&mut rt, &key), before);
}

fn wake(rt: &mut Runtime<State>) {
    // As a core's own wake-up.
    rt.update(|s, tx| s.take_news(tx));
}

#[test]
fn a_picture_that_ends_without_arriving_rebuilds_the_other_windows() {
    let (mut rt, key) = two_windows();
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    rt.state.image_size(&MediaKey("demo:nope".into()));
    wait(&mut rt, "its failure and the pictures", |s| {
        s.image_counts().1 == 1 && s.images_settled()
    });
    wake(&mut rt);
    let before = builds(&mut rt, &key);
    wake(&mut rt);
    assert_eq!(builds(&mut rt, &key), before, "nothing new");
    rt.state.retry_image_failures();
    wake(&mut rt);
    assert!(builds(&mut rt, &key) > before, "after a retry");

    // One core drops while the UI waits for it.
    let _held = rt.state.hold_media_fetches();
    let dropped = MediaKey("demo:nope-either".into());
    rt.state.image_size(&dropped);
    wake(&mut rt);
    let before = builds(&mut rt, &key);
    rt.state.forget_encoded(&dropped);
    wake(&mut rt);
    assert!(builds(&mut rt, &key) > before, "after a drop");
}

#[test]
fn pictures_on_screen_in_another_window_are_not_evicted() {
    let mut rt = windows::launch();
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    let loaded = |s: &State| s.all_requested_images_decoded() && s.images_settled();
    wait(&mut rt, "the main window's pictures", loaded);
    let keys = |s: &State| {
        let held = s.held_images().1.into_iter();
        held.map(|h| h.key).collect::<Vec<_>>()
    };
    let main = keys(&rt.state);
    let key = windows::open(&mut rt, "CDEMODSN");
    wait(&mut rt, "the other window's pictures", loaded);
    in_window(&mut rt, &key, settle);
    let mut beside = keys(&rt.state);
    beside.retain(|k| !main.contains(k));
    assert!(!beside.is_empty(), "it draws pictures of its own");

    rt.state.set_image_budget(1);
    for _ in 0..3 {
        rt.invalidate();
        settle(&mut rt);
        wake(&mut rt);
    }
    let held = keys(&rt.state);
    assert!(beside.iter().all(|k| held.contains(k)), "{beside:?}");
}
