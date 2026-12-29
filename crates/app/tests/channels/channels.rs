//! The channel browser, join, leave and create channel (phase 5 T12a). Headless, on the main
//! demo: it has five public channels to join, and `#general` that cannot be left.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{BrowseKind, ChannelKind, Command};
use support::{
    count, demo_runtime_keys, focused_key, has_key, info, press, settle, type_text, wait,
    wait_state,
};

const BOOK_CLUB: &str = "CDEMOBOOK";
const ANNOUNCEMENTS: &str = "CDEMOANN";
const GENERAL: &str = "CDEMOGEN";
const SHIFT_CMD: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt
}

fn open_browser(rt: &mut Runtime<State>) {
    press(rt, Key::Command('l'), SHIFT_CMD);
    wait(rt, "the browser rows", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| !b.loading && !b.rows.is_empty())
    });
}

fn centre(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = centre(rt, key);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

#[test]
fn cmd_shift_l_opens_browser() {
    let mut rt = ready();
    assert!(!has_key(&rt, "channel-browser"));
    press(&mut rt, Key::Command('l'), SHIFT_CMD);
    assert!(has_key(&rt, "channel-browser"));
    assert_eq!(focused_key(&rt).as_deref(), Some("browser-input"));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::BrowseChannels { query: "".into() }]
    );
    wait(&mut rt, "rows", |s| {
        s.view_state().browser.as_ref().is_some_and(|b| !b.loading)
    });
    assert!(has_key(&rt, &format!("browse-{BOOK_CLUB}")));
    // A joined channel shows too, with its Leave.
    assert!(has_key(&rt, &format!("browse-{GENERAL}")));
}

#[test]
fn browser_query_sends_browse() {
    let mut rt = ready();
    open_browser(&mut rt);
    type_text(&mut rt, "book");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::BrowseChannels {
            query: "book".into()
        })
    );
    wait(&mut rt, "the match", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.rows.len() == 1)
    });
    assert!(has_key(&rt, &format!("browse-{BOOK_CLUB}")));
    assert!(!has_key(&rt, "browse-CDEMOMUS"));
}

/// The book club is one to join: asks the browser for it alone.
fn only_book_club(rt: &mut Runtime<State>) {
    open_browser(rt);
    type_text(rt, "book");
    wait(rt, "the match", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.rows.len() == 1)
    });
}

fn joins(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::Join { .. }))
}

fn previews(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::OpenLinked { .. }))
}

/// The preview of the book club: the Join bar for the box, no sidebar row, no join.
fn assert_previewed(rt: &mut Runtime<State>) {
    wait(rt, "the preview", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(BOOK_CLUB) && !v.messages.is_empty() && v.browser.is_none()
    });
    settle(rt);
    assert!(!has_key(rt, "channel-browser"));
    assert!(has_key(rt, "join-bar"));
    assert!(!has_key(rt, "composer-input"));
    let rows = rt.state.view_state().sections.iter().flat_map(|x| &x.rows);
    assert!(!rows.into_iter().any(|r| r.id == BOOK_CLUB));
    assert_eq!((joins(rt), previews(rt)), (0, 1));
    // The box that had the focus is gone: typing reaches nothing.
    let drafts = rt.state.sent_drafts().len();
    type_text(rt, "hello");
    press(rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.sent_drafts().len(), drafts);
    assert_eq!(count(rt, |c| matches!(c, Command::Send { .. })), 0);
}

#[test]
fn browser_enter_previews() {
    let mut rt = ready();
    only_book_club(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_previewed(&mut rt);
}

/// The browser keeps the focus while the channel is looked up: the box it came from, with its
/// draft, takes no key.
#[test]
fn a_second_enter_in_the_browser_posts_nothing() {
    let mut rt = ready();
    type_text(&mut rt, "half a thought");
    only_book_club(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    // No view has been taken yet: the preview is not on screen.
    assert!(has_key(&rt, "channel-browser"));
    assert_eq!(focused_key(&rt).as_deref(), Some("browser-input"));
    let drafts = rt.state.sent_drafts().len();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.sent_drafts().len(), drafts);
    assert_eq!(count(&rt, |c| matches!(c, Command::Send { .. })), 0);
    wait(&mut rt, "the preview", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(BOOK_CLUB) && v.browser.is_none()
    });
    assert_eq!(count(&rt, |c| matches!(c, Command::Send { .. })), 0);
    assert_eq!(joins(&rt), 0);
}

#[test]
fn a_failed_open_leaves_the_browser_open() {
    let mut rt = ready();
    only_book_club(&mut rt);
    // A channel Slack does not know.
    rt.state.edit_view(|v| {
        let browser = std::sync::Arc::make_mut(v.browser.as_mut().unwrap());
        browser.rows[0].id = "CDEMONOPE".into();
    });
    rt.invalidate();
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the toast", |s| s.view_state().toast.is_some());
    assert!(has_key(&rt, "channel-browser"));
    assert_eq!(focused_key(&rt).as_deref(), Some("browser-input"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "channel-browser"));
}

/// The New message pane makes way for the preview without taking the browser's keys.
#[test]
fn a_preview_from_over_the_new_message_pane_keeps_the_browser_focused() {
    let mut rt = ready();
    press(&mut rt, Key::Command('n'), support::primary());
    settle(&mut rt);
    only_book_club(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    support::settle_frames(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("browser-input"));
}

#[test]
fn a_press_on_a_browser_row_previews() {
    let mut rt = ready();
    only_book_club(&mut rt);
    rt.click(&format!("browse-{BOOK_CLUB}"));
    assert_previewed(&mut rt);
}

#[test]
fn browser_enter_on_a_joined_row_opens_it() {
    let mut rt = ready();
    open_browser(&mut rt);
    type_text(&mut rt, "announcements");
    wait(&mut rt, "the match", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.rows.len() == 1)
    });
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(ANNOUNCEMENTS)
            && s.view_state().browser.is_none()
    });
    // A row press never joins, also on a row drawn as joined.
    assert_eq!((joins(&rt), previews(&rt)), (0, 1));
    assert!(!has_key(&rt, "join-bar"));
}

/// The row's Join button joins and opens, and never previews on the way.
#[test]
fn browser_join_button_and_arrows() {
    let mut rt = ready();
    open_browser(&mut rt);
    // Down moves the selection off the first row; the Join button of a row joins that row.
    press(&mut rt, Key::Down, Mods::NONE);
    // The button shows, and takes a press, on the selected row only.
    support::hover(&mut rt, &format!("browse-{BOOK_CLUB}"));
    settle(&mut rt);
    rt.click(&format!("browse-join-{BOOK_CLUB}"));
    assert_joined(&mut rt);
}

#[test]
fn enter_on_the_browser_join_button_joins() {
    let mut rt = ready();
    only_book_club(&mut rt);
    let button = format!("browse-join-{BOOK_CLUB}");
    for _ in 0..30 {
        if focused_key(&rt).as_deref() == Some(button.as_str()) {
            break;
        }
        press(&mut rt, Key::Tab, Mods::NONE);
    }
    assert_eq!(focused_key(&rt).as_deref(), Some(button.as_str()));
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_joined(&mut rt);
}

/// Tabs to the button of the second row that has one. Returns its key.
fn tab_to_second_button(rt: &mut Runtime<State>) -> String {
    let browser = rt.state.view_state().browser.clone().unwrap();
    let row = (browser.rows.iter())
        .filter(|r| !r.archived)
        .nth(1)
        .unwrap();
    let what = if row.joined { "leave" } else { "join" };
    let button = format!("browse-{what}-{}", row.id);
    for _ in 0..30 {
        if focused_key(rt).as_deref() == Some(button.as_str()) {
            break;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    settle(rt);
    assert_eq!(focused_key(rt).as_deref(), Some(button.as_str()));
    button
}

/// Only the highlighted row shows its button: Tab takes the highlight along.
#[test]
fn tab_shows_the_button_it_reaches() {
    let mut rt = ready();
    open_browser(&mut rt);
    let button = tab_to_second_button(&mut rt);
    let drawn = info(&rt, &button).unwrap().opacity;
    assert!(drawn > 0.9, "focused and not drawn: {drawn}");
}

#[test]
fn the_pointer_leaves_a_focused_button_for_the_search_field() {
    let mut rt = ready();
    open_browser(&mut rt);
    let button = tab_to_second_button(&mut rt);
    let first = rt.state.view_state().browser.as_ref().unwrap().rows[0]
        .id
        .clone();
    let (x, y) = centre(&rt, &format!("browse-{first}"));
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert!(info(&rt, &button).unwrap().opacity < 0.5, "another row");
    assert_eq!(focused_key(&rt).as_deref(), Some("browser-input"));
}

fn assert_joined(rt: &mut Runtime<State>) {
    wait(rt, "the joined channel", |s| {
        s.view_state().selected.as_deref() == Some(BOOK_CLUB) && s.view_state().browser.is_none()
    });
    settle(rt);
    assert!(
        !has_key(rt, "channel-browser"),
        "joining closes the browser"
    );
    assert!(!has_key(rt, "join-bar"));
    assert_eq!((joins(rt), previews(rt)), (1, 0));
}

/// The browser's one highlighted row (its Join or Leave button shows): hovering a row takes it
/// from the keyboard selection, and an arrow takes it back from the pointer. A reproduced bug:
/// both rows used to show highlighted.
#[test]
fn browser_hover_moves_selection() {
    let mut rt = ready();
    open_browser(&mut rt);
    let ids: Vec<String> = rt
        .state
        .view_state()
        .browser
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|r| r.id.clone())
        .collect();
    let shown = |rt: &Runtime<State>| -> Vec<usize> {
        let button = |id: &str| {
            ["join", "leave"]
                .iter()
                .find_map(|k| info(rt, &format!("browse-{k}-{id}")))
        };
        (0..ids.len())
            .filter(|i| button(&ids[*i]).is_some_and(|b| b.opacity > 0.5))
            .collect()
    };
    assert_eq!(shown(&rt), [0], "the first row starts selected");
    let (x, y) = centre(&rt, &format!("browse-{}", ids[2]));
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert_eq!(shown(&rt), [2], "the hover took the selection");
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert_eq!(shown(&rt), [3], "an arrow moves on from the hovered row");
}

/// A reproduced bug: the rows that mounted under a resting pointer took the selection, so Enter
/// after typing joined the channel under the mouse.
#[test]
fn browser_still_pointer_keeps_the_first_match() {
    let mut rt = ready();
    open_browser(&mut rt);
    let ids = |rt: &Runtime<State>| -> Vec<String> {
        let browser = rt.state.view_state().browser.as_ref().unwrap();
        browser.rows.iter().map(|r| r.id.clone()).collect()
    };
    let (x, y) = centre(&rt, &format!("browse-{}", ids(&rt)[1]));
    rt.pointer_move(x, y);
    settle(&mut rt);
    type_text(&mut rt, "o");
    wait(&mut rt, "the filter", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.query == "o")
    });
    let matches = ids(&rt);
    assert!(matches.len() > 1, "a row lands under the pointer");
    press(&mut rt, Key::Enter, Mods::NONE);
    // Enter picks the first match, whether that opens it or previews it.
    let picked = rt.state.sent_commands().iter().rev().find_map(|c| match c {
        Command::Join { channel } | Command::OpenLinked { channel, .. } => Some(channel.clone()),
        _ => None,
    });
    assert_eq!(picked.as_ref(), Some(&matches[0]));
}

/// A row that survives a filter glides to its new place.
#[test]
fn browser_surviving_row_glides() {
    let mut rt = ready();
    open_browser(&mut rt);
    let key = format!("browse-{BOOK_CLUB}");
    let from = centre(&rt, &key).1;
    type_text(&mut rt, "book");
    wait_state(&mut rt.state, "the match", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.rows.len() == 1)
    });
    rt.invalidate();
    // Past the fade of the rows that go.
    for _ in 0..15 {
        rt.frame(1.0 / 60.0);
    }
    let mid = centre(&rt, &key).1;
    settle(&mut rt);
    let to = centre(&rt, &key).1;
    assert!(to < mid && mid < from, "{from} to {to}, {mid} on the way");
}

#[test]
fn browser_esc_closes() {
    let mut rt = ready();
    open_browser(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "channel-browser"));
    assert_eq!(count(&rt, |c| *c == Command::CloseBrowser), 1);
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn more_menu_browse_opens_browser() {
    let mut rt = ready();
    rt.click("rail-tile-More");
    rt.frame(1.0 / 60.0);
    rt.click("more-browse");
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "channel-browser"));
}

#[test]
fn leave_from_row_menu() {
    let mut rt = ready();
    right_click(&mut rt, ANNOUNCEMENTS);
    rt.click("row-menu-leave");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::Leave {
            channel: ANNOUNCEMENTS.into()
        }]
    );
    wait(&mut rt, "the row gone", |s| {
        !s.view_state()
            .sections
            .iter()
            .flat_map(|x| &x.rows)
            .any(|r| r.id == ANNOUNCEMENTS)
    });
    assert!(!has_key(&rt, ANNOUNCEMENTS));
}

#[test]
fn row_menu_leave_private_confirms_the_row_not_the_open_channel() {
    let mut rt = ready();
    // The demo has no private channel with you in it: show this row as private.
    rt.state.edit_view(|v| {
        for sec in &mut v.sections {
            for r in &mut sec.rows {
                if r.id == ANNOUNCEMENTS {
                    r.kind = ChannelKind::PrivateChannel;
                }
            }
        }
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    let open = rt.state.view_state().selected.clone().unwrap();
    assert_ne!(open, ANNOUNCEMENTS);
    right_click(&mut rt, ANNOUNCEMENTS);
    rt.click("row-menu-leave");
    wait(&mut rt, "the confirm", |s| {
        s.view_state()
            .details
            .as_ref()
            .is_some_and(|d| d.conversation == ANNOUNCEMENTS)
    });
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "details-confirm"));
    assert_eq!(count(&rt, |c| matches!(c, Command::Leave { .. })), 0);
    let title = rt
        .state
        .view_state()
        .details
        .as_ref()
        .unwrap()
        .title
        .clone();
    assert!(title.contains("announcements"), "{title}");
    assert_eq!(focused_key(&rt).as_deref(), Some("details-confirm-ok"));
    rt.click("details-confirm-ok");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::Leave {
            channel: ANNOUNCEMENTS.into()
        })
    );
}

/// Nobody finds a private channel again: the browser asks before leaving one, and a public one
/// goes at once.
#[test]
fn the_browser_asks_before_leaving_a_private_channel() {
    let mut rt = ready();
    open_browser(&mut rt);
    rt.state.edit_view(|v| {
        let b = std::sync::Arc::make_mut(v.browser.as_mut().unwrap());
        let row = b.rows.iter_mut().find(|r| r.id == ANNOUNCEMENTS).unwrap();
        row.private = true;
    });
    rt.invalidate();
    let leaves =
        |rt: &Runtime<State>, id: &str| count(rt, |c| *c == Command::Leave { channel: id.into() });
    let ask = |rt: &mut Runtime<State>| {
        rt.click(&format!("browse-leave-{ANNOUNCEMENTS}"));
        settle(rt);
        assert!(has_key(rt, "details-confirm"));
        assert_eq!(focused_key(rt).as_deref(), Some("details-confirm-ok"));
    };
    ask(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    // Only the question closed.
    assert!(!has_key(&rt, "details-confirm") && has_key(&rt, "channel-browser"));
    assert_eq!(focused_key(&rt).as_deref(), Some("browser-input"));
    assert_eq!(leaves(&rt, ANNOUNCEMENTS), 0);
    ask(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(leaves(&rt, ANNOUNCEMENTS), 1);
    assert!(!has_key(&rt, "details-confirm") && has_key(&rt, "channel-browser"));
    let public = rt.state.view_state().browser.as_ref().unwrap().rows.iter();
    let public = public.filter(|r| r.joined && !r.private && r.id != ANNOUNCEMENTS);
    let public = public.map(|r| r.id.clone()).next().expect("another one");
    support::hover(&mut rt, &format!("browse-{public}"));
    rt.click(&format!("browse-leave-{public}"));
    assert_eq!(leaves(&rt, &public), 1);
}

#[test]
fn private_leave_confirm_ends_when_details_switch_to_the_open_channel() {
    let mut rt = ready();
    rt.state.edit_view(|v| {
        for r in v.sections.iter_mut().flat_map(|s| &mut s.rows) {
            if r.id == ANNOUNCEMENTS {
                r.kind = ChannelKind::PrivateChannel;
            }
        }
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    let open = rt.state.view_state().selected.clone().unwrap();
    right_click(&mut rt, ANNOUNCEMENTS);
    rt.click("row-menu-leave");
    // Before core answers: the open channel's details.
    press(&mut rt, Key::Command('i'), SHIFT_CMD);
    wait(&mut rt, "the open channel's details", |s| {
        s.view_state()
            .details
            .as_ref()
            .is_some_and(|d| d.conversation == open)
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "details-confirm"));
    assert_eq!(count(&rt, |c| matches!(c, Command::Leave { .. })), 0);
}

#[test]
fn leave_from_header_menu() {
    let mut rt = ready();
    rt.click(ANNOUNCEMENTS);
    wait(&mut rt, "open", |s| {
        s.view_state().selected.as_deref() == Some(ANNOUNCEMENTS)
    });
    // The header name opens the details, whose About tab has Leave channel.
    rt.click("header-name");
    wait(&mut rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.can_leave)
    });
    rt.click("details-leave");
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::Leave { channel } if channel == ANNOUNCEMENTS)
        ),
        1
    );
}

#[test]
fn leave_general_disabled() {
    let mut rt = ready();
    right_click(&mut rt, GENERAL);
    assert!(has_key(&rt, "row-menu-leave"), "shown, but disabled");
    rt.click("row-menu-leave");
    settle(&mut rt);
    assert_eq!(count(&rt, |c| matches!(c, Command::Leave { .. })), 0);
}

#[test]
fn create_channel_flow() {
    let mut rt = ready();
    open_browser(&mut rt);
    rt.click("browser-create");
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "form-modal"), "the create form");
    assert!(!has_key(&rt, "channel-browser"), "the browser made way");
    assert_eq!(focused_key(&rt).as_deref(), Some("form-input"));
    // Blank: Create does nothing.
    rt.click("form-submit");
    assert_eq!(
        count(&rt, |c| matches!(c, Command::CreateChannel { .. })),
        0
    );
    type_text(&mut rt, "Plan Budget");
    assert_eq!(rt.state.form_field_text(), "plan-budget", "normalised live");
    type_text(&mut rt, " ");
    assert_eq!(
        rt.state.form_field_text(),
        "plan-budget-",
        "a trailing hyphen stays"
    );
    rt.click("form-toggle");
    rt.click("form-submit");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::CreateChannel {
            name: "plan-budget-".into(),
            private: true
        })
    );
    wait(&mut rt, "the new channel", |s| {
        s.view_state().create_channel.is_none()
            && s.view_state()
                .sections
                .iter()
                .flat_map(|x| &x.rows)
                .any(|r| r.name == "plan-budget" && Some(&r.id) == s.view_state().selected.as_ref())
    });
    assert!(!has_key(&rt, "form-modal"), "success closes the form");
}

#[test]
fn create_channel_error_shows() {
    let mut rt = ready();
    rt.click("add-channels");
    rt.frame(1.0 / 60.0);
    rt.click("add-channels-create");
    rt.frame(1.0 / 60.0);
    type_text(&mut rt, "general");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the refusal", |s| {
        s.view_state()
            .create_channel
            .as_ref()
            .is_some_and(|c| c.error.is_some() && !c.busy)
    });
    assert!(has_key(&rt, "form-error"));
    assert!(has_key(&rt, "form-modal"), "the form stays open");
    // Esc closes it and clears core's state.
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "form-modal"));
    assert_eq!(count(&rt, |c| *c == Command::CloseCreateChannel), 1);
}

#[test]
fn add_channels_row_menu() {
    let mut rt = ready();
    rt.click("add-channels");
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "add-channels-create"));
    assert!(has_key(&rt, "add-channels-browse"));
    rt.click("add-channels-browse");
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "channel-browser"));
}

/// Esc closes a filter menu before the browser. An archived row opens to be read: no join,
/// by click or by Enter.
#[test]
fn an_archived_row_opens_and_never_joins() {
    const MOVE: &str = "CDEMOMOV";
    let mut rt = ready();
    open_browser(&mut rt);
    rt.click("browser-type");
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(has_key(&rt, "channel-browser") && !rt.state.menu_open());
    rt.click("browser-type");
    rt.frame(1.0 / 60.0);
    // "Archived".
    rt.click("browser-type-3");
    wait(&mut rt, "the archived channels", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.choices.kind == BrowseKind::Archived && !b.rows.is_empty())
    });
    assert!(!has_key(&rt, &format!("browse-join-{MOVE}")));
    type_text(&mut rt, "office-move");
    wait(&mut rt, "the match", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.rows.len() == 1)
    });
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(MOVE) && s.view_state().browser.is_none()
    });
    assert!(!has_key(&rt, "channel-browser"));
    assert_eq!(count(&rt, |c| matches!(c, Command::Join { .. })), 0);
}
