//! The main window and a conversation's: what closing, covering or losing one means for the other.

use crate::support;
use rune::{Key, Mods, QuitReason, QuitResponse, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, Status, WindowCommand};
use std::sync::Arc;
use std::time::Duration;
use support::windows::{self, close_main, handed, in_window, is_open, read};
use support::{has_key, press, scaled, settle, type_text, wait};

const RANDOM: &str = "CDEMORND";
const DESIGN: &str = "CDEMODSN";

/// It was covered and shows again: nothing of that is the main window's.
#[test]
fn a_covered_conversation_window_coming_back_leaves_the_main_one_closed() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    close_main(&mut rt);
    in_window(&mut rt, &key, |w| {
        w.update(|s, tx| ui::on_visibility(s, false, tx));
        w.update(|s, tx| ui::on_visibility(s, true, tx));
    });
    assert!(rt.state.is_window_closed());
    // The Dock icon, with that window minimized: Rune says none shows.
    rt.update(|s, tx| assert!(ui::on_reopen(s, false, tx), "the app opens it itself"));
    assert!(!rt.state.is_window_closed());
    rt.update(|s, tx| assert!(!ui::on_reopen(s, true, tx), "it is open"));
}

/// Where no Dock or tray can bring the app back, one window always stays.
#[test]
fn the_last_window_going_by_itself_brings_the_main_one_back() {
    let mut rt = windows::launch();
    rt.state.no_way_back = true;
    let left = windows::open(&mut rt, RANDOM);
    let other = windows::open(&mut rt, DESIGN);
    close_main(&mut rt);
    for (channel, key, back) in [(RANDOM, left, false), (DESIGN, other, true)] {
        rt.state.send(Command::Leave {
            channel: channel.into(),
        });
        wait(&mut rt, "it to go", |s| {
            !s.view_state().extra.contains_key(channel)
        });
        assert!(!is_open(&rt, &key));
        assert_eq!(!rt.state.is_window_closed(), back, "{channel}");
    }
}

#[test]
fn a_held_quit_keeps_the_last_window_and_asks_in_the_main_one() {
    let mut rt = windows::launch();
    rt.state.no_way_back = true;
    rt.state.set_quit_wait(scaled(Duration::from_secs(20)));
    let key = windows::open(&mut rt, RANDOM);
    close_main(&mut rt);
    rt.state.refuse_writes(true);
    in_window(&mut rt, &key, |w| type_text(w, "unsent"));
    settle(&mut rt);
    rt.request_close_window(&key);
    handed(&mut rt);
    settle(&mut rt);
    assert!(is_open(&rt, &key) && !rt.quitted());
    assert!(!rt.state.is_window_closed() && has_key(&rt, "quit-confirm"));
}

/// Asked for again before core answered the close: that answer must not close the new one.
#[test]
fn one_opened_again_while_it_closes_stays() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    let asked = |rt: &Runtime<State>| {
        let all = rt.state.sent_commands().iter();
        let open = |c: &&Command| matches!(c, Command::Window(WindowCommand::Open(_)));
        all.filter(open).count()
    };
    let before = asked(&rt);
    windows::hold_core(&mut rt);
    assert!(rt.request_close_window(&key));
    windows::modifier_click(&mut rt, RANDOM);
    assert_eq!(asked(&rt), before, "only once core let go");
    rt.state.core_held = false;
    rt.state.refresh();
    wait(&mut rt, "the next one", |s| {
        s.window_of(RANDOM).is_some_and(|k| k != key)
    });
    let again = windows::opened(&mut rt, RANDOM);
    assert!(is_open(&rt, &again) && !is_open(&rt, &key));
}

#[test]
fn closing_the_main_window_beside_it_quits_nothing_and_a_held_quit_brings_it_back() {
    let mut rt = windows::launch();
    rt.state.set_quit_wait(scaled(Duration::from_secs(20)));
    let key = windows::open(&mut rt, RANDOM);
    rt.state.refuse_writes(true);
    in_window(&mut rt, &key, |w| type_text(w, "unsent"));
    settle(&mut rt);
    close_main(&mut rt);
    assert!(is_open(&rt, &key));

    // One opened meanwhile gets its window too.
    let other = windows::open(&mut rt, DESIGN);
    assert!(is_open(&rt, &other));

    let answer = in_window(&mut rt, &key, |w| {
        let mut answer = None;
        w.update(|s, tx| answer = Some(ui::on_quit_request(s, QuitReason::User, tx)));
        answer
    });
    assert_eq!(answer, Some(QuitResponse::Defer));
    handed(&mut rt);
    settle(&mut rt);
    assert!(!rt.state.is_window_closed());
    assert!(has_key(&rt, "quit-confirm"));
    assert_eq!(rt.state.quit_count(), 0);
    in_window(&mut rt, &key, |w| {
        assert!(!has_key(w, "quit-confirm"));
        assert_eq!(read(w, |s| s.composer_text().to_string()), "unsent");
    });
}

#[test]
fn signing_out_closes_it() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    let mut view = rt.state.view_state().clone();
    view.status = Status::SignedOut { by_user: false };
    rt.state.publish_view(Arc::new(view));
    rt.invalidate();
    settle(&mut rt);
    assert!(!is_open(&rt, &key) && !rt.quitted());
}

/// Cmd+Shift+W, Ctrl+Shift+W off macOS. Off macOS the Ctrl+W handler must not take it.
fn reopen(rt: &mut Runtime<State>) {
    let mods = Mods {
        shift: true,
        ..support::primary()
    };
    press(rt, Key::Command('w'), mods);
    settle(rt);
}

#[test]
fn the_reopen_shortcut_brings_back_the_windows_closed_last() {
    let mut rt = windows::launch();
    let first = windows::open(&mut rt, RANDOM);
    let second = windows::open(&mut rt, DESIGN);
    // With nothing closed the menu entry is disabled.
    assert!(!rt.state.can_reopen_window());
    for (channel, key) in [(DESIGN, second), (RANDOM, first)] {
        assert!(rt.request_close_window(&key));
        wait(&mut rt, "it to go", |s| {
            !s.view_state().extra.contains_key(channel)
        });
    }
    rt.window_focus(true);
    settle(&mut rt);
    assert!(rt.state.can_reopen_window());

    reopen(&mut rt);
    assert!(!rt.state.is_window_closed(), "the main one stayed");
    let again = windows::opened(&mut rt, RANDOM);
    // From that window: the one still open is passed over.
    in_window(&mut rt, &again, reopen);
    let other = windows::opened(&mut rt, DESIGN);
    assert!(is_open(&rt, &again) && is_open(&rt, &other));
    settle(&mut rt);
    assert!(!rt.state.can_reopen_window());
}

#[test]
fn a_reopen_right_after_a_close_takes_the_window_just_closed() {
    let mut rt = windows::launch();
    let first = windows::open(&mut rt, RANDOM);
    let second = windows::open(&mut rt, DESIGN);
    assert!(rt.request_close_window(&first));
    wait(&mut rt, "it to go", |s| {
        !s.view_state().extra.contains_key(RANDOM)
    });
    rt.window_focus(true);
    // Core has not answered the second close yet.
    windows::hold_core(&mut rt);
    assert!(rt.request_close_window(&second));
    reopen(&mut rt);
    rt.state.core_held = false;
    wait(&mut rt, "that one again", |s| {
        s.window_of(DESIGN).is_some_and(|k| k != second)
    });
    assert!(rt.state.window_of(RANDOM).is_none(), "not the older one");
}

#[cfg(target_os = "macos")]
#[test]
fn the_reopen_menu_entry_follows_the_window_and_workspace_in_front() {
    let mut rt = windows::launch();
    rt.state.tray_ready();
    let closed = windows::open(&mut rt, RANDOM);
    let other = windows::open(&mut rt, DESIGN);
    assert!(rt.request_close_window(&closed));
    wait(&mut rt, "it to go", |s| {
        !s.view_state().extra.contains_key(RANDOM)
    });
    rt.window_focus(true);
    rt.update(|s, _| s.add_second_demo());
    wait(&mut rt, "the second workspace", |s| {
        s.view_in("TDEMO2").is_some_and(|v| !v.sections.is_empty())
    });
    assert!(rt.state.menu_offers_reopen());

    press(&mut rt, Key::Command('2'), Mods::CMD);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    assert!(!rt.state.menu_offers_reopen(), "nothing closed here");

    windows::to_front(&mut rt, &other);
    assert!(rt.state.menu_offers_reopen(), "that window's has one");
}
