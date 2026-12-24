//! The sidebar's section emoji and arranging menus (sidebar-arrange T3).

use super::shell::{hover_key, right_click, sections_ready, wait};
use super::type_text;
use rune::{ImageCache, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;
use std::sync::Arc;

const PROJECTS: &str = "section-header-LDEMOPROJ";

fn open_rename(rt: &mut Runtime<State>) {
    right_click(rt, PROJECTS);
    rt.click("section-menu-rename");
    rt.frame(1.0 / 60.0);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

/// Projects with a standard emoji and Starred's icon beside it for comparison.
fn with_emoji(rt: &mut Runtime<State>, emoji: &'static str) {
    sections_ready(rt);
    wait(rt, "custom emoji", |s| {
        !s.view_state().custom_emoji.is_empty()
    });
    open_rename(rt);
    rt.click("form-emoji");
    rt.frame(1.0 / 60.0);
    type_text(rt, emoji);
    press(rt, Key::Enter);
    rt.click("form-submit");
    rt.frame(1.0 / 60.0);
    wait(rt, "the emoji", move |s| {
        let sections = &s.view_state().sections;
        sections.iter().any(|x| x.emoji.as_deref() == Some(emoji))
    });
    // A custom image decodes off the frame.
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
}

pub fn emoji(rt: &mut Runtime<State>) {
    with_emoji(rt, "books");
}

pub fn custom_emoji(rt: &mut Runtime<State>) {
    // Snap runtimes have no image cache of their own.
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    with_emoji(rt, "demo-dance");
}

pub fn header_sort(rt: &mut Runtime<State>) {
    with_emoji(rt, "books");
    right_click(rt, PROJECTS);
    hover_key(rt, "section-menu-sort");
}

pub fn manage_sort(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.click("sidebar-manage");
    rt.frame(1.0 / 60.0);
    hover_key(rt, "manage-sort");
}

pub fn row_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "CDEMODSN");
    hover_key(rt, "row-menu-move");
}

pub fn rename(rt: &mut Runtime<State>) {
    with_emoji(rt, "books");
    open_rename(rt);
}
