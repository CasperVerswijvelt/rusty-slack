//! Read-state keys and history (phase 5 T13): mark unread (Option-click, U, More menu), Shift+Esc,
//! Option(+Shift)+Up/Down, Cmd+[ and Cmd+], Cmd+J. Headless, on the demo workspace.

use crate::support;
use rune::{Key, Mods, PhysicalInput, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, NavDir, NavTarget, Span, next_row, next_unread};
use support::{channel, demo_runtime_keys, has_key, hover, info, press, settle, type_text, wait};

const ENGINEERING: &str = "CDEMOENG";

const SHIFT_ALT: Mods = Mods {
    shift: true,
    alt: true,
    ..Mods::NONE
};

fn open(rt: &mut Runtime<State>, id: &str) {
    rt.click(id);
    let id = id.to_string();
    wait(rt, "the channel", move |s| {
        s.view_state().selected.as_deref() == Some(id.as_str())
    });
    rt.state.record_commands();
}

/// The newest message's ts.
fn newest(rt: &Runtime<State>) -> String {
    rt.state.view_state().messages.last().unwrap().ts.clone()
}

fn centre(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

/// A click at (`x`, `y`) with Option held.
fn option_click_at(rt: &mut Runtime<State>, x: f32, y: f32) {
    rt.physical_input(PhysicalInput::Modifiers(Mods::ALT));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    rt.frame(1.0 / 60.0);
}

fn is_unread(c: &Command) -> bool {
    matches!(c, Command::MarkUnread { .. })
}

fn current(rt: &Runtime<State>) -> NavTarget {
    NavTarget::Conversation(channel(rt))
}

#[test]
fn option_click_marks_unread() {
    let mut rt = demo_runtime_keys();
    let ts = newest(&rt);
    let (x, y) = centre(&rt, &ts);
    option_click_at(&mut rt, x, y);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::MarkUnread {
            channel: channel(&rt),
            ts,
        }]
    );
}

#[test]
fn option_click_on_link_does_not_mark() {
    let mut rt = demo_runtime_keys();
    let ts = newest(&rt);
    let label = "a long link label to click on";
    rt.state.edit_view(|v| {
        let n = v.messages.len();
        std::sync::Arc::make_mut(&mut v.messages[n - 1]).spans = vec![Span::Link {
            url: "https://example.com/x".into(),
            text: label.into(),
            style: Default::default(),
        }];
    });
    rt.invalidate();
    settle(&mut rt);
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(label) && !e.exiting)
        .expect("the link text")
        .rect;
    option_click_at(&mut rt, r[0] + 20.0, r[1] + r[3] / 2.0);
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| is_unread(c))
            .count(),
        0,
        "{ts}"
    );
}

#[test]
fn u_marks_unread() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Up, Mods::SHIFT);
    let ts = rt.state.focused_message().expect("focused").to_string();
    rt.state.record_commands();
    press(&mut rt, Key::Text("u".into()), Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::MarkUnread {
            channel: channel(&rt),
            ts,
        }]
    );
}

#[test]
fn more_menu_mark_unread() {
    let mut rt = demo_runtime_keys();
    let ts = newest(&rt);
    hover(&mut rt, &ts);
    rt.click(&format!("more-{ts}"));
    settle(&mut rt);
    assert!(has_key(&rt, "menu-unread"));
    rt.click("menu-unread");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::MarkUnread {
            channel: channel(&rt),
            ts,
        }]
    );
}

#[test]
fn shift_esc_marks_all() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Escape, Mods::SHIFT);
    assert_eq!(rt.state.sent_commands(), [Command::MarkAllRead]);
}

#[test]
fn shift_esc_ignored_while_typing() {
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, "half a thought");
    press(&mut rt, Key::Escape, Mods::SHIFT);
    assert!(!rt.state.sent_commands().contains(&Command::MarkAllRead));
    assert_eq!(rt.state.composer_text(), "half a thought");
}

#[test]
fn option_down_next_row() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.state.record_commands();
    let order = rt.state.view_state().sidebar_order();
    let Some(NavTarget::Conversation(want)) = next_row(&order, Some(&current(&rt)), NavDir::Down)
    else {
        panic!("a next conversation");
    };
    press(&mut rt, Key::Down, Mods::ALT);
    assert_eq!(rt.state.sent_commands(), [Command::OpenChannel(want)]);
}

#[test]
fn option_up_from_first_conversation_opens_top_item() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let order = rt.state.view_state().sidebar_order();
    let first = order
        .iter()
        .position(|t| matches!(t, NavTarget::Conversation(_)));
    // Open the first conversation row, then Option+Up reaches the item above it, if any.
    let Some(i) = first else { panic!("rows") };
    if i == 0 {
        return;
    }
    let NavTarget::Conversation(id) = order[i].clone() else {
        unreachable!()
    };
    open(&mut rt, &id);
    press(&mut rt, Key::Up, Mods::ALT);
    let NavTarget::View(kind) = order[i - 1] else {
        panic!("a top item above");
    };
    assert_eq!(rt.state.sent_commands(), [Command::OpenView(kind)]);
}

#[test]
fn option_down_from_composer_inserts_nothing() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.state.record_commands();
    assert_eq!(support::focused_key(&rt).as_deref(), Some("composer-input"));
    press(&mut rt, Key::Down, Mods::ALT);
    assert_eq!(rt.state.composer_text(), "");
    assert!(
        rt.state
            .sent_commands()
            .iter()
            .any(|c| matches!(c, Command::OpenChannel(_)))
    );
}

#[test]
fn option_shift_down_next_unread() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.state.record_commands();
    let v = rt.state.view_state().clone();
    let order = v.sidebar_order();
    let want = next_unread(&order, &v, Some(&current(&rt)), NavDir::Down).expect("an unread row");
    press(&mut rt, Key::Down, SHIFT_ALT);
    let NavTarget::Conversation(id) = want else {
        panic!("a conversation")
    };
    assert_eq!(rt.state.sent_commands(), [Command::OpenChannel(id)]);
}

#[test]
fn cmd_bracket_history() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.state.record_commands();
    rt.state.edit_view(|v| {
        v.can_back = false;
        v.can_forward = false;
    });
    press(&mut rt, Key::Command('['), Mods::CMD);
    press(&mut rt, Key::Command(']'), Mods::CMD);
    assert!(rt.state.sent_commands().is_empty(), "nowhere to go");
    rt.state.edit_view(|v| {
        v.can_back = true;
        v.can_forward = true;
    });
    press(&mut rt, Key::Command('['), Mods::CMD);
    press(&mut rt, Key::Command(']'), Mods::CMD);
    assert_eq!(rt.state.sent_commands(), [Command::Back, Command::Forward]);
}

#[test]
fn cmd_j_scrolls_to_divider() {
    let mut rt = demo_runtime_keys();
    open(&mut rt, ENGINEERING);
    let rows = rt.state.view_state().messages.clone();
    let first = rows
        .iter()
        .find(|m| m.new_divider)
        .expect("a divider")
        .ts
        .clone();
    // Scroll to the top, so the divider message is away.
    for _ in 0..30 {
        rt.wheel(600.0, 400.0, 600.0);
        rt.frame(1.0 / 60.0);
    }
    let list = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("message-list"))
            .unwrap()
            .visible
    };
    let inside = |rt: &Runtime<State>| {
        info(rt, &first).is_some_and(|e| {
            let l = list(rt);
            e.rect[1] >= l[1] && e.rect[1] + e.rect[3] <= l[1] + l[3]
        })
    };
    let before = inside(&rt);
    press(&mut rt, Key::Command('j'), Mods::CMD);
    settle(&mut rt);
    assert!(
        inside(&rt),
        "the first unread is in view (was in view: {before})"
    );
}

#[test]
fn cmd_j_without_divider_does_nothing() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.state.edit_view(|v| {
        for m in &mut v.messages {
            if m.new_divider {
                std::sync::Arc::make_mut(m).new_divider = false;
            }
        }
    });
    rt.invalidate();
    settle(&mut rt);
    let before = info(&rt, "message-list").map(|e| e.visible);
    rt.state.record_commands();
    press(&mut rt, Key::Command('j'), Mods::CMD);
    settle(&mut rt);
    assert!(rt.state.sent_commands().is_empty());
    assert_eq!(info(&rt, "message-list").map(|e| e.visible), before);
}

#[test]
fn esc_in_the_empty_dm_search_only_leaves_the_field() {
    let mut rt = demo_runtime_keys();
    let mods = Mods {
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Command('k'), mods);
    wait(&mut rt, "dms", |s| {
        let side = s.view_state().side.as_ref();
        side.is_some_and(|d| !d.dms().is_empty())
    });
    support::click(&mut rt, "dm-find");
    settle(&mut rt);
    assert_eq!(support::focused_key(&rt).as_deref(), Some("dm-find"));
    rt.state.record_commands();
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    let read = |c: &Command| matches!(c, Command::MarkRead { .. });
    assert!(!rt.state.sent_commands().iter().any(read));
    assert_ne!(support::focused_key(&rt).as_deref(), Some("dm-find"));
    // Outside the field Esc is the conversation's again.
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.state.sent_commands().iter().any(read));
}
