//! The shortcut table (`slack_core::shortcuts`) against the app: app code matches chords only
//! through it, and the chords it lists as the toolkit's do their thing in a message box.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::shortcuts::{self, Action, BINDINGS, By, Platform, ToolkitAction};
use slack_core::{Command, Doc};
use std::path::{Path, PathBuf};
use support::{count, demo_runtime, demo_runtime_keys, focused_key, press, settle, type_text};

/// How code reads a chord off a key event itself.
const OWN_MATCHING: &[&str] = &[
    "is_command",
    "Key::Command",
    "primary(",
    ".cmd",
    "Mods::CMD",
];

/// Files that may, each with its reason.
const ALLOWED: &[(&str, &str)] = &[("ui/keys.rs", "turns a key event into a table chord")];

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The patterns of [`OWN_MATCHING`] in `src`'s code: comments and the test module aside.
fn own_matching(src: &str) -> Vec<String> {
    let src = src.replace("\r\n", "\n");
    let code = src.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
    code.lines()
        .map(|l| l.split("//").next().unwrap_or_default())
        .flat_map(|l| {
            OWN_MATCHING
                .iter()
                .filter(move |p| l.contains(**p))
                .map(move |p| format!("`{p}` in `{}`", l.trim()))
        })
        .collect()
}

#[test]
fn app_code_matches_chords_only_through_the_table() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rs_files(&src, &mut files);
    let mut problems = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let found = own_matching(&std::fs::read_to_string(&file).unwrap());
        match ALLOWED.iter().find(|(f, _)| *f == rel) {
            Some((f, reason)) => assert!(!found.is_empty(), "take {f} ({reason}) off ALLOWED"),
            None => problems.extend(found.iter().map(|p| format!("{rel}: {p}"))),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_rule_sees_a_chord_matched_by_hand() {
    assert!(!own_matching("if ev.is_command('k') && m.cmd {}").is_empty());
    assert!(own_matching("// ev.is_command('k')\n#[cfg(test)]\nmod tests { m.cmd }").is_empty());
}

/// Presses the chord the table shows for `action` on this platform.
fn chord(rt: &mut Runtime<State>, action: ToolkitAction) {
    let here = Platform::here();
    let chord = BINDINGS
        .iter()
        .find(|b| b.action == Action::Toolkit(action))
        .unwrap()
        .chords(here)[0];
    let down = |h| h == shortcuts::Held::Yes;
    let key = match chord.key {
        shortcuts::Key::Char(c) => Key::Command(c),
        shortcuts::Key::Enter => Key::Enter,
        shortcuts::Key::F(n) => Key::Function(n),
        other => panic!("no key event for {other:?}"),
    };
    let mods = Mods {
        cmd: down(chord.primary),
        shift: down(chord.shift),
        alt: down(chord.alt),
        ..Mods::NONE
    };
    press(rt, key, mods);
    settle(rt);
}

fn typed() -> Runtime<State> {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hello");
    rt
}

fn marked(action: ToolkitAction) -> Doc {
    let mut rt = typed();
    press(&mut rt, Key::Command('a'), Mods::CMD);
    chord(&mut rt, action);
    rt.state.composer_doc()
}

#[test]
fn each_toolkit_chord_does_its_thing_in_a_box() {
    use ToolkitAction as T;
    let plain = typed().state.composer_doc();
    let toolkit = BINDINGS.iter().filter(|b| b.by == By::Toolkit);
    for binding in toolkit {
        let Action::Toolkit(action) = binding.action else {
            panic!("{:?} is not the toolkit's", binding.action);
        };
        match action {
            T::Bold | T::Italic | T::Underline => assert_ne!(marked(action), plain, "{action:?}"),
            T::Undo | T::Redo => {
                let mut rt = typed();
                chord(&mut rt, T::Undo);
                assert_ne!(rt.state.composer_text(), "hello", "undo");
                if action == T::Redo {
                    chord(&mut rt, T::Redo);
                    assert_eq!(rt.state.composer_text(), "hello", "redo");
                }
            }
            T::NewLine => {
                let mut rt = typed();
                chord(&mut rt, action);
                type_text(&mut rt, "there");
                assert_eq!(rt.state.composer_text(), "hello\nthere");
            }
            T::Return => {
                let mut rt = typed();
                chord(&mut rt, action);
                let sent = count(&rt, |c| matches!(c, Command::SendDoc { .. }));
                assert_eq!(sent, 1, "Return sends");
            }
            // The system menu's: no headless run has one.
            T::CloseWindow | T::Quit => {}
            T::NextRegion | T::PreviousRegion => {
                // Shift+F6 from the box lands on a message with no real focus: only
                // `on_key` hears the way back.
                let mut rt = demo_runtime_keys();
                type_text(&mut rt, "hello");
                let before = focused_key(&rt);
                chord(&mut rt, action);
                assert_ne!(focused_key(&rt), before, "{action:?} moves the focus");
                let back = match action {
                    T::NextRegion => T::PreviousRegion,
                    _ => T::NextRegion,
                };
                chord(&mut rt, back);
                assert_eq!(focused_key(&rt), before, "{back:?} moves it back");
            }
            // Clicks, not chords: `read_keys.rs` and `sections.rs` test them.
            T::MarkUnreadClick | T::FoldAllClick => {}
            // A click too: `system/conversation_window.rs`.
            T::OpenWindowClick => {}
            // Keys on a focused row: tests/sidebar/arrows.rs.
            T::MoveList | T::FoldSection => {}
            // `pending_edit.rs` and `viewer/steps.rs`, with tests of their own.
            T::MoveFile | T::StepPicture => {}
        }
    }
}
