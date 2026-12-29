//! The GIF picker: opened from the emoji picker's tab, the "+" menu and `/gif`; a picked GIF waits
//! in the composer and goes with Send. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{FileClass, GifStatus, PendingFileRow, PendingStrip, composer_key};
use std::{collections::HashMap, sync::Arc};
use support::{
    channel, demo_runtime, focused_key, has_key, has_text, hover, press, settle, type_text, wait,
};

/// The demo once its sync has read that the workspace has GIFs on.
fn gif_runtime() -> Runtime<State> {
    let mut rt = demo_runtime();
    wait(&mut rt, "the GIF pref", |s| s.view_state().gifs_allowed);
    rt
}

fn results(rt: &mut Runtime<State>, query: &str) {
    wait(rt, "the GIFs", |s| {
        s.view_state()
            .gifs
            .as_ref()
            .is_some_and(|g| g.query == query && g.status == GifStatus::Ready)
    });
    settle(rt);
}

fn pending(s: &State) -> usize {
    let strips = &s.view_state().pending_files;
    strips.values().map(|p| p.gifs.len()).sum()
}

#[test]
fn a_gif_is_searched_picked_and_sent() {
    let mut rt = gif_runtime();
    rt.click("composer-emoji");
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("emoji-search"));
    rt.click("picker-kind-gifs");
    rt.frame(1.0 / 60.0);
    let fading = |rt: &Runtime<State>, k: &str| {
        let mut all = rt.elements().into_iter();
        all.any(|e| e.key.as_deref() == Some(k) && e.exiting)
    };
    assert!(fading(&rt, "picker-emoji"), "the emoji fade out");
    results(&mut rt, "");
    assert_eq!(focused_key(&rt).as_deref(), Some("gif-search"));
    assert!(has_key(&rt, "gif-tile-0"));
    assert!(!has_key(&rt, "emoji-grid"));

    type_text(&mut rt, "nothing like it");
    results(&mut rt, "nothing like it");
    assert!(has_text(&rt, "No GIFs to show"));
    // The wake the app gets for an answer; `results` took it without one.
    rt.update(|s, tx| s.wake_refresh(tx, false));
    assert_eq!(rt.state.list_said(), Some("No GIFs to show"));
    rt.click("gif-note-button");
    results(&mut rt, "");
    type_text(&mut rt, "clap");
    results(&mut rt, "clap");

    // Down takes the first GIF, Right the next one, the focus staying in the field.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Right, Mods::NONE);
    assert_eq!(focused_key(&rt).as_deref(), Some("gif-search"));
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the GIF in the strip", |s| pending(s) == 1);
    settle(&mut rt);
    assert!(!has_key(&rt, "emoji-picker"));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));

    let before = rt.state.view_state().messages.len();
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the message", |s| {
        let v = s.view_state();
        pending(s) == 0
            && v.messages.len() == before + 1
            && v.messages.last().is_some_and(|m| m.local_id.is_none())
    });
    let sent = rt.state.view_state().messages.last().unwrap().clone();
    let picture = sent.attachments[0].picture.as_ref().expect("a picture");
    assert_eq!(picture.title_text().as_deref(), Some("GIF"));
    assert_eq!(picture.alt.as_deref(), Some("slow clap"));
}

#[test]
fn the_plus_menu_and_slash_gif_open_the_picker() {
    let mut rt = gif_runtime();
    rt.click("composer-plus");
    settle(&mut rt);
    rt.click("attach-gif");
    results(&mut rt, "");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "emoji-picker"));

    type_text(&mut rt, "/gif party ");
    press(&mut rt, Key::Enter, Mods::NONE);
    results(&mut rt, "party");
    assert!(has_key(&rt, "gif-tile-0"));
    assert_eq!(focused_key(&rt).as_deref(), Some("gif-search"));

    // With a GIF waiting `/gif` still runs, and the GIF stays.
    rt.click("gif-tile-0");
    wait(&mut rt, "the GIF in the strip", |s| pending(s) == 1);
    settle(&mut rt);
    let before = rt.state.view_state().messages.len();
    type_text(&mut rt, "/gif clap ");
    press(&mut rt, Key::Enter, Mods::NONE);
    results(&mut rt, "clap");
    assert!(has_key(&rt, "gif-tile-0"));
    assert_eq!(pending(&rt.state), 1);
    assert_eq!(rt.state.view_state().messages.len(), before);
}

#[test]
fn a_reactions_picker_has_no_gifs() {
    let mut rt = gif_runtime();
    rt.click("composer-emoji");
    settle(&mut rt);
    assert!(has_key(&rt, "picker-kinds"));
    press(&mut rt, Key::Escape, Mods::NONE);
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    hover(&mut rt, &ts);
    settle(&mut rt);
    rt.click(&format!("react-{ts}"));
    settle(&mut rt);
    assert!(has_key(&rt, "emoji-picker"));
    assert!(!has_key(&rt, "picker-kinds"));
}

#[test]
fn enter_picks_the_first_gif() {
    let mut rt = gif_runtime();
    rt.click("composer-emoji");
    settle(&mut rt);
    rt.click("picker-kind-gifs");
    type_text(&mut rt, "clap");
    // Nothing is found yet.
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(has_key(&rt, "emoji-picker"));
    results(&mut rt, "clap");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the GIF in the strip", |s| pending(s) == 1);
    settle(&mut rt);
    assert!(!has_key(&rt, "emoji-picker"));
}

#[test]
fn gifs_are_not_offered_when_off_or_next_to_files() {
    let mut rt = gif_runtime();
    let key = composer_key(&channel(&rt), None);
    let file = PendingFileRow {
        local_id: 1,
        name: "a.pdf".into(),
        title: "a.pdf".into(),
        alt: None,
        size_label: "12 KB".into(),
        kind_label: "PDF".into(),
        class: FileClass::Pdf,
        preview: None,
        progress: None,
        failed: None,
        completing: false,
        can_edit: true,
        can_describe: false,
        can_move: false,
    };
    let strip = PendingStrip {
        files: vec![file],
        gifs: Vec::new(),
        sending: false,
        can_send_files: true,
    };
    rt.state.edit_view(|v| {
        v.pending_files = Arc::new(HashMap::from([(key, strip)]));
    });
    settle(&mut rt);
    rt.click("composer-plus");
    settle(&mut rt);
    rt.click("attach-gif");
    settle(&mut rt);
    assert!(rt.state.menu_open(), "disabled next to a file");
    press(&mut rt, Key::Escape, Mods::NONE);

    rt.state.edit_view(|v| v.gifs_allowed = false);
    settle(&mut rt);
    rt.click("composer-plus");
    settle(&mut rt);
    assert!(has_key(&rt, "upload-computer") && !has_key(&rt, "attach-gif"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    rt.click("composer-emoji");
    settle(&mut rt);
    assert!(has_key(&rt, "emoji-picker") && !has_key(&rt, "picker-kinds"));
}
