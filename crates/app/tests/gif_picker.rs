//! The GIF picker: opened from the emoji picker's tab, the "+" menu and `/gif`; a picked GIF waits
//! in the composer and goes with Send. Headless, on demo data.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::GifStatus;
use support::{
    demo_runtime, focused_key, has_key, has_text, hover, press, settle, type_text, wait,
};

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
    let mut rt = demo_runtime();
    rt.click("composer-emoji");
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("emoji-search"));
    rt.click("picker-kind-gifs");
    results(&mut rt, "");
    assert_eq!(focused_key(&rt).as_deref(), Some("gif-search"));
    assert!(has_key(&rt, "gif-tile-0"));
    assert!(!has_key(&rt, "emoji-grid"));

    type_text(&mut rt, "nothing like it");
    results(&mut rt, "nothing like it");
    assert!(has_text(&rt, "No GIFs to show"));
    rt.click("gif-note-button");
    results(&mut rt, "");
    type_text(&mut rt, "clap");
    results(&mut rt, "clap");

    rt.click("gif-tile-1");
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
    let mut rt = demo_runtime();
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
    let mut rt = demo_runtime();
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
