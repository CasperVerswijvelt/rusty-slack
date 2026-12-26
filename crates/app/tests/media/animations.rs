//! Preferences > Messages > "Automatically play animations". Headless, on demo data (a GIF ends
//! #links, `:demo-dance:` is a reaction in #design).

use crate::support;
use rune::{ImageCache, Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{MediaKey, Settings};
use std::sync::Arc;
use support::{demo_runtime_keys, hover, pointer_away, press, settle, wait};

fn runtime() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    rt
}

/// Draws until every picture asked for has landed and is drawn.
fn land(rt: &mut Runtime<State>) {
    for _ in 0..3 {
        settle(rt);
        wait(rt, "the pictures", State::images_settled);
    }
    settle(rt);
}

fn open(rt: &mut Runtime<State>, channel: &str) {
    rt.click(channel);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(channel)
    });
    land(rt);
}

/// Flips the switch and closes Preferences again.
fn flip(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    rt.click("prefs-nav-messages");
    settle(rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-animations"));
    settle(rt);
    rt.click("prefs-animations");
    settle(rt);
    press(rt, Key::Escape, Mods::NONE);
    land(rt);
}

/// What is held of `key`: whether the full decode, and the first-frame one, are animated.
fn held(rt: &Runtime<State>, key: &MediaKey) -> (Option<bool>, Option<bool>) {
    rt.state.image_variants(key)
}

/// Whether the picture a message draws of `key` moves.
fn moves(rt: &Runtime<State>, key: &MediaKey) -> bool {
    rt.state.message_picture_moves(key).expect("decoded")
}

#[test]
fn a_still_gif_has_no_frames_until_the_pointer_is_on_it_and_switching_applies_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let mut rt = runtime();
    rt.state.set_settings_dir(dir.clone());
    open(&mut rt, "CDEMOLNK");
    let m = rt.state.view_state().messages.last().unwrap().clone();
    let gif = m.attachments[0].picture.as_ref().unwrap();
    let key = gif.preview.key.clone();
    let image = format!("preview-pic-{}-a1", m.ts);
    assert_eq!(held(&rt, &key), (Some(true), None));

    flip(&mut rt);
    assert_eq!(Settings::load(&dir).play_animations, Some(false), "saved");
    // The message asked for the first frame alone, and the animation's frames are dropped.
    assert_eq!(held(&rt, &key), (None, Some(false)));
    assert!(!moves(&rt, &key));

    hover(&mut rt, &image);
    land(&mut rt);
    assert!(moves(&rt, &key), "plays under the pointer");
    pointer_away(&mut rt);
    land(&mut rt);
    assert!(!moves(&rt, &key), "still again");

    // The large view plays.
    rt.click(&format!("preview-open-pic-{}-a1", m.ts));
    land(&mut rt);
    assert_eq!(held(&rt, &key).0, Some(true));
    press(&mut rt, Key::Escape, Mods::NONE);
    land(&mut rt);

    flip(&mut rt);
    assert_eq!(held(&rt, &key), (Some(true), None));
    assert!(moves(&rt, &key));
}

#[test]
fn off_stills_custom_emoji_and_gif_picker_tiles_play_on_hover() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let mut rt = runtime();
    rt.state.set_settings_dir(dir);
    flip(&mut rt);
    open(&mut rt, "CDEMODSN");
    let dance = rt
        .state
        .view_state()
        .messages
        .iter()
        .flat_map(|m| &m.reactions)
        .find_map(|r| r.emoji.custom.clone())
        .expect("a custom reaction");
    rt.update(|_, tx| tx.scroll_to_bottom("messages"));
    land(&mut rt);
    assert_eq!(held(&rt, &dance), (None, Some(false)));

    wait(&mut rt, "the GIF pref", |s| s.view_state().gifs_allowed);
    rt.click("composer-emoji");
    settle(&mut rt);
    rt.click("picker-kind-gifs");
    wait(&mut rt, "the GIFs", |s| {
        s.view_state()
            .gifs
            .as_ref()
            .is_some_and(|g| !g.tiles.is_empty())
    });
    land(&mut rt);
    let tile = rt.state.view_state().gifs.as_ref().unwrap().tiles[0]
        .picture
        .clone();
    assert!(!moves(&rt, &tile));
    hover(&mut rt, "gif-tile-0");
    land(&mut rt);
    assert!(moves(&rt, &tile), "plays under the pointer");
}

#[test]
fn with_reduce_motion_pictures_stand_until_the_person_chooses_otherwise() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let mut rt = runtime();
    rt.state.set_settings_dir(dir.clone());
    open(&mut rt, "CDEMOLNK");
    let m = rt.state.view_state().messages.last().unwrap().clone();
    let gif = m.attachments[0].picture.as_ref().unwrap();
    let key = gif.preview.key.clone();
    assert!(moves(&rt, &key));

    rt.set_system_reduced_motion(true);
    land(&mut rt);
    assert_eq!(held(&rt, &key), (None, Some(false)));
    assert!(!moves(&rt, &key));
    rt.set_system_reduced_motion(false);
    land(&mut rt);
    assert!(moves(&rt, &key), "not chosen: follows the system");

    rt.set_system_reduced_motion(true);
    land(&mut rt);
    flip(&mut rt);
    assert!(moves(&rt, &key), "chosen on under Reduce Motion");
    rt.set_system_reduced_motion(false);
    land(&mut rt);
    flip(&mut rt);
    rt.set_system_reduced_motion(true);
    land(&mut rt);
    assert!(!moves(&rt, &key), "chosen off stays off");
}
