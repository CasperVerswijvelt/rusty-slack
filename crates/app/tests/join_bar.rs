//! The join bar in place of the message box of a channel you are not in. Headless, on the main
//! demo, where #book-club is one to join.

mod support;
use rune::{Env, Key, Mods, Runtime, Tx};
use rusty_slack::ui::{self, State};
use slack_core::{ChannelAdminCommand, Command, ComposerBar};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use support::{
    count, demo_runtime_keys, demo_state, focused_key, has_key, has_text, info, press, settle,
    type_text, wait,
};

const BOOK_CLUB: &str = "CDEMOBOOK";

/// Takes the core's views as the app does (`wake_refresh`) until `done`, then lets it settle.
fn woken(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(&rt.state) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
        rt.frame(1.0 / 60.0);
    }
    settle(rt);
}

fn visit(mut rt: Runtime<State>) -> Runtime<State> {
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.state.open_channel(BOOK_CLUB);
    woken(&mut rt, "the visited channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(BOOK_CLUB)
            && !v.messages.is_empty()
            && v.composer_bar.is_some()
    });
    rt
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn joins(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::JoinShown { .. }))
}

fn listed(s: &State) -> bool {
    let rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
    rows.into_iter().any(|r| r.id == BOOK_CLUB)
}

#[test]
fn the_bar_replaces_the_box_and_nothing_can_be_written() {
    let mut rt = visit(demo_runtime_keys());
    assert!(has_key(&rt, "join-bar"));
    assert!(has_text(&rt, "#book-club"));
    for gone in ["composer", "composer-input", "composer-send"] {
        assert!(!has_key(&rt, gone), "{gone}");
    }
    let button = info(&rt, "join-button").expect("the button");
    assert_eq!(button.label.as_deref(), Some("Join #book-club"));

    let before = rt.state.sent_commands().len();
    type_text(&mut rt, "hello");
    press(&mut rt, Key::Enter, Mods::NONE);
    rt.paste("pasted");
    rt.drop_files(vec![PathBuf::from("/nowhere/t.png")], Some((700.0, 400.0)));
    press(&mut rt, Key::Command('o'), Mods::CMD);
    settle(&mut rt);
    let wrote = &rt.state.sent_commands()[before..];
    assert!(
        !wrote
            .iter()
            .any(|c| matches!(c, Command::Send { .. } | Command::AttachFiles { .. })),
        "{wrote:?}"
    );
    assert!(rt.state.sent_drafts().is_empty());
    assert!(!has_key(&rt, "composer-input"));
}

#[test]
fn joining_brings_the_box_back_with_the_focus() {
    let mut rt = visit(demo_runtime_keys());
    let first = rt.state.view_state().messages[0].ts.clone();
    let top = info(&rt, &first).expect("the first message").rect;
    assert!(!listed(&rt.state));
    click(&mut rt, "join-button");
    woken(&mut rt, "the join", |s| {
        s.view_state().composer_bar.is_none()
    });
    assert_eq!(joins(&rt), 1);
    assert!(!has_key(&rt, "join-bar"));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    assert!(listed(&rt.state));
    assert_eq!(rt.state.view_state().selected.as_deref(), Some(BOOK_CLUB));
    // A list that was not scrolled keeps its messages where the bottom edge puts them.
    let now = info(&rt, &first).expect("the first message").rect;
    assert!(now[1] <= top[1], "{now:?} {top:?}");
    type_text(&mut rt, "hi");
    settle(&mut rt);
    assert!(!rt.state.sent_drafts().is_empty());
}

#[test]
fn a_thread_there_shows_the_bar_too() {
    let mut rt = visit(demo_runtime_keys());
    let root = rt.state.view_state().messages[0].ts.clone();
    rt.state.notification_clicked(BOOK_CLUB, Some(&root));
    woken(&mut rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| t.composer_bar.is_some())
    });
    assert!(has_key(&rt, "thread-join-bar"));
    assert!(!has_key(&rt, "thread-composer-input"));
    click(&mut rt, "thread-join-button");
    woken(&mut rt, "the join", |s| {
        let v = s.view_state();
        v.composer_bar.is_none() && v.thread.as_ref().is_some_and(|t| t.composer_bar.is_none())
    });
    assert!(has_key(&rt, "composer-input"));
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
}

#[test]
fn a_narrow_window_keeps_the_button_whole() {
    let mut rt = Runtime::new(demo_state(), ui::view, (640.0, 600.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    let mut rt = visit(rt);
    let short = info(&rt, "join-button").expect("the button").rect;
    rt.state.edit_view(|v| {
        if let Some(ComposerBar::Join(bar)) = &mut v.composer_bar {
            bar.name = "a-very-long-channel-name-".repeat(6);
        }
    });
    rt.invalidate();
    settle(&mut rt);
    let bar = info(&rt, "join-bar").expect("the bar").rect;
    let button = info(&rt, "join-button").expect("the button").rect;
    assert!((button[2] - short[2]).abs() < 0.5, "{button:?} {short:?}");
    assert!(button[0] >= bar[0] && button[0] + button[2] <= bar[0] + bar[2]);
    assert!(bar[0] + bar[2] <= 640.0, "{bar:?}");
}

/// The toast sits above the box: with the bar in its place it must still show (a refused join).
#[test]
fn a_toast_shows_above_the_bar() {
    let mut rt = visit(demo_runtime_keys());
    let text = "Couldn't join #book-club. Try again.";
    rt.state.edit_view(|v| {
        v.toast = Some(slack_core::Toast {
            text: text.into(),
            undo: None,
            label: "Undo".into(),
            seq: 7,
        })
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(has_text(&rt, text));
    // Above the bar, as above the box.
    let toast = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(text) && !e.exiting)
        .expect("the toast")
        .rect;
    let bar = info(&rt, "join-bar").expect("the bar").rect;
    assert!(
        toast[1] + toast[3] <= bar[1] && bar[1] - toast[1] < 120.0,
        "{toast:?} {bar:?}"
    );
}

/// A bar that goes while the keyboard is on a message leaves the focus there.
#[test]
fn a_bar_that_goes_leaves_a_focused_message_alone() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    let held = rt.state.focused_message().map(str::to_string);
    assert!(held.is_some());
    // The bar as if you had left the channel, then you join in another client.
    rt.state.edit_view(|v| {
        v.composer_bar = Some(ComposerBar::Join(slack_core::JoinBar {
            channel: v.selected.clone().unwrap_or_default(),
            name: "here".into(),
            private: false,
            joining: false,
            button_label: "Join #here".into(),
        }))
    });
    rt.invalidate();
    settle(&mut rt);
    rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
    settle(&mut rt);
    assert!(!has_key(&rt, "join-bar"));
    assert_eq!(rt.state.focused_message(), held.as_deref());
    assert_ne!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn an_archived_channel_has_its_own_bar_in_place_of_the_box() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.state.edit_view(|v| {
        v.composer_bar = Some(ComposerBar::Archived(slack_core::ArchivedBar {
            channel: v.selected.clone().unwrap_or_default(),
            name: "here".into(),
            private: false,
            can_unarchive: true,
            unarchiving: false,
        }))
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(has_key(&rt, "archived-bar") && has_key(&rt, "archived-close"));
    assert!(!has_key(&rt, "composer-input"));
    click(&mut rt, "join-button");
    let sent = count(&rt, |c| {
        matches!(
            c,
            Command::ChannelAdmin(ChannelAdminCommand::Unarchive { .. })
        )
    });
    assert_eq!(sent, 1);
}
