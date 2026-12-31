//! The channel browser's list, the pinned list and the GIFs fade from loading to content, unless the data
//! lands while the surface is still appearing (docs/motion.md). Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime, Tx};
use rusty_slack::ui::State;
use slack_core::GifStatus;
use support::{demo_state, has_key, launch, press, settle, step, wait_state};

/// Wakes the UI as core does, a frame at a time, until `loaded`. Returns the frames drawn since.
fn wake_until(rt: &mut Runtime<State>, loaded: impl Fn(&State) -> bool) {
    take_until(rt, loaded);
    step(rt, 0.02);
}

/// Wakes the UI as core does until `loaded`, drawing no frame.
fn take_until(rt: &mut Runtime<State>, loaded: impl Fn(&State) -> bool) {
    for _ in 0..2000 {
        rt.update(|s, tx| s.wake_refresh(tx, false));
        if loaded(&rt.state) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the data never came");
}

/// Wakes the UI as core does, at logical time `now`, until `loaded`: whether the commit that
/// brought the data asked to animate. A commit no input caused lands at once unless it does.
fn animated_arrival(rt: &mut Runtime<State>, now: f64, loaded: impl Fn(&State) -> bool) -> bool {
    for _ in 0..2000 {
        let mut tx = Tx::at(now);
        rt.state.wake_refresh(&mut tx, false);
        if loaded(&rt.state) {
            return tx.requested().animated();
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the data never came");
}

fn exiting(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && e.exiting)
}

/// The lowest opacity among the content rows whose key starts with `prefix`.
fn row_opacity(rt: &Runtime<State>, prefix: &str) -> f32 {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(prefix)))
        .map(|e| e.opacity)
        .fold(f32::MAX, f32::min)
}

fn browser_loading() -> Runtime<State> {
    let mut rt = launch(demo_state(), true);
    rt.core_mut().enable_motion_needs_cause();
    wait_state(&mut rt.state, "sections", |s| {
        s.view_state().sections_editable
    });
    press(
        &mut rt,
        Key::Command('l'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    assert!(
        has_key(&rt, "browser-loading"),
        "the placeholders show first"
    );
    rt
}

fn browser_loaded(s: &State) -> bool {
    s.view_state()
        .browser
        .as_ref()
        .is_some_and(|b| !b.loading && !b.rows.is_empty())
}

#[test]
fn channel_browser_list_fades_in_after_the_modal_appeared() {
    let mut rt = browser_loading();
    for _ in 0..10 {
        step(&mut rt, 0.05);
    }
    wake_until(&mut rt, browser_loaded);
    assert!(exiting(&rt, "browser-loading"), "the placeholders fade out");
    assert!(row_opacity(&rt, "browse-") < 1.0, "the rows fade in");
}

/// The saved list often lands within a frame of other news: that news keeps its motion.
#[test]
fn the_saved_list_landing_takes_no_fade_with_it() {
    let mut rt = browser_loading();
    for _ in 0..10 {
        step(&mut rt, 0.05);
    }
    take_until(&mut rt, browser_loaded);
    let mut view = rt.state.view_state().clone();
    view.saved_arrived = !view.saved_arrived;
    rt.update(|s, tx| s.wake_with(view, tx));
    step(&mut rt, 0.02);
    assert!(exiting(&rt, "browser-loading"), "the placeholders fade out");
}

#[test]
fn channel_browser_list_lands_with_the_modal() {
    let mut rt = browser_loading();
    assert!(!animated_arrival(&mut rt, 0.1, browser_loaded));
}

fn pins_loading() -> Runtime<State> {
    let mut rt = launch(demo_state(), true);
    rt.core_mut().enable_motion_needs_cause();
    wait_state(&mut rt.state, "sections", |s| {
        s.view_state().sections_editable
    });
    rt.click("CDEMOGEN");
    wait_state(&mut rt.state, "the channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some("CDEMOGEN") && !v.bookmarks.is_empty()
    });
    step(&mut rt, 0.02);
    rt.click("header-pins");
    assert!(has_key(&rt, "pins-loading"), "the note shows first");
    rt
}

fn pins_loaded(s: &State) -> bool {
    s.view_state()
        .pins
        .as_ref()
        .is_some_and(|p| !p.rows.is_empty())
}

#[test]
fn pinned_list_fades_in_after_the_popover_appeared() {
    let mut rt = pins_loading();
    for _ in 0..10 {
        step(&mut rt, 0.05);
    }
    wake_until(&mut rt, pins_loaded);
    assert!(exiting(&rt, "pins-loading"), "the note fades out");
    assert!(row_opacity(&rt, "pin-row-") < 1.0, "the rows fade in");
}

#[test]
fn pinned_list_lands_with_the_popover() {
    let mut rt = pins_loading();
    assert!(!animated_arrival(&mut rt, 0.1, pins_loaded));
}

/// How many elements still move a frame after a channel switch lands, with the pinned list
/// open or not.
fn moving_after_switch(pins_open: bool) -> usize {
    let mut rt = pins_loading();
    if pins_open {
        wake_until(&mut rt, pins_loaded);
    } else {
        rt.click("header-pins");
    }
    settle(&mut rt);
    rt.state.notification_clicked("CDEMORND", None);
    wake_until(&mut rt, |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    step(&mut rt, 1.0 / 60.0);
    let before = rects(&rt);
    step(&mut rt, 1.0 / 60.0);
    rects(&rt)
        .iter()
        .filter(|(k, r)| before.iter().any(|(k2, r2)| k2 == k && r2 != r))
        .count()
}

/// Closing the pins with the channel is no list swap: the message pane moves no more than it
/// does on any channel switch.
#[test]
fn switching_channel_with_the_pins_open_does_not_move_the_message_pane() {
    let (plain, pins) = (moving_after_switch(false), moving_after_switch(true));
    assert!(
        pins <= plain + 1,
        "{pins} elements still move with the pins open, {plain} without"
    );
}

fn rects(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    rt.elements()
        .iter()
        .enumerate()
        .map(|(i, e)| (format!("{i}{:?}", e.key), e.rect))
        .collect()
}

fn picker_loading() -> Runtime<State> {
    let mut rt = launch(demo_state(), true);
    rt.core_mut().enable_motion_needs_cause();
    wait_state(&mut rt.state, "the GIF pref", |s| {
        s.view_state().gifs_allowed
    });
    rt.click("composer-emoji");
    step(&mut rt, 1.0 / 60.0);
    rt
}

fn gifs_loaded(s: &State) -> bool {
    let gifs = s.view_state().gifs.as_ref();
    gifs.is_some_and(|g| g.status == GifStatus::Ready)
}

#[test]
fn emoji_picker_opens_with_its_content() {
    let rt = picker_loading();
    assert_eq!(row_opacity(&rt, "picker-emoji"), 1.0);
}

#[test]
fn gifs_fade_in_after_the_tiles_and_out_on_typing() {
    let mut rt = picker_loading();
    rt.click("picker-kind-gifs");
    for _ in 0..10 {
        step(&mut rt, 0.05);
    }
    wake_until(&mut rt, gifs_loaded);
    assert!(exiting(&rt, "gif-loading"), "the tiles fade out");
    assert!(row_opacity(&rt, "gif-grid-") < 1.0, "the GIFs fade in");
    settle(&mut rt);
    press(&mut rt, Key::Text("c".into()), Mods::NONE);
    step(&mut rt, 0.02);
    assert!(exiting(&rt, "gif-grid-"), "the GIFs fade out");
}
