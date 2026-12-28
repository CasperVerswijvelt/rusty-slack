//! The shared building blocks of phase 5: the popover menu, the form modal and the toast.
//! Headless, on the demo workspace and the test seams `open_demo_menu` and `open_demo_form`.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Toast};
use support::{demo_runtime_keys, has_key, hover, info, press, settle, step, type_text};

fn open(id: &str) -> Command {
    Command::OpenChannel(id.to_string())
}

fn menu_runtime() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.state.open_demo_menu((300.0, 200.0));
    rt.invalidate();
    settle(&mut rt);
    assert!(has_key(&rt, "demo-menu"));
    rt
}

fn form_runtime(toggle: bool) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.update(|s, tx| s.open_demo_form(toggle, tx));
    settle(&mut rt);
    assert!(has_key(&rt, "form-modal"));
    rt
}

#[test]
fn menu_keyboard_moves_and_enters() {
    // Down lands on the first enabled item.
    let mut rt = menu_runtime();
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.sent_commands(), [open("alpha")]);
    assert!(!rt.state.menu_open(), "a pick closes the menu");

    // Down skips the separator and the disabled item: Alpha, More, Delete.
    let mut rt = menu_runtime();
    for _ in 0..3 {
        press(&mut rt, Key::Down, Mods::NONE);
    }
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.sent_commands(), [open("delete")]);

    // Up from nothing wraps to the last item; Down past it wraps to the first.
    let mut rt = menu_runtime();
    press(&mut rt, Key::Up, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.sent_commands(), [open("alpha")]);

    // Enter with nothing highlighted does nothing.
    let mut rt = menu_runtime();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.menu_open() && rt.state.sent_commands().is_empty());
}

#[test]
fn tab_moves_the_menu_highlight_and_enter_runs_it() {
    let mut rt = menu_runtime();
    for _ in 0..3 {
        press(&mut rt, Key::Tab, Mods::NONE);
    }
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.sent_commands(), [open("delete")]);

    let mut rt = menu_runtime();
    press(&mut rt, Key::Tab, Mods::SHIFT);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.sent_commands(), [open("delete")]);
}

#[test]
fn menu_esc_closes() {
    let mut rt = menu_runtime();
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!rt.state.menu_open());
    assert!(!has_key(&rt, "demo-menu"));
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn submenu_opens_on_right_and_closes_on_left() {
    let mut rt = menu_runtime();
    assert!(!has_key(&rt, "demo-sub-one"));
    // Right on an item without a submenu does nothing.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Right, Mods::NONE);
    assert!(!has_key(&rt, "demo-sub-one"));
    // More, then Right: the submenu shows, its first enabled item is highlighted.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Right, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "demo-sub-one") && has_key(&rt, "demo-sub-two"));
    // Down skips the disabled sub item.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.sent_commands(), [open("sub-two")]);
    assert!(!rt.state.menu_open());

    // Left closes the submenu and keeps the menu.
    let mut rt = menu_runtime();
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Right, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "demo-sub-one"));
    press(&mut rt, Key::Left, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "demo-sub-one"));
    assert!(rt.state.menu_open() && has_key(&rt, "demo-menu"));

    // The pointer opens it too, and a click on a submenu item runs it.
    let mut rt = menu_runtime();
    hover(&mut rt, "demo-more");
    settle(&mut rt);
    assert!(has_key(&rt, "demo-sub-one"));
    rt.click("demo-sub-one");
    assert_eq!(rt.state.sent_commands(), [open("sub-one")]);
}

#[test]
fn menu_hover_moves_keyboard_highlight() {
    // One highlight: Down lands on Alpha, a hover on Delete takes it, Enter runs Delete.
    let mut rt = menu_runtime();
    press(&mut rt, Key::Down, Mods::NONE);
    hover(&mut rt, "demo-danger");
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.sent_commands(), [open("delete")]);
}

#[test]
fn disabled_menu_item_does_nothing() {
    let mut rt = menu_runtime();
    rt.click("demo-beta");
    settle(&mut rt);
    assert!(rt.state.menu_open(), "a disabled item leaves the menu open");
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn form_modal_enter_submits_esc_cancels() {
    let mut rt = form_runtime(false);
    assert!(rt.state.overlay_open(), "the form gates keys and Esc");
    type_text(&mut rt, "  plan  ");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(
        rt.state.sent_commands(),
        [open("plan")],
        "the text is trimmed"
    );
    assert!(!rt.state.form_open());
    assert!(!has_key(&rt, "form-modal"));

    let mut rt = form_runtime(false);
    type_text(&mut rt, "plan");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!rt.state.form_open());
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn form_modal_primary_disabled_when_empty() {
    let mut rt = form_runtime(true);
    // Blank: Enter and a click on the primary button do nothing.
    press(&mut rt, Key::Enter, Mods::NONE);
    rt.click("form-submit");
    type_text(&mut rt, "   ");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.form_open() && rt.state.sent_commands().is_empty());

    // An error shows under the field; typing text enables the button; the toggle is passed on.
    rt.state.demo_form_error("That name is taken.");
    rt.invalidate();
    settle(&mut rt);
    assert!(has_key(&rt, "form-error"));
    type_text(&mut rt, "ops");
    rt.click("form-toggle");
    rt.click("form-submit");
    assert_eq!(rt.state.sent_commands(), [open("ops+on")]);
    assert!(!rt.state.form_open());
}

fn with_toast(undo: Option<Command>, seq: u64) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.state.edit_view(|v| {
        v.toast = Some(Toast {
            text: "Moved to Later".into(),
            undo,
            label: "Undo".into(),
            seq,
        })
    });
    rt.invalidate();
    settle(&mut rt);
    rt
}

#[test]
fn toast_undo_sends_command() {
    let mut rt = with_toast(Some(open("undone")), 1);
    assert!(has_key(&rt, "toast-1"));
    rt.click("toast-undo");
    // The toast's end goes after its action.
    let used = Command::ToastUsed { seq: 1 };
    assert!(rt.state.sent_commands().ends_with(&[open("undone"), used]));

    // A toast without an undo has no button.
    let rt = with_toast(None, 2);
    assert!(has_key(&rt, "toast-2") && !has_key(&rt, "toast-undo"));
}

#[test]
fn toast_hides_when_core_clears_it() {
    let mut rt = with_toast(None, 1);
    assert!(has_key(&rt, "toast-1"));
    rt.state.edit_view(|v| v.toast = None);
    rt.invalidate();
    settle(&mut rt);
    assert!(!has_key(&rt, "toast-1"));
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

/// Whether nothing of `key` is clipped by the list it is in, the frame's border aside.
fn whole(rt: &Runtime<State>, key: &str) -> bool {
    let e = info(rt, key).unwrap_or_else(|| panic!("{key}"));
    e.rect[3] > 0.0 && e.rect[3] - e.visible[3] < 1.0
}

/// Picks `key` in the menu `field` opens, then opens that menu again.
fn pick_and_reopen(rt: &mut Runtime<State>, field: &str, key: &str) {
    click(rt, field);
    rt.update(|_, tx| tx.scroll_into_view(key.to_string()));
    step(rt, 0.05);
    settle(rt);
    click(rt, key);
    click(rt, field);
}

#[test]
fn a_scrolling_menu_opens_with_its_ticked_row_whole() {
    // The snippet types: 32 of them, the first ticked.
    let mut rt = demo_runtime_keys();
    click(&mut rt, "composer-plus");
    click(&mut rt, "create-snippet");
    click(&mut rt, "snippet-type");
    assert!(
        whole(&rt, "snippet-type-text"),
        "the first stays at the top"
    );
    assert!(!whole(&rt, "snippet-type-yaml"), "the menu scrolls");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    for key in ["snippet-type-yaml", "snippet-type-python"] {
        pick_and_reopen(&mut rt, "snippet-type", key);
        assert!(whole(&rt, key), "{key}: {:?}", info(&rt, key));
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
    }

    // The status dialog's quarter hours, 20:00 ticked.
    let mut rt = demo_runtime_keys();
    let shift = Mods {
        shift: true,
        ..Mods::CMD
    };
    press(&mut rt, Key::Command('y'), shift);
    settle(&mut rt);
    click(&mut rt, "status-clear-after");
    click(&mut rt, "status-clear-menu-custom");
    pick_and_reopen(&mut rt, "status-time", "status-time-menu-80");
    let key = "status-time-menu-80";
    assert!(whole(&rt, key), "{key}: {:?}", info(&rt, key));
}
