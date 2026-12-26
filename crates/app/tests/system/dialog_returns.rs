//! Each kind of dialog: Esc closes it and the focus is back on the control it was opened from
//! by keyboard, or in the message box for one opened from it, by a shortcut there or by mouse.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Loadable, Span};
use std::time::{Duration, Instant};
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
        "header-name",
    ),
    case(
        "create channel",
        |rt| {
            press_on(rt, "add-channels", Key::Text(" ".into()), Mods::NONE);
            press_on(rt, "add-channels-create", Key::Text(" ".into()), Mods::NONE);
        },
        "add-channels",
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
        "section-header-LDEMOCHAN",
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
    case(
        "preferences from a sidebar row",
        |rt| {
            rt.update(|_, tx| tx.focus("CDEMOGEN", true));
            settle(rt);
            shortcut(rt, ',');
        },
        "CDEMOGEN",
    ),
    case(
        "preferences from a row that goes",
        |rt| {
            rt.update(|_, tx| tx.focus("CDEMOGEN", true));
            settle(rt);
            shortcut(rt, ',');
            rt.state.edit_view(|v| {
                for section in &mut v.sections {
                    section.rows.retain(|r| r.id != "CDEMOGEN");
                }
            });
            rt.invalidate();
            settle(rt);
        },
        "composer-input",
    ),
    case(
        "details by mouse",
        |rt| {
            in_channel(rt, "CDEMOGEN");
            click(rt, "header-name");
            wait(rt, "the details", |s| s.view_state().details.is_some());
        },
        "composer-input",
    ),
    case(
        "app",
        |rt| {
            rt.update(|s, tx| s.wake_refresh(tx, false));
            rt.state.open_channel("dialog-form");
            let deadline = Instant::now() + Duration::from_secs(20);
            while !rt.elements().iter().any(|e| e.role == "dialog") {
                assert!(Instant::now() < deadline, "no app dialog");
                rt.update(|s, tx| s.wake_refresh(tx, false));
                std::thread::sleep(Duration::from_millis(10));
                settle(rt);
            }
        },
        "composer-input",
    ),
    case(
        "snippet",
        |rt| {
            press_on(rt, "composer-plus", Key::Text(" ".into()), Mods::NONE);
            press_on(rt, "create-snippet", Key::Text(" ".into()), Mods::NONE);
        },
        "composer-plus",
    ),
    case(
        "forward",
        |rt| {
            press(rt, Key::Up, Mods::SHIFT);
            press(rt, Key::Text("f".into()), Mods::NONE);
            settle(rt);
        },
        MESSAGE,
    ),
    case(
        "group",
        |rt| {
            wait(rt, "a message", |s| !s.view_state().messages.is_empty());
            rt.state.edit_view(|v| {
                let m = v.messages.last_mut().expect("a message");
                std::sync::Arc::make_mut(m).spans = vec![Span::GroupMention {
                    id: "SDEMODSN".into(),
                    name: "design".into(),
                    is_self: true,
                    style: Default::default(),
                }];
            });
            rt.invalidate();
            settle(rt);
            click(rt, &slack_core::group_link("SDEMODSN"));
            wait(rt, "the group", |s| s.view_state().group.is_some());
        },
        "composer-input",
    ),
    case(
        "sign out",
        |rt| {
            press_on(rt, "rail-self", Key::Text(" ".into()), Mods::NONE);
            press_on(
                rt,
                "profile-menu-signout",
                Key::Text(" ".into()),
                Mods::NONE,
            );
        },
        "rail-self",
    ),
    case(
        "profile edit",
        |rt| {
            press_on(rt, "rail-self", Key::Text(" ".into()), Mods::NONE);
            press_on(
                rt,
                "profile-menu-profile",
                Key::Text(" ".into()),
                Mods::NONE,
            );
            wait(rt, "your profile", |s| {
                let p = s.view_state().full_profile.as_ref();
                p.is_some_and(|p| p.load == Loadable::Ready(()) && !p.fields.is_empty())
            });
            press_on(rt, "full-profile-edit", Key::Text(" ".into()), Mods::NONE);
        },
        "full-profile-edit",
    ),
    case(
        "image viewer",
        |rt| {
            design(rt);
            press_on(rt, PREVIEW, Key::Text(" ".into()), Mods::NONE);
        },
        PREVIEW,
    ),
    case(
        "delete file",
        |rt| {
            design(rt);
            press_on(rt, PREVIEW, Key::Text(" ".into()), Mods::NONE);
            press_on(rt, "viewer-more", Key::Text(" ".into()), Mods::NONE);
            press_on(rt, "viewer-menu-delete", Key::Text(" ".into()), Mods::NONE);
        },
        "viewer-more",
    )
    .over(1),
    case(
        "edit a waiting file",
        |rt| {
            let dir = tempfile::tempdir().expect("a folder");
            let path = dir.path().join("notes.txt");
            std::fs::write(&path, "notes").expect("a file");
            click(rt, "composer-input");
            shortcut(rt, 'o');
            rt.resolve_file_dialog_files(Some(vec![path]))
                .expect("a file dialog");
            settle(rt);
            wait(rt, "the upload", |s| {
                let mut files = s.view_state().pending_files.values();
                files.any(|p| p.files.iter().any(|f| f.can_edit))
            });
            settle(rt);
            let edit = rt.elements().into_iter().find_map(|e| {
                let key = e.key?;
                key.starts_with("pending-edit-").then_some(key)
            });
            press_on(rt, &edit.expect("Edit"), Key::Text(" ".into()), Mods::NONE);
        },
        "pending-edit-*",
    ),
];

/// Yours, in #design.
const PREVIEW: &str = "preview-open-FDEMO270I";
/// The newest message, focused: no element has the keys then.
const MESSAGE: &str = "the newest message";

/// #design with the message of [`PREVIEW`] in view.
fn design(rt: &mut Runtime<State>) {
    rt.state.open_channel("CDEMODSN");
    wait(rt, "#design", |s| {
        let rows = &s.view_state().messages;
        rows.iter()
            .any(|m| m.files.iter().any(|f| f.id == "FDEMO270I"))
    });
    let rows = &rt.state.view_state().messages;
    let row = rows
        .iter()
        .find(|m| m.files.iter().any(|f| f.id == "FDEMO270I"));
    let ts = row.expect("yours").ts.clone();
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle(rt);
}

fn dialogs(rt: &Runtime<State>) -> usize {
    (rt.elements().into_iter())
        .filter(|e| matches!(e.role, "dialog" | "alertdialog") && !e.exiting)
        .count()
}

/// Draws what core publishes until `done`, for 20 s at most: core opens and closes some dialogs
/// on its own thread. The caller checks what it then finds.
fn draw_until(rt: &mut Runtime<State>, done: impl Fn(&Runtime<State>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(rt) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
        rt.invalidate();
        settle(rt);
    }
}

/// Whether the keyboard is where `c` puts it back.
fn is_back(rt: &Runtime<State>, c: &Case) -> bool {
    let key = focused_key(rt);
    match c.back {
        MESSAGE => {
            let newest = rt.state.view_state().messages.last();
            let focused = rt.state.focused_message();
            key.is_none() && focused == newest.map(|m| m.ts.as_str())
        }
        back => match back.strip_suffix('*') {
            Some(start) => key.as_deref().is_some_and(|k| k.starts_with(start)),
            None => key.as_deref() == Some(back),
        },
    }
}

#[test]
fn esc_closes_each_dialog_and_gives_focus_back() {
    let mut wrong = Vec::new();
    for c in CASES {
        let mut rt = demo_runtime_keys();
        rt.poll = Some(ui::poll);
        (c.open)(&mut rt);
        draw_until(&mut rt, |rt| dialogs(rt) > c.left);
        let open = dialogs(&rt);
        assert!(open > 0, "{}: no dialog opened", c.name);
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        rt.state.refresh();
        rt.invalidate();
        settle(&mut rt);
        draw_until(&mut rt, |rt| dialogs(rt) == c.left && is_back(rt, c));
        let at = (dialogs(&rt), focused_key(&rt));
        if at.0 != c.left || !is_back(&rt, c) {
            wrong.push((c.name, open, at));
        }
    }
    assert!(
        wrong.is_empty(),
        "(dialog, open before, (left, focus)): {wrong:#?}"
    );
}

#[test]
fn focus_does_not_go_back_to_a_button_the_dialog_left_disabled() {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    support::wait_synced(&mut rt);
    // Enough people that "@channel" asks.
    let id = support::channel(&rt);
    let mut view = rt.state.view_state().clone();
    view.audiences.get_mut(&id).expect("a channel").members = 12;
    rt.state.publish_view(std::sync::Arc::new(view));
    rt.invalidate();
    settle(&mut rt);
    support::type_text(&mut rt, "@channel");
    press(&mut rt, Key::Enter, Mods::NONE);
    support::type_text(&mut rt, "now");
    press_on(&mut rt, "composer-send", Key::Text(" ".into()), Mods::NONE);
    assert!(dialogs(&rt) > 0, "no confirmation");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    rt.state.refresh();
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(dialogs(&rt), 0);
    support::type_text(&mut rt, "after");
    assert_eq!(rt.state.composer_text(), "after");
}
