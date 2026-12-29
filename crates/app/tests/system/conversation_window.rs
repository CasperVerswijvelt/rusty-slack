//! A conversation in a native window of its own: opening, focus, closing, and what it hands to
//! the main one.

use crate::support;
use rune::{Key, Mods, PhysicalInput, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, NoticeTarget, ViewKind};
use support::windows::{self, handed, in_window, is_open, read};
use support::{
    click, focused_key, has_key, info, press, primary, settle, settle_frames, type_text, wait,
};

const RANDOM: &str = "CDEMORND";
const DESIGN: &str = "CDEMODSN";
const ENGINEERING: &str = "CDEMOENG";

fn modifier_click(rt: &mut Runtime<State>, key: &str) {
    rt.physical_input(PhysicalInput::Modifiers(primary()));
    click(rt, key);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
}

/// Clicks `key`, a thing in the messages above what is on screen.
fn click_above(w: &mut Runtime<State>, key: &str) {
    while info(w, key).expect("a mounted row").rect[1] < 200.0 {
        w.wheel(400.0, 300.0, 100.0);
        settle_frames(w);
    }
    click(w, key);
}

fn front(rt: &Runtime<State>) -> Option<&str> {
    rt.focused_window_key()
}

#[test]
fn the_menu_and_a_modifier_click_open_a_window_once() {
    let mut rt = windows::launch();
    let main_shows = rt.state.view_state().selected.clone();
    let r = info(&rt, RANDOM).expect("the row").rect;
    rt.secondary_down(r[0] + 20.0, r[1] + 5.0);
    rt.secondary_up(r[0] + 20.0, r[1] + 5.0);
    settle(&mut rt);
    click(&mut rt, "row-menu-window");
    let key = windows::opened(&mut rt, RANDOM);
    assert_eq!(front(&rt), Some(key.as_str()));
    in_window(&mut rt, &key, |w| {
        let workspace = read(w, |s| s.view_state().workspace_name.clone());
        let title = format!("random (Channel) - {workspace} - Rusty Slack");
        assert_eq!(w.window_title(), Some(title.as_str()));
        assert_eq!(focused_key(w).as_deref(), Some("composer-input"));
        assert!(!has_key(w, "rail") && !has_key(w, "sidebar-pane"));
    });

    // Again: the same window comes forward, and the main one stays where it is.
    rt.window_focus(true);
    settle(&mut rt);
    modifier_click(&mut rt, RANDOM);
    settle(&mut rt);
    assert_eq!(rt.shared_window_keys(), [key.as_str()]);
    assert_eq!(front(&rt), Some(key.as_str()));
    rt.window_focus(true);
    settle(&mut rt);
    modifier_click(&mut rt, DESIGN);
    windows::opened(&mut rt, DESIGN);
    assert_eq!(rt.shared_window_keys().len(), 2);
    assert_eq!(rt.state.view_state().selected, main_shows);
}

/// The conversations told as read since the last call.
fn viewed(rt: &Runtime<State>, from: &mut usize) -> Vec<String> {
    let all = rt.state.sent_reads();
    let new = all[*from..].iter().filter_map(|c| match c {
        Command::ViewedLatest { channel } => Some(channel.clone()),
        _ => None,
    });
    let new = new.collect();
    *from = all.len();
    new
}

#[test]
fn only_the_window_in_front_reads() {
    let mut rt = windows::launch();
    let main_shows = rt.state.view_state().selected.clone().unwrap();
    let mut seen = 0;
    let key = windows::open(&mut rt, RANDOM);
    settle(&mut rt);
    viewed(&rt, &mut seen);
    rt.window_focus(true);
    settle(&mut rt);
    assert_eq!(viewed(&rt, &mut seen), [main_shows]);
    windows::to_front(&mut rt, &key);
    assert_eq!(viewed(&rt, &mut seen), [RANDOM]);
    // Another app comes to the front.
    in_window(&mut rt, &key, |w| {
        w.window_focus(false);
        settle_frames(w);
    });
    settle(&mut rt);
    assert_eq!(viewed(&rt, &mut seen), [""; 0]);
    assert!(rt.state.focus_sent().last().is_some_and(|(_, on)| !on));
}

#[test]
fn closing_it_keeps_what_was_typed_and_a_left_channel_closes_it() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| type_text(w, "not sent yet"));
    // On macOS Cmd+W is the system's: the Window menu presses the close button.
    if cfg!(target_os = "macos") {
        assert!(rt.request_close_window(&key));
    } else {
        in_window(&mut rt, &key, |w| press(w, Key::Command('w'), primary()));
    }
    settle(&mut rt);
    assert!(!is_open(&rt, &key) && !rt.window_closed());
    wait(&mut rt, "core let go", |s| s.view_state().extra.is_empty());

    let again = windows::open(&mut rt, RANDOM);
    assert_ne!(again, key);
    in_window(&mut rt, &again, |w| {
        assert_eq!(read(w, |s| s.composer_text().to_string()), "not sent yet");
    });
    rt.state.send(Command::Leave {
        channel: RANDOM.into(),
    });
    wait(&mut rt, "it to go", |s| s.view_state().extra.is_empty());
    assert!(!is_open(&rt, &again));
}

#[test]
fn what_leads_elsewhere_shows_in_the_main_window() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| {
        click_above(w, &slack_core::channel_link(ENGINEERING));
    });
    handed(&mut rt);
    assert_eq!(front(&rt), Some("main"));
    wait(&mut rt, "#engineering", |s| {
        s.view_state().selected.as_deref() == Some(ENGINEERING)
    });
    // Its own conversation stays, and a key for the whole app acts in the main window.
    in_window(&mut rt, &key, |w| {
        w.window_focus(true);
        let shown = read(w, |s| s.view_state().selected.clone());
        assert_eq!(shown.as_deref(), Some(RANDOM));
        let mods = Mods {
            shift: true,
            ..primary()
        };
        press(w, Key::Command('t'), mods);
    });
    handed(&mut rt);
    assert_eq!(front(&rt), Some("main"));
    wait(&mut rt, "Threads", |s| {
        (s.view_state().view.as_ref()).is_some_and(|v| v.kind == ViewKind::Threads)
    });

    // A notification about its conversation brings it forward.
    rt.update(|s, tx| {
        let team = s.view_state().team_id.clone();
        let of = |channel: &str| NoticeTarget::Conversation {
            channel: channel.into(),
            thread_ts: None,
        };
        assert!(!s.notice_in_window(&team, &of(DESIGN), tx));
        assert!(s.notice_in_window(&team, &of(RANDOM), tx));
    });
    settle(&mut rt);
    assert_eq!(front(&rt), Some(key.as_str()));
}

/// It opens in the window it was clicked in, page and all.
#[cfg(target_os = "macos")]
#[test]
fn a_pdf_shows_in_its_window() {
    slack_core::set_child_program(env!("CARGO_BIN_EXE_rusty-slack").into());
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, "DDEMO2");
    in_window(&mut rt, &key, |w| click_above(w, "file-open-FDEMOPDF1"));
    wait(&mut rt, "the first page", |s| {
        let pdf = s.view_state().pdf_view.as_ref();
        pdf.is_some_and(|p| !p.loading && p.picture.is_some())
    });
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        assert!(has_key(w, "viewer-pdf-page"));
    });
    assert!(!has_key(&rt, "viewer-pdf-page"));
}
