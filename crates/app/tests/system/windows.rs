//! A second window on the same state: what is open or typed in one is not in the other.

use crate::support;
use rune::{App, AppSpec, Env, Key, Mods, Runtime, SharedWindowSpec};
use rusty_slack::ui::{self, State};
use slack_core::{Command, InviteState, TextLoad, WindowCommand};
use support::{
    click, demo_state, has_key, hover, press, settle, settle_frames, type_text, wait, wait_synced,
};

/// #random, open in a window of its own beside the main one.
const OTHER: &str = "CDEMORND";

/// The app with both windows, and the key of the second.
fn two_windows() -> (Runtime<State>, String) {
    beside(OTHER)
}

/// The same with conversation `id` in the second.
fn beside(id: &'static str) -> (Runtime<State>, String) {
    let app = App::new(AppSpec {
        poll: Some(ui::poll),
        on_key: Some(ui::on_key),
        ..AppSpec::new("Test", (1200.0, 800.0), demo_state, ui::view)
    })
    .turn_scope_with_key(ui::enter_window, ui::leave_window);
    let mut rt = app.headless_runtime((1200.0, 800.0), Env::new(true, 1.0));
    wait_synced(&mut rt);
    rt.state
        .send(Command::Window(WindowCommand::Open(id.into())));
    wait(&mut rt, "the conversation beside it", |s| {
        let extra = s.view_state().extra.get(id);
        extra.is_some_and(|c| !c.messages.is_empty())
    });
    let key = rt.state.extra_windows().remove(0);
    let spec = SharedWindowSpec::new(key.clone(), "Test", (900.0, 700.0), ui::extra_view)
        .poll(ui::extra_poll)
        .on_key(ui::on_key);
    rt.update(|_, tx| {
        tx.open_shared_window(spec);
    });
    rt.frame(0.0);
    in_window(&mut rt, &key, settle_frames);
    (rt, key)
}

fn in_window<R>(rt: &mut Runtime<State>, key: &str, f: impl FnOnce(&mut Runtime<State>) -> R) -> R {
    rt.with_window(key, f).expect("the second window")
}

/// What `f` reads in the turn of the window of `rt`.
fn read<R>(rt: &mut Runtime<State>, f: impl FnOnce(&State) -> R) -> R {
    let mut out = None;
    rt.update(|s, _| out = Some(f(s)));
    out.unwrap()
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
fn a_window_keeps_its_conversation_and_hands_back_its_edit() {
    let (mut rt, key) = two_windows();
    let ts = edit_in(&mut rt, &key);
    rt.update(|s, _| s.add_second_demo());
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
    assert!(rt.state.extra_windows().is_empty());
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        assert!(!has_key(w, &ts));
    });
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
