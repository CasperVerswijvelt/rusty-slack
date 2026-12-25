//! The search menu's focus and state: where the focus goes when it closes, what a closed menu
//! forgets, and the cases the Jump window's tests held (modals, sign-in, session expiry).
//! Headless, on demo data.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::theme::MIN_WINDOW;
use rusty_slack::ui::{self, State};
use slack_core::{Command, Status, ViewKind};
use std::sync::Arc;
use support::{
    click_title_bar, count, demo_runtime_keys, demo_state, focused_key, has_key, launch, press,
    settle, type_text, wait,
};

const FRAME: f64 = 1.0 / 60.0;
const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

fn cmd_k(rt: &mut Runtime<State>) {
    press(rt, Key::Command('k'), Mods::CMD);
}

fn esc(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

/// What Space would act on: the focused element is a button.
fn focus_on_a_button(rt: &Runtime<State>) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.focused && e.role == "button")
}

fn open_thread(rt: &mut Runtime<State>) {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    settle(rt);
    assert_eq!(focused_key(rt).as_deref(), Some("thread-composer-input"));
}

fn close_thread_in_view(rt: &mut Runtime<State>) {
    rt.state.edit_view(|v| v.thread = None);
    rt.invalidate();
    settle(rt);
}

fn searched(rt: &Runtime<State>, f: impl Fn(&str) -> bool) -> usize {
    count(
        rt,
        |c| matches!(c, Command::Search { query, .. } if f(query)),
    )
}

/// The runtime on a view pane (`Cmd+Shift+A` Unreads, `Cmd+Shift+T` Threads).
fn over_view(key: char) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command(key), CMD_SHIFT);
    wait(&mut rt, "the view", |s| s.view_state().view.is_some());
    rt
}

#[test]
fn esc_returns_to_the_thread_composer_it_came_from() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    cmd_k(&mut rt);
    esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
}

#[test]
fn a_click_on_the_bar_remembers_the_pane_too() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    rt.click("search-box");
    rt.frame(FRAME);
    assert!(has_key(&rt, "search-menu"));
    esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
}

#[test]
fn a_gone_thread_falls_back_to_the_channel_composer() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    cmd_k(&mut rt);
    esc(&mut rt);
    close_thread_in_view(&mut rt);
    // The channel's draft, then the bar: nothing stale sends the focus to the closed thread.
    type_text(&mut rt, "half a draft");
    rt.click("search-box");
    rt.frame(FRAME);
    esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    assert!(!focus_on_a_button(&rt));
    // Cmd+K from the thread, the thread closes under the open menu, Esc.
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    cmd_k(&mut rt);
    close_thread_in_view(&mut rt);
    esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    assert!(!focus_on_a_button(&rt));
}

#[test]
fn closing_over_a_view_leaves_no_button_focused_and_esc_closes_at_once() {
    for key in ['a', 't'] {
        for close in [Key::Escape, Key::Command('k')] {
            let mut rt = over_view(key);
            cmd_k(&mut rt);
            assert!(has_key(&rt, "search-menu"), "{key}");
            assert_eq!(focused_key(&rt).as_deref(), Some("search-field"), "{key}");
            let mods = if close == Key::Escape {
                Mods::NONE
            } else {
                Mods::CMD
            };
            press(&mut rt, close.clone(), mods);
            settle(&mut rt);
            assert!(!has_key(&rt, "search-menu"), "{key} {close:?}: first press");
            assert!(!focus_on_a_button(&rt), "{key} {close:?}");
        }
    }
}

#[test]
fn a_menu_opened_over_results_closes_with_the_first_esc() {
    let mut rt = demo_runtime_keys();
    rt.click("search-box");
    type_text(&mut rt, "launch");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "results", |s| s.view_state().search.is_some());
    cmd_k(&mut rt);
    assert!(has_key(&rt, "search-menu"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
    assert!(!focus_on_a_button(&rt));
}

#[test]
fn running_a_row_over_a_view_leaves_no_button_focused() {
    let mut rt = over_view('a');
    cmd_k(&mut rt);
    type_text(&mut rt, "engi");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    assert!(!has_key(&rt, "search-menu"));
    assert!(!focus_on_a_button(&rt));
}

#[test]
fn a_view_opening_blurs_the_input() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "gr");
    press(&mut rt, Key::Command('a'), CMD_SHIFT);
    wait(&mut rt, "unreads", |s| {
        s.view_state()
            .view
            .as_ref()
            .is_some_and(|d| d.kind == ViewKind::Unreads)
    });
    assert!(!has_key(&rt, "search-menu"));
    assert!(!focus_on_a_button(&rt));
    assert_ne!(focused_key(&rt).as_deref(), Some("search-field"));
}

#[test]
fn losing_the_focus_another_way_resets_the_menu() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "engi");
    rt.click("composer-input");
    rt.frame(FRAME);
    settle(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
    assert_eq!(rt.state.search_text(), "");
    // The next click on the bar is a plain one: Enter searches, it does not jump.
    rt.click("search-box");
    rt.frame(FRAME);
    type_text(&mut rt, "engi");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(searched(&rt, |q| q == "engi"), 1);
}

#[test]
fn preferences_close_the_menu_behind_them() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "gr");
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    assert!(has_key(&rt, "prefs"));
    assert!(!has_key(&rt, "search-menu"), "no menu behind Preferences");
    assert_eq!(rt.state.search_text(), "");
    assert!(!rt.state.search_focused());
}

#[test]
fn switching_workspace_and_back_does_not_reopen_the_menu() {
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = launch(state, true);
    cmd_k(&mut rt);
    type_text(&mut rt, "engi");
    press(&mut rt, Key::Command('2'), Mods::CMD);
    // Rune's focus left the input: the first workspace's menu is over.
    settle(&mut rt);
    press(&mut rt, Key::Command('1'), Mods::CMD);
    settle(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
    assert_eq!(rt.state.search_text(), "");
}

#[test]
fn signing_out_and_in_again_does_not_bring_the_menu_back() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "engi");
    let ready = Arc::new(rt.state.view_state().clone());
    let mut out = rt.state.view_state().clone();
    out.status = Status::SignedOut { by_user: false };
    rt.state.publish_view(Arc::new(out));
    assert!(!rt.state.search_focused(), "closed when sign-in takes over");
    rt.invalidate();
    settle(&mut rt);
    rt.state.publish_view(ready);
    rt.invalidate();
    settle(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
    assert_eq!(rt.state.search_text(), "");
}

#[test]
fn cmd_k_works_with_nothing_focused() {
    let mut rt = demo_runtime_keys();
    click_title_bar(&mut rt);
    rt.frame(FRAME);
    assert_eq!(focused_key(&rt), None, "nothing has focus");
    cmd_k(&mut rt);
    assert!(has_key(&rt, "search-menu"));
    esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    click_title_bar(&mut rt);
    press(&mut rt, Key::Command('='), Mods::CMD);
    assert_eq!(rt.state.zoom_percent(), 110);
}

#[test]
fn jumping_to_the_open_conversation_refocuses_its_composer() {
    let mut rt = demo_runtime_keys();
    let open = rt.state.view_state().selected.clone().expect("open");
    cmd_k(&mut rt);
    let row = format!("sm-conv-{open}");
    assert!(has_key(&rt, &row), "the open conversation is listed");
    rt.click(&row);
    settle(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn cmd_k_is_ignored_while_the_delete_confirm_is_open() {
    let mut rt = demo_runtime_keys();
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().expect("a message"));
        m.is_own = true;
        ts = m.ts.clone();
    });
    rt.invalidate();
    rt.frame(FRAME);
    rt.frame(FRAME);
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(ts.as_str()))
        .expect("row")
        .rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(FRAME);
    rt.click(&format!("more-{ts}"));
    rt.click("menu-delete");
    rt.frame(FRAME);
    assert!(has_key(&rt, "delete-confirm"), "the confirm is open");
    cmd_k(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
    assert!(has_key(&rt, "delete-confirm"));
}

#[test]
fn cmd_k_is_ignored_on_sign_in() {
    let state = State::new(None, None, chrono_tz::Tz::UTC);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(FRAME);
    cmd_k(&mut rt);
    assert!(!rt.state.search_focused(), "no menu on sign-in");
    assert!(!has_key(&rt, "search-menu"));
}

#[test]
fn text_with_a_filter_searches_on_enter_after_cmd_k() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "in:#general eng");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(searched(&rt, |q| q == "in:#general eng"), 1);
}

#[test]
fn a_scoped_search_leaves_the_full_query_for_the_next_click() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "launch");
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Up, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    let full = rt.state.search_text().to_string();
    assert!(
        full.starts_with("in:") && full.ends_with("launch"),
        "{full}"
    );
    wait(&mut rt, "results", |s| s.view_state().search.is_some());
    rt.click("search-box");
    rt.frame(FRAME);
    assert_eq!(rt.state.search_text(), full);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(searched(&rt, |q| q == full), 2);
}

fn opened(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::OpenChannel(_)))
}

/// The results page for "launch", the bar showing it.
fn results_page(rt: &mut Runtime<State>) {
    rt.click("search-box");
    rt.frame(FRAME);
    type_text(rt, "launch");
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "results", |s| s.view_state().search.is_some());
    settle(rt);
    assert_eq!(rt.state.search_text(), "launch");
}

#[test]
fn leaving_the_app_and_coming_back_keeps_the_menu() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "engi");
    rt.window_focus(false);
    settle(&mut rt);
    rt.window_focus(true);
    settle(&mut rt);
    assert!(has_key(&rt, "search-menu"));
    assert_eq!(rt.state.search_text(), "engi");
    // After Cmd+K, Enter still jumps.
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(opened(&rt), 1);
    assert_eq!(searched(&rt, |_| true), 0);
}

#[test]
fn a_menu_opened_by_a_click_is_reset_when_left() {
    let mut rt = demo_runtime_keys();
    rt.click("search-box");
    rt.frame(FRAME);
    type_text(&mut rt, "engi");
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    rt.click("composer-input");
    settle(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
    assert_eq!(rt.state.search_text(), "");
    rt.click("search-box");
    rt.frame(FRAME);
    type_text(&mut rt, "engi");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(opened(&rt), 0, "no stale selection jumps");
    assert_eq!(searched(&rt, |q| q == "engi"), 1);
    // Opened on the input itself, then left: the same.
    let mut rt = demo_runtime_keys();
    rt.click("search-field");
    rt.frame(FRAME);
    type_text(&mut rt, "engi");
    rt.click("composer-input");
    settle(&mut rt);
    assert_eq!(rt.state.search_text(), "");
}

#[test]
fn switching_workspace_closes_the_menu_and_leaves_it_closed() {
    for key in ['a', 't'] {
        let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
        let mut rt = launch(state, true);
        press(&mut rt, Key::Command('2'), Mods::CMD);
        settle(&mut rt);
        press(&mut rt, Key::Command(key), CMD_SHIFT);
        wait(&mut rt, "the view", |s| s.view_state().view.is_some());
        press(&mut rt, Key::Command('1'), Mods::CMD);
        settle(&mut rt);
        cmd_k(&mut rt);
        type_text(&mut rt, "engi");
        press(&mut rt, Key::Command('2'), Mods::CMD);
        settle(&mut rt);
        assert!(
            !has_key(&rt, "search-menu"),
            "{key}: no empty menu in workspace 2"
        );
        assert!(!rt.state.search_focused(), "{key}");
        assert_ne!(focused_key(&rt).as_deref(), Some("search-field"), "{key}");
    }
}

#[test]
fn a_closed_menu_leaves_the_query_of_the_open_results() {
    // Preferences over the results: Esc closes them, the bar still has the query.
    let mut rt = demo_runtime_keys();
    results_page(&mut rt);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    esc(&mut rt);
    assert_eq!(rt.state.search_text(), "launch");
    // The menu over the results, typed in and closed.
    cmd_k(&mut rt);
    type_text(&mut rt, "engi");
    esc(&mut rt);
    assert_eq!(rt.state.search_text(), "launch");
    // Another workspace and back.
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = launch(state, true);
    results_page(&mut rt);
    press(&mut rt, Key::Command('2'), Mods::CMD);
    settle(&mut rt);
    press(&mut rt, Key::Command('1'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.search_text(), "launch");
}

#[test]
fn an_empty_field_has_no_clear_button() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    assert!(!has_key(&rt, "sm-clear"));
    type_text(&mut rt, "e");
    assert!(has_key(&rt, "sm-clear"));
}

#[test]
fn a_session_that_expires_under_the_menu_and_recovers_gives_the_composer_the_focus() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "engi");
    let ready = Arc::new(rt.state.view_state().clone());
    let mut out = rt.state.view_state().clone();
    out.status = Status::SignedOut { by_user: false };
    rt.state.publish_view(Arc::new(out));
    rt.invalidate();
    settle(&mut rt);
    rt.state.publish_view(ready);
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn cmd_k_scrolls_a_start_selection_below_the_fold_into_view() {
    let dir = std::env::temp_dir().join(format!("rs-menu-zoom-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut state = demo_state();
    state.set_settings_dir(dir);
    let mut rt = Runtime::new(state, ui::view, MIN_WINDOW, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(FRAME);
    for (i, q) in [
        "launch plan",
        "from:@Greta deploy",
        "in:#general release notes",
    ]
    .iter()
    .enumerate()
    {
        press(&mut rt, Key::Command('g'), Mods::CMD);
        type_text(&mut rt, q);
        press(&mut rt, Key::Enter, Mods::NONE);
        wait(&mut rt, "kept", |s| s.view_state().searches.len() > i);
    }
    esc(&mut rt);
    for _ in 0..12 {
        if rt.state.zoom_percent() >= 200 {
            break;
        }
        press(&mut rt, Key::Command('='), Mods::CMD);
    }
    assert_eq!(rt.state.zoom_percent(), 200);
    cmd_k(&mut rt);
    for _ in 0..3 {
        rt.frame(FRAME);
    }
    let rows = rt.elements();
    let first = rows
        .iter()
        .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("sm-conv-")))
        .expect("a conversation row")
        .rect;
    let view = rows
        .iter()
        .filter(|e| e.clips && e.scroll_axes[1] && !e.exiting && e.rect[3] > 1.0)
        // The whole row's width: the rail scrolls too, under the menu's left edge.
        .filter(|e| first[0] >= e.rect[0] && first[0] + first[2] <= e.rect[0] + e.rect[2])
        .min_by(|a, b| a.rect[3].total_cmp(&b.rect[3]))
        .expect("the list's viewport")
        .rect;
    assert!(
        first[1] >= view[1] - 0.5 && first[1] + first[3] <= view[1] + view[3] + 0.5,
        "row {first:?} in viewport {view:?}"
    );
}

#[test]
fn a_shortcut_on_the_open_menu_still_resets_it_when_left() {
    for key in ['g', 'f'] {
        let mut rt = demo_runtime_keys();
        cmd_k(&mut rt);
        press(&mut rt, Key::Command(key), Mods::CMD);
        settle(&mut rt);
        type_text(&mut rt, "engi");
        press(&mut rt, Key::Down, Mods::NONE);
        press(&mut rt, Key::Down, Mods::NONE);
        rt.click("composer-input");
        settle(&mut rt);
        assert!(!has_key(&rt, "search-menu"), "{key}");
        assert_eq!(rt.state.search_text(), "", "{key}");
        rt.click("search-box");
        rt.frame(FRAME);
        type_text(&mut rt, "engi");
        press(&mut rt, Key::Enter, Mods::NONE);
        assert_eq!(opened(&rt), 0, "{key}: no stale selection jumps");
        assert_eq!(searched(&rt, |q| q == "engi"), 1, "{key}");
    }
    // Over an open results page its query comes back.
    let mut rt = demo_runtime_keys();
    results_page(&mut rt);
    cmd_k(&mut rt);
    press(&mut rt, Key::Command('f'), Mods::CMD);
    settle(&mut rt);
    click_title_bar(&mut rt);
    settle(&mut rt);
    assert!(!has_key(&rt, "search-menu"));
    assert_eq!(rt.state.search_text(), "launch");
}

#[test]
fn a_name_typed_in_full_searches_on_the_first_enter() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "from:@ada");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(searched(&rt, |q| q == "from:@ada"), 1);
    // A row chosen with the arrows is taken instead: the completion.
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    type_text(&mut rt, "from:@ada");
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(searched(&rt, |_| true), 0);
    assert_eq!(rt.state.search_text(), "from:@ada ");
}

#[test]
fn a_workspace_that_goes_under_the_menu_takes_the_focus_with_it() {
    // The one taking over shows its conversation, or a view with no composer to take the focus.
    for view in [false, true] {
        let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
        let mut rt = launch(state, true);
        if view {
            press(&mut rt, Key::Command('2'), Mods::CMD);
            settle(&mut rt);
            press(&mut rt, Key::Command('a'), CMD_SHIFT);
            wait(&mut rt, "the view", |s| s.view_state().view.is_some());
            press(&mut rt, Key::Command('1'), Mods::CMD);
            settle(&mut rt);
        }
        rt.click("workspace-tile-TDEMO");
        settle(&mut rt);
        rt.click("workspace-menu-signout");
        settle(&mut rt);
        rt.click("sign-out-confirm-signout");
        settle(&mut rt);
        cmd_k(&mut rt);
        type_text(&mut rt, "engi");
        assert!(has_key(&rt, "search-menu"), "{view}");
        wait(&mut rt, "the first workspace gone", |s| {
            s.workspace_teams().0 == ["TDEMO2"]
        });
        assert_no_menu(&rt);
    }
}

#[test]
fn a_notification_for_another_workspace_closes_the_menu() {
    // One opening another conversation there, one for the conversation open there, and one over
    // a view there, where no composer takes the focus.
    for (same, view) in [(false, false), (true, false), (true, true), (false, true)] {
        let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
        let mut rt = launch(state, true);
        press(&mut rt, Key::Command('2'), Mods::CMD);
        wait(&mut rt, "its channel", |s| {
            s.view_state().selected.is_some()
        });
        let open = rt.state.view_state().selected.clone().expect("open");
        if view {
            press(&mut rt, Key::Command('a'), CMD_SHIFT);
            wait(&mut rt, "the view", |s| s.view_state().view.is_some());
        }
        press(&mut rt, Key::Command('1'), Mods::CMD);
        settle(&mut rt);
        let channel = if same { open } else { "CNWLGEN".into() };
        cmd_k(&mut rt);
        type_text(&mut rt, "engi");
        rt.state.notification_clicked_in("TDEMO2", &channel, None);
        // The app draws before the core publishes.
        rt.invalidate();
        rt.frame(FRAME);
        assert_no_menu(&rt);
        wait(&mut rt, "the channel", |s| {
            s.view_state().selected.as_deref() == Some(channel.as_str())
        });
        assert_no_menu(&rt);
        // With a view there no composer showed at the switch.
        if !view {
            assert_eq!(
                focused_key(&rt).as_deref(),
                Some("composer-input"),
                "{same}"
            );
        }
    }
}

fn assert_no_menu(rt: &Runtime<State>) {
    assert!(!has_key(rt, "search-menu"));
    assert!(!rt.state.search_focused());
    assert_ne!(focused_key(rt).as_deref(), Some("search-field"));
    assert_eq!(rt.state.search_text(), "");
}

#[test]
fn picking_the_open_conversation_over_results_clears_the_bar() {
    let mut rt = demo_runtime_keys();
    let open = rt.state.view_state().selected.clone().expect("open");
    results_page(&mut rt);
    cmd_k(&mut rt);
    rt.click(&format!("sm-conv-{open}"));
    wait(&mut rt, "back", |s| s.view_state().search.is_none());
    assert!(!has_key(&rt, "search-menu"));
    assert_eq!(rt.state.search_text(), "");
}

#[test]
fn the_workspace_menu_key_takes_over_from_the_search_menu() {
    let mut rt = demo_runtime_keys();
    cmd_k(&mut rt);
    press(&mut rt, Key::Command('s'), CMD_SHIFT);
    settle(&mut rt);
    assert!(has_key(&rt, "workspace-menu"));
    assert!(!has_key(&rt, "search-menu"), "two overlays");
    esc(&mut rt);
    assert!(!has_key(&rt, "workspace-menu"));
    assert!(!has_key(&rt, "search-menu"));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    type_text(&mut rt, "hi");
    assert_eq!(rt.state.composer_text(), "hi");
}
