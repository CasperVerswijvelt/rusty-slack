//! The "Add emoji" scenes: the picker's footer, the dialog empty, filled, with an error and as
//! an alias, and in a small window.

use super::shell::{sections_ready, wait};
use super::type_text;
use rune::{ImageCache, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;
use std::path::PathBuf;
use std::sync::Arc;

fn frames(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// The picker of the open conversation's message box.
fn picker(rt: &mut Runtime<State>) {
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    sections_ready(rt);
    // The first view is the cache's, before the core says what it can do.
    wait(rt, "the first sync", |s| {
        let v = s.view_state();
        v.emoji_add.available && !v.messages.is_empty()
    });
    frames(rt);
    rt.click("composer-emoji");
    frames(rt);
}

/// Waits for the previews to decode.
fn pictures(rt: &mut Runtime<State>) {
    for _ in 0..3 {
        frames(rt);
        wait(rt, "the pictures", |s| s.images_settled());
    }
}

pub fn footer(rt: &mut Runtime<State>) {
    picker(rt);
    let cell = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("emoji-grinning"))
        .expect("a cell");
    rt.pointer_move(cell.rect[0] + 4.0, cell.rect[1] + 4.0);
    pictures(rt);
}

pub fn empty(rt: &mut Runtime<State>) {
    picker(rt);
    rt.click("picker-add-emoji");
    frames(rt);
}

fn choose(rt: &mut Runtime<State>, path: PathBuf) {
    rt.click("emoji-add-file");
    frames(rt);
    rt.resolve_file_dialog(Some(path)).expect("a file dialog");
    frames(rt);
    wait(rt, "the file", |s| {
        let v = &s.view_state().emoji_add;
        v.picture.is_some() || v.picture_problem.is_some()
    });
    pictures(rt);
}

fn picture() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/tray-unread.png"
    ))
}

pub fn filled(rt: &mut Runtime<State>) {
    empty(rt);
    choose(rt, picture());
    type_text(rt, "party-cat");
    frames(rt);
}

pub fn error(rt: &mut Runtime<State>) {
    empty(rt);
    let large = std::env::temp_dir().join(format!("emoji-scene-{}.png", std::process::id()));
    std::fs::write(&large, vec![0; 129 * 1024]).unwrap();
    choose(rt, large);
    type_text(rt, "demo-dance");
    frames(rt);
}

pub fn alias(rt: &mut Runtime<State>) {
    empty(rt);
    rt.click("emoji-add-alias");
    frames(rt);
    rt.click("emoji-add-choose");
    frames(rt);
    type_text(rt, "rocket");
    frames(rt);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::NONE,
    });
    frames(rt);
    type_text(rt, "liftoff");
    pictures(rt);
}

pub fn small(rt: &mut Runtime<State>) {
    rt.set_viewport(slack_core::MIN_WINDOW, 1.0);
    rt.frame(1.0 / 60.0);
    filled(rt);
}
