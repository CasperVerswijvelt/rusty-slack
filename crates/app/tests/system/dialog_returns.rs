//! Each kind of dialog, opened from its own control: Esc closes it and the focus is back on
//! that control, or in the message box for one opened from it or by a shortcut.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::{demo_runtime_keys, focused_key, press, primary, settle, wait};

struct Case {
    name: &'static str,
    open: fn(&mut Runtime<State>),
    /// Where Esc puts the focus.
    back: &'static str,
    /// The dialogs still open then: the one this one lay on.
    left: usize,
}

impl Case {
    const fn over(mut self, left: usize) -> Case {
        self.left = left;
        self
    }
}

const fn case(name: &'static str, open: fn(&mut Runtime<State>), back: &'static str) -> Case {
    Case {
        name,
        open,
        back,
        left: 0,
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn shortcut(rt: &mut Runtime<State>, c: char) {
    press(rt, Key::Command(c), primary());
    settle(rt);
}

/// A key on the control `key`, focused.
fn press_on(rt: &mut Runtime<State>, key: &str, k: Key, mods: Mods) {
    rt.update(|_, tx| tx.focus(key, true));
    settle(rt);
    press(rt, k, mods);
    settle(rt);
}

fn in_channel(rt: &mut Runtime<State>, id: &str) {
    click(rt, id);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(id)
    });
}

const CASES: &[Case] = &[
    case("preferences", |rt| shortcut(rt, ','), "composer-input"),
    case("shortcuts", |rt| shortcut(rt, '/'), "composer-input"),
    case(
        "status",
        |rt| {
            let mods = Mods {
                shift: true,
                ..primary()
            };
            press(rt, Key::Command('y'), mods);
            settle(rt);
        },
        "composer-input",
    ),
    case(
        "mark all confirm",
        |rt| {
            shortcut(rt, ',');
            click(rt, "prefs-nav-mark-read");
            press_on(
                rt,
                "prefs-confirm-mark-all",
                Key::Text(" ".into()),
                Mods::NONE,
            );
        },
        "composer-input",
    ),
    case(
        "delete confirm",
        |rt| {
            press(rt, Key::Up, primary());
            settle(rt);
            press(rt, Key::Command('a'), primary());
            press(rt, Key::Backspace, Mods::NONE);
            press(rt, Key::Enter, Mods::NONE);
            settle(rt);
        },
        "edit-input",
    ),
    case(
        "details",
        |rt| {
            in_channel(rt, "CDEMOGEN");
            press_on(rt, "header-name", Key::Text(" ".into()), Mods::NONE);
            wait(rt, "the details", |s| s.view_state().details.is_some());
        },
        "composer-input",
    ),
    case(
        "create channel",
        |rt| {
            press_on(rt, "add-channels", Key::Text(" ".into()), Mods::NONE);
            press_on(rt, "add-channels-create", Key::Text(" ".into()), Mods::NONE);
        },
        "composer-input",
    ),
    case(
        "new section",
        |rt| {
            wait(rt, "the sections", |s| s.view_state().sections_editable);
            press_on(
                rt,
                "section-header-LDEMOCHAN",
                Key::Function(10),
                Mods::SHIFT,
            );
            press_on(rt, "section-menu-new", Key::Text(" ".into()), Mods::NONE);
        },
        "composer-input",
    ),
    case(
        "custom time of Remind me",
        |rt| {
            press(rt, Key::Up, Mods::SHIFT);
            press(rt, Key::Text("m".into()), Mods::NONE);
            settle(rt);
            click(rt, "remind-custom");
        },
        "composer-input",
    ),
    case(
        "add emoji",
        |rt| {
            wait(rt, "the first sync", |s| s.view_state().emoji_add.available);
            press_on(rt, "composer-emoji", Key::Text(" ".into()), Mods::NONE);
            press_on(rt, "picker-add-emoji", Key::Text(" ".into()), Mods::NONE);
        },
        "emoji-search",
    )
    .over(1),
];

fn dialogs(rt: &Runtime<State>) -> usize {
    (rt.elements().into_iter())
        .filter(|e| matches!(e.role, "dialog" | "alertdialog") && !e.exiting)
        .count()
}

#[test]
fn esc_closes_each_dialog_and_gives_focus_back() {
    let mut wrong = Vec::new();
    for c in CASES {
        let mut rt = demo_runtime_keys();
        (c.open)(&mut rt);
        let open = dialogs(&rt);
        assert!(open > 0, "{}: no dialog opened", c.name);
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        rt.state.refresh();
        rt.invalidate();
        settle(&mut rt);
        let at = (dialogs(&rt), focused_key(&rt));
        if at.0 != c.left || at.1.as_deref() != Some(c.back) {
            wrong.push((c.name, open, at));
        }
    }
    assert!(
        wrong.is_empty(),
        "(dialog, open before, (left, focus)): {wrong:#?}"
    );
}
