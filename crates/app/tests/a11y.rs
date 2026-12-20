//! Keyboard access: F6 landmarks, names on focusable nodes, the dialog focus trap, menus, dialog
//! roles and live regions. Headless, on demo data.

mod support;
use rune::{ElementInfo, Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::Toast;
use support::{demo_runtime_keys, focused_key, has_key, info, press, settle, wait};

const LANDMARKS: [&str; 4] = ["search", "navigation", "main", "form"];

/// The innermost landmark around the focused element, as "role: label".
fn landmark_at_focus(rt: &Runtime<State>) -> Option<String> {
    let all = rt.elements();
    let focused = all.iter().find(|e| e.focused)?;
    all.iter()
        .filter(|e| is_landmark(e) && inside(focused, e))
        .max_by_key(|e| e.path.len())
        .map(|e| format!("{}: {}", e.role, e.label.as_deref().unwrap_or_default()))
}

fn is_landmark(e: &ElementInfo) -> bool {
    LANDMARKS.contains(&e.role) || (e.role == "region" && e.label.is_some())
}

fn inside(node: &ElementInfo, outer: &ElementInfo) -> bool {
    node.path == outer.path
        || (node.path.starts_with(&outer.path)
            && node.path.as_bytes().get(outer.path.len()) == Some(&b'/'))
}

fn f6(rt: &mut Runtime<State>, mods: Mods) -> Option<String> {
    press(rt, Key::Function(6), mods);
    landmark_at_focus(rt)
}

/// Opens #general and its thread so the right pane exists.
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
}

#[test]
fn f6_cycles_landmarks_in_order() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    let title = rt.state.view_state().channel_title.clone();
    let order = [
        "search: Search".to_string(),
        "navigation: Workspaces".to_string(),
        "region: Channels and direct messages".to_string(),
        format!("main: {title}"),
        "form: Message composer".to_string(),
        "region: Thread".to_string(),
    ];
    let n = order.len();
    let seen: Vec<String> = (0..n)
        .map(|_| f6(&mut rt, Mods::NONE).expect("F6 lands in a landmark"))
        .collect();
    let start = order
        .iter()
        .position(|o| *o == seen[0])
        .expect("a known landmark");
    let expected: Vec<String> = (0..n).map(|i| order[(start + i) % n].clone()).collect();
    assert_eq!(seen, expected, "F6 follows Slack desktop's order");
    // It wraps, and Shift+F6 walks back.
    assert_eq!(f6(&mut rt, Mods::NONE).as_deref(), Some(seen[0].as_str()));
    for k in 1..=n {
        let back = &expected[(n - k) % n];
        assert_eq!(f6(&mut rt, Mods::SHIFT).as_deref(), Some(back.as_str()));
    }
}

#[test]
fn f6_enters_the_composer_on_its_field_and_the_sidebar_on_a_row() {
    let mut rt = demo_runtime_keys();
    let selected = rt
        .state
        .view_state()
        .selected
        .clone()
        .expect("a selected row");
    f6_until(&mut rt, "form: Message composer");
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    f6_until(&mut rt, "region: Channels and direct messages");
    assert_eq!(focused_key(&rt).as_deref(), Some(selected.as_str()));
}

/// F6 until the focus is in `landmark`, failing after one lap of landmarks and a spare.
fn f6_until(rt: &mut Runtime<State>, landmark: &str) {
    for _ in 0..8 {
        if f6(rt, Mods::NONE).as_deref() == Some(landmark) {
            return;
        }
    }
    panic!("F6 never reached {landmark}");
}

fn node_id(e: &ElementInfo) -> String {
    e.key
        .clone()
        .unwrap_or_else(|| format!("{} {}", e.role, e.path))
}

#[test]
fn every_focusable_node_has_a_name() {
    let mut rt = demo_runtime_keys();
    open_thread(&mut rt);
    let mut unnamed: Vec<String> = rt
        .elements()
        .iter()
        .filter(|e| e.focusable && !e.exiting)
        .filter(|e| {
            e.accessible_name
                .as_deref()
                .is_none_or(|n| n.trim().is_empty())
        })
        .map(node_id)
        .collect();
    unnamed.sort();
    unnamed.dedup();
    assert!(unnamed.is_empty(), "unnamed focusable nodes: {unnamed:#?}");
}

#[test]
fn dialog_traps_and_returns_focus() {
    let mut rt = demo_runtime_keys();
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    press(&mut rt, Key::Command('k'), Mods::CMD);
    assert!(has_key(&rt, "quick-switcher"));
    let modal = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("quick-switcher"))
            .expect("the dialog")
    };
    for shift in [false, true] {
        for _ in 0..12 {
            let mods = if shift { Mods::SHIFT } else { Mods::NONE };
            press(&mut rt, Key::Tab, mods);
            let all = rt.elements();
            let focus = all
                .iter()
                .find(|e| e.focused)
                .expect("focus stays on something");
            assert!(
                inside(focus, &modal(&rt)),
                "Tab left the dialog for {:?}",
                focus.key
            );
        }
    }
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "quick-switcher"));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn sidebar_rows_are_named_and_selected() {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let row = info(&rt, "CDEMOGEN").expect("the open channel's row");
    let name = row.accessible_name.expect("the row has a name");
    assert!(name.starts_with("general"), "{name}");
    // `a11y_selected` goes to AccessKit only: `ElementInfo` has no field to read it back.
    let other = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.id != "CDEMOGEN" && !r.collapsed_hidden)
        .expect("another row")
        .id
        .clone();
    let other = info(&rt, &other).expect("its element");
    assert!(other.accessible_name.is_some_and(|n| !n.is_empty()));
    let header = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("section-header-"))
        })
        .expect("a section header");
    assert_eq!(header.role, "button");
    assert_eq!(header.expanded, Some(true));
}

fn role_and_label(rt: &Runtime<State>, key: &str) -> (&'static str, Option<String>) {
    let e = info(rt, key).unwrap_or_else(|| panic!("{key} is not on screen"));
    (e.role, e.label)
}

#[test]
fn dialogs_have_dialog_role_and_title() {
    // Cmd+K.
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('k'), Mods::CMD);
    assert_eq!(
        role_and_label(&rt, "quick-switcher"),
        ("dialog", Some("Jump to".into()))
    );
    // Preferences.
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command(','), Mods::CMD);
    assert_eq!(
        role_and_label(&rt, "prefs"),
        ("dialog", Some("Preferences".into()))
    );
    // A form.
    let mut rt = demo_runtime_keys();
    rt.update(|s, tx| s.open_demo_form(false, tx));
    settle(&mut rt);
    assert_eq!(
        role_and_label(&rt, "form-modal"),
        ("dialog", Some("Create a channel".into()))
    );
    // A confirmation is an alert dialog: deleting an edited message down to nothing.
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(
        role_and_label(&rt, "delete-confirm"),
        ("alertdialog", Some("Delete message".into()))
    );
}

#[test]
fn toasts_are_live_regions() {
    let mut rt = demo_runtime_keys();
    rt.state.edit_view(|v| {
        v.toast = Some(Toast {
            text: "Moved to Later".into(),
            undo: None,
            label: "Undo".into(),
            seq: 1,
        })
    });
    rt.invalidate();
    settle(&mut rt);
    // Rune's `status` role is a polite live region.
    assert_eq!(
        role_and_label(&rt, "toast-1"),
        ("status", Some("Moved to Later".into()))
    );
    // Offline and errors interrupt (`alert`).
    rt.state
        .edit_view(|v| v.status = slack_core::Status::Offline);
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(role_and_label(&rt, "banner-offline").0, "alert");
    rt.state
        .edit_view(|v| v.status = slack_core::Status::Error("Boom".into()));
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(role_and_label(&rt, "banner-error").0, "alert");
}

#[test]
fn menu_returns_focus_to_its_opener() {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let opener = info(&rt, "header-bell").expect("the bell");
    assert!(opener.accessible_name.is_some());
    rt.click("header-bell");
    settle(&mut rt);
    let menu = info(&rt, "bell-menu").expect("the menu opened");
    assert_eq!(menu.role, "menu");
    let items = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "menuitem" && inside(e, &menu))
        .count();
    assert!(items > 0, "a menu holds menuitems");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "bell-menu"));
    assert_eq!(focused_key(&rt).as_deref(), Some("header-bell"));
}
