//! A conversation in a native window of its own: opening, focus, closing, and what it hands to
//! the main one.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, NoticeTarget, ViewKind};
use support::windows::{self, click_above, handed, in_window, is_open, modifier_click, read};
use support::{
    click, focused_key, has_key, has_text, info, press, primary, settle, settle_frames, type_text,
    wait, wait_sent,
};

const RANDOM: &str = "CDEMORND";
const DESIGN: &str = "CDEMODSN";
const ENGINEERING: &str = "CDEMOENG";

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

#[test]
fn a_delete_is_asked_about_in_its_window() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| {
        type_text(w, "to delete");
        press(w, Key::Enter, Mods::NONE);
    });
    let ts = wait_sent(&mut rt, "to delete", |s| {
        &s.view_state().extra[RANDOM].messages
    });
    in_window(&mut rt, &key, |w| {
        settle(w);
        let r = info(w, &ts).expect("its row").rect;
        w.pointer_move(r[0] + 30.0, r[1] + r[3] / 2.0);
        settle(w);
        click(w, &format!("more-{ts}"));
        click(w, "menu-delete");
        assert!(has_key(w, "delete-confirm"));
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "delete-confirm"));
}

#[test]
fn a_toast_shows_only_where_it_was_caused() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    let text = "Done here";
    rt.state.send(Command::ShowToast { text: text.into() });
    wait(&mut rt, "the toast", |s| s.view_state().toast.is_some());
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        assert!(has_text(w, text));
    });
    assert!(!has_text(&rt, text));
}

/// The conversation `/msg` opens is the main window's, which comes forward or opens again.
#[test]
fn msg_from_a_window_shows_the_main_one() {
    for closed in [false, true] {
        let mut rt = windows::launch();
        let key = windows::open(&mut rt, RANDOM);
        if closed {
            windows::close_main(&mut rt);
        }
        in_window(&mut rt, &key, |w| {
            type_text(w, "/msg #engineering on my way");
            press(w, Key::Escape, Mods::NONE);
            press(w, Key::Enter, Mods::NONE);
        });
        wait(&mut rt, "#engineering", |s| {
            s.view_state().selected.as_deref() == Some(ENGINEERING)
        });
        handed(&mut rt);
        assert!(!rt.state.is_window_closed());
        if !closed {
            assert_eq!(front(&rt), Some("main"));
        }
    }
}

/// The DMs tab opens its conversations in a window as the sidebar does.
#[test]
fn the_dms_tab_opens_a_window_too() {
    let mut rt = windows::launch();
    rt.state.send(Command::OpenView(ViewKind::Dms));
    let row = |id: &str| format!("dm-row-{id}");
    wait(&mut rt, "the DMs", |s| {
        s.view_state()
            .side
            .as_ref()
            .is_some_and(|d| !d.dms().is_empty())
    });
    settle(&mut rt);
    let ids: Vec<String> = (rt.state.view_state().side.as_ref().unwrap().dms().iter())
        .map(|d| d.id.clone())
        .collect();
    modifier_click(&mut rt, &row(&ids[0]));
    windows::opened(&mut rt, &ids[0]);
    rt.window_focus(true);
    settle(&mut rt);
    let r = info(&rt, &row(&ids[1])).expect("the row").rect;
    rt.secondary_down(r[0] + 20.0, r[1] + 5.0);
    rt.secondary_up(r[0] + 20.0, r[1] + 5.0);
    settle(&mut rt);
    click(&mut rt, "row-menu-window");
    windows::opened(&mut rt, &ids[1]);
}

/// Preferences make way for what a window hands over: nothing opens over a dialog.
#[test]
fn what_it_hands_over_closes_preferences() {
    let mut rt = windows::launch();
    press(&mut rt, Key::Command(','), primary());
    settle(&mut rt);
    assert!(has_key(&rt, "prefs"));
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| click(w, "header-name"));
    handed(&mut rt);
    wait(&mut rt, "the details", |s| s.view_state().details.is_some());
    settle(&mut rt);
    assert!(!has_key(&rt, "prefs"));
}

/// Also when the main window shows another workspace than it.
#[test]
fn a_message_taken_back_is_said_in_its_window() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, RANDOM);
    let team = rt.state.view_state().team_id.clone();
    let mut v = rt.state.view_state().clone();
    v.taken_back = 1;
    wait(&mut rt, "both workspaces", |s| {
        s.workspace_teams().0.len() == 2
    });
    rt.state.notification_clicked_in("TDEMO2", "CNWLGEN", None);
    windows::to_front(&mut rt, &key);
    in_window(&mut rt, &key, |w| _ = w.take_announcements());
    rt.state.publish_view_in(&team, std::sync::Arc::new(v));
    rt.update(|s, tx| s.take_news(tx));
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        let said = w.take_announcements().into_iter();
        assert_eq!(said.filter(|a| a.0 == "Message taken back").count(), 1);
    });
}
