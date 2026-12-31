//! "Edit tabs": hiding and ordering the header tabs. Headless, on demo data. The layout's own
//! rules are tested in core.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::arrange::Side;
use slack_core::{ChannelTab, Command, HeaderTab, TabChange, WindowCommand, thread_window_key};
use std::time::{Duration, Instant};
use support::windows::{self, in_window};
use support::{click, focused_key, has_key, info, press, settle, settle_frames, wait};

const GENERAL: &str = "CDEMOGEN";
const FILES: &str = "header-tab-files";
const PINS: &str = "header-pins";

fn open_general(rt: &mut Runtime<State>) {
    rt.click(GENERAL);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(GENERAL)
    });
    settle(rt);
}

fn general() -> Runtime<State> {
    let mut rt = support::demo_runtime_keys();
    open_general(&mut rt);
    rt
}

fn open_dialog(rt: &mut Runtime<State>) {
    click(rt, "header-tab-add");
    settle(rt);
    click(rt, "header-edit-tabs");
    settle(rt);
    assert!(has_key(rt, "tabs-dialog"));
}

fn shown(s: &State, tab: HeaderTab) -> bool {
    let rows = s.view_state().tabs.rows();
    rows.iter().any(|r| r.tab == tab && r.shown)
}

/// Presses the eye of `tab` in the open dialog and waits for core.
fn toggle(rt: &mut Runtime<State>, tab: HeaderTab) {
    let was = shown(&rt.state, tab);
    click(rt, &format!("tabs-eye-{}", tab.id()));
    wait(rt, "the eye", |s| shown(s, tab) != was);
    settle(rt);
}

fn hide_from_elsewhere(rt: &mut Runtime<State>, tab: HeaderTab) {
    rt.state.send(Command::ChangeTabs {
        conversation: GENERAL.into(),
        change: TabChange::Show(tab, false),
    });
    wait(rt, "the layout", |s| !shown(s, tab));
    settle(rt);
}

fn left(rt: &Runtime<State>, key: &str) -> f32 {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect[0]
}

#[test]
fn the_dialog_hides_and_shows_tabs() {
    let mut rt = general();
    open_dialog(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("tabs-eye-files"));
    assert!(info(&rt, "tabs-eye-messages").unwrap().disabled);
    toggle(&mut rt, HeaderTab::Pins);
    assert!(!has_key(&rt, PINS) && has_key(&rt, FILES));
    toggle(&mut rt, HeaderTab::Files);
    assert!(!has_key(&rt, FILES) && has_key(&rt, "header-tab-messages"));
    // Hidden tabs are not in the header menu either.
    click(&mut rt, "tabs-done");
    settle(&mut rt);
    assert!(!has_key(&rt, "tabs-dialog"));
    click(&mut rt, "header-kebab");
    settle(&mut rt);
    assert!(!has_key(&rt, "header-menu-files") && !has_key(&rt, "header-menu-pins"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    open_dialog(&mut rt);
    toggle(&mut rt, HeaderTab::Pins);
    assert!(has_key(&rt, PINS));
}

/// The button at the end of its way goes disabled, so the focus moves to the other one.
#[test]
fn a_tab_moves_by_its_buttons_from_the_keyboard() {
    let mut rt = general();
    // The poll gives the focus once the new order is in.
    rt.poll = Some(ui::poll);
    assert!(left(&rt, FILES) < left(&rt, PINS));
    open_dialog(&mut rt);
    rt.update(|_, tx| tx.focus("tabs-down-files", true));
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the new order", |s| {
        let rows = s.view_state().tabs.rows();
        rows[1].tab == HeaderTab::Pins
    });
    settle(&mut rt);
    assert!(left(&rt, PINS) < left(&rt, FILES));
    assert_eq!(focused_key(&rt).as_deref(), Some("tabs-up-files"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "tabs-dialog"));
    assert!(left(&rt, PINS) < left(&rt, FILES));
}

#[test]
fn hiding_the_tab_that_shows_goes_back_to_the_messages() {
    let mut rt = general();
    click(&mut rt, FILES);
    wait(&mut rt, "the files", |s| {
        s.view_state().channel_tab == ChannelTab::Files
    });
    settle(&mut rt);
    open_dialog(&mut rt);
    toggle(&mut rt, HeaderTab::Files);
    assert_eq!(rt.state.view_state().channel_tab, ChannelTab::Messages);
    assert!(!has_key(&rt, FILES) && has_key(&rt, "message-list"));
}

#[test]
fn files_opened_while_hidden_has_its_tab_as_long_as_it_shows() {
    let mut rt = general();
    hide_from_elsewhere(&mut rt, HeaderTab::Files);
    assert!(!has_key(&rt, FILES));
    rt.state.send(Command::SetChannelTab(ChannelTab::Files));
    wait(&mut rt, "the files", |s| {
        s.view_state().channel_tab == ChannelTab::Files
    });
    settle(&mut rt);
    assert!(has_key(&rt, FILES));
    click(&mut rt, "header-tab-messages");
    wait(&mut rt, "the messages", |s| {
        s.view_state().channel_tab == ChannelTab::Messages
    });
    settle(&mut rt);
    assert!(!has_key(&rt, FILES));
}

#[test]
fn a_pins_list_left_open_hangs_from_the_header_menu() {
    let mut rt = general();
    click(&mut rt, PINS);
    wait(&mut rt, "the pinned list", |s| {
        s.view_state().pins.is_some()
    });
    settle(&mut rt);
    let from_tab = left(&rt, "pins-popover");
    rt.state.send(Command::ChangeTabs {
        conversation: GENERAL.into(),
        change: TabChange::Show(HeaderTab::Pins, false),
    });
    wait(&mut rt, "the layout", |s| !shown(s, HeaderTab::Pins));
    settle(&mut rt);
    assert!(!has_key(&rt, PINS));
    assert!(left(&rt, "pins-popover") > from_tab + 100.0);
}

/// A narrow row keeps the chosen order: what does not fit is in the header menu, with "Edit
/// tabs".
#[test]
fn a_narrow_rows_menu_keeps_the_order_and_has_edit_tabs() {
    let mut rt = general();
    rt.state.send(Command::ChangeTabs {
        conversation: GENERAL.into(),
        change: TabChange::Move(HeaderTab::Pins, HeaderTab::Files, Side::Before),
    });
    wait(&mut rt, "the order", |s| {
        s.view_state().tabs.rows()[1].tab == HeaderTab::Pins
    });
    // A low window has no tabs row: everything is in the menu.
    rt.set_viewport((1200.0, 470.0), 1.0);
    settle(&mut rt);
    assert!(!has_key(&rt, PINS));
    click(&mut rt, "header-kebab");
    settle(&mut rt);
    let top = |k: &str| info(&rt, k).unwrap_or_else(|| panic!("no {k}")).rect[1];
    assert!(top("header-menu-pins") < top("header-menu-files"));
    click(&mut rt, "header-edit-tabs");
    settle(&mut rt);
    assert!(has_key(&rt, "tabs-dialog"));
}

#[test]
fn a_reopened_conversation_and_its_window_keep_the_layout() {
    let mut rt = windows::launch();
    open_general(&mut rt);
    let key = windows::open(&mut rt, GENERAL);
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        open_dialog(w);
        click(w, "tabs-eye-pins");
        settle_frames(w);
    });
    // The main window follows.
    wait(&mut rt, "the layout", |s| !shown(s, HeaderTab::Pins));
    settle(&mut rt);
    assert!(!has_key(&rt, PINS) && !has_key(&rt, "tabs-dialog"));
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        assert!(!has_key(w, PINS));
        click(w, "tabs-done");
        settle_frames(w);
        assert!(!has_key(w, "tabs-dialog"));
    });
    // Away and back.
    rt.click("CDEMOENG");
    wait(&mut rt, "another channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    settle(&mut rt);
    assert!(has_key(&rt, PINS));
    open_general(&mut rt);
    assert!(!has_key(&rt, PINS));
}

#[test]
fn the_dialog_closes_with_its_conversation() {
    let mut rt = general();
    open_dialog(&mut rt);
    rt.state.send(Command::OpenChannel("CDEMOENG".into()));
    wait(&mut rt, "another channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "tabs-dialog"));
}

#[test]
fn a_thread_window_gets_no_tabs_row() {
    let mut rt = windows::launch();
    open_general(&mut rt);
    let messages = &rt.state.view_state().messages;
    let parent = messages.iter().rev().find(|m| m.reply_count > 0);
    let root = parent.expect("a thread").ts.clone();
    let of = thread_window_key(GENERAL, &root);
    rt.state
        .send(Command::Window(WindowCommand::Open(of.clone())));
    wait(&mut rt, "its window", |s| {
        let extra = s.view_state().extra.get(&of);
        extra.is_some_and(|c| c.thread.is_some())
    });
    let key = rt.state.window_of(&of).expect("its state");
    rt.update(|s, tx| s.wake_refresh(tx, false));
    rt.drain_headless_handle_updates();
    windows::to_front(&mut rt, &key);
    hide_from_elsewhere(&mut rt, HeaderTab::Pins);
    in_window(&mut rt, &key, |w| {
        settle_frames(w);
        for k in ["header-tablist", "header-tab-add", "header-tab-messages"] {
            assert!(!has_key(w, k), "{k}");
        }
    });
}

#[test]
fn a_focused_tab_hidden_from_elsewhere_hands_the_focus_to_the_message_box() {
    let mut rt = general();
    rt.poll = Some(ui::poll);
    for (tab, key) in [(HeaderTab::Pins, PINS), (HeaderTab::Files, FILES)] {
        rt.update(move |_, tx| tx.focus(key, true));
        settle(&mut rt);
        assert_eq!(focused_key(&rt).as_deref(), Some(key));
        rt.state.send(Command::ChangeTabs {
            conversation: GENERAL.into(),
            change: TabChange::Show(tab, false),
        });
        // Core's views as the host takes them.
        let deadline = Instant::now() + Duration::from_secs(20);
        while shown(&rt.state, tab) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the layout"
            );
            std::thread::sleep(Duration::from_millis(5));
            rt.update(|s, tx| s.wake_refresh(tx, false));
        }
        settle(&mut rt);
        assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"), "{key}");
    }
}
