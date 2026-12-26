//! Preferences > Messages > "Show link previews" and "Show file and picture previews". Headless,
//! on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{AttachmentKind, Settings};
use support::{demo_runtime_keys, has_key, info, press, settle, step, wait};

const LINKS: &str = "CDEMOLNK";
const DESIGN: &str = "CDEMODSN";

fn open(rt: &mut Runtime<State>, channel: &str) {
    rt.click(channel);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(channel)
    });
    settle(rt);
}

/// A press that does not settle first: `Runtime::click` does, and a list scrolled up would glide
/// home.
fn tap(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    step(rt, 1.0 / 60.0);
}

/// Flips switch `key` and closes Preferences again.
fn flip(rt: &mut Runtime<State>, key: &'static str) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    tap(rt, "prefs-nav-messages");
    settle(rt);
    rt.update(|_, tx| tx.scroll_into_view(key));
    settle(rt);
    tap(rt, key);
    settle(rt);
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

/// The newest picture of the open channel: its message's ts and the file's id.
fn picture(rt: &Runtime<State>) -> (String, String) {
    let messages = &rt.state.view_state().messages;
    let found = messages.iter().rev().find_map(|m| {
        let f = m.files.iter().find(|f| f.preview.is_some())?;
        Some((m.ts.clone(), f.id.clone()))
    });
    found.expect("a picture")
}

#[test]
fn link_previews_go_and_come_back_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let mut rt = demo_runtime_keys();
    rt.state.set_settings_dir(tmp.path().to_path_buf());
    open(&mut rt, LINKS);
    let messages = &rt.state.view_state().messages;
    let title = messages.iter().rev().find_map(|m| {
        let a = m
            .attachments
            .iter()
            .find(|a| a.kind == AttachmentKind::Unfurl && a.title.is_some())?;
        Some(format!("title-{}-{}", m.ts, a.id))
    });
    let title = title.expect("a link preview");
    assert!(has_key(&rt, &title));

    flip(&mut rt, "prefs-link-previews");
    assert!(!has_key(&rt, &title), "applied to what is open");
    assert!(!Settings::load(tmp.path()).link_previews, "saved");
    flip(&mut rt, "prefs-link-previews");
    assert!(has_key(&rt, &title));
}

#[test]
fn with_file_previews_off_a_picture_is_a_card_that_opens_it() {
    let tmp = tempfile::tempdir().unwrap();
    let mut rt = demo_runtime_keys();
    rt.state.set_settings_dir(tmp.path().to_path_buf());
    open(&mut rt, DESIGN);
    let (ts, id) = picture(&rt);
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle(&mut rt);
    let (preview, card) = (format!("preview-{id}"), format!("file-open-{id}"));
    assert!(has_key(&rt, &preview) && !has_key(&rt, &card));
    let image = format!("preview-open-{id}");
    let label = info(&rt, &image).unwrap().label;
    let sides = |rt: &Runtime<State>| (has_key(rt, "viewer-prev"), has_key(rt, "viewer-next"));
    rt.click(&image);
    settle(&mut rt);
    let steps = sides(&rt);
    assert_eq!(steps, (true, true), "the conversation's pictures");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

    flip(&mut rt, "prefs-file-previews");
    assert!(!has_key(&rt, &preview), "applied to what is open");
    assert!(!Settings::load(tmp.path()).file_previews, "saved");
    rt.update({
        let card = card.clone();
        move |_, tx| tx.scroll_into_view(card)
    });
    settle(&mut rt);
    assert_eq!(info(&rt, &card).unwrap().label, label, "the same name");
    rt.click(&card);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(id.as_str()));
    assert_eq!(sides(&rt), steps, "it steps as from the picture");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(support::focused_key(&rt).as_deref(), Some(card.as_str()));
}

#[test]
fn a_picture_that_is_not_drawn_is_not_downloaded() {
    let tmp = tempfile::tempdir().unwrap();
    let mut rt = demo_runtime_keys();
    rt.state.set_settings_dir(tmp.path().to_path_buf());
    flip(&mut rt, "prefs-file-previews");
    open(&mut rt, DESIGN);
    let messages = &rt.state.view_state().messages;
    let keys: Vec<_> = messages
        .iter()
        .flat_map(|m| m.files.iter())
        .filter_map(|f| f.preview.as_ref().map(|p| p.key.clone()))
        .collect();
    assert!(!keys.is_empty());
    let asked = rt.state.media_requests();
    assert!(!keys.iter().any(|k| asked.contains(k)));
}

/// The first message line of the list whose top is in sight.
fn top(rt: &Runtime<State>) -> (String, f32) {
    let list = info(rt, "message-list").expect("the list");
    let inside = format!("{}/", list.path);
    let row = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside) && e.rect[1] >= list.rect[1])
        .filter(|e| e.key.as_ref().is_some_and(|k| k.starts_with("line-")))
        .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .expect("a row that shows");
    (row.key.unwrap(), row.rect[1])
}

#[test]
fn the_top_message_stays_when_previews_go_off() {
    let tmp = tempfile::tempdir().unwrap();
    let mut rt = demo_runtime_keys();
    rt.state.set_settings_dir(tmp.path().to_path_buf());
    open(&mut rt, DESIGN);
    rt.set_viewport((1200.0, 420.0), 1.0);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    let r = info(&rt, "message-list").expect("the list").rect;
    rt.wheel(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 900.0);
    settle(&mut rt);
    let max = rt.scroll_max_f64("message-list").expect("it scrolls").1;
    assert!(max - rt.scroll_offset_f64("message-list").unwrap().1 > 50.0);
    let (line, at) = top(&rt);

    flip(&mut rt, "prefs-file-previews");
    let now = info(&rt, &line).expect("the same message").rect[1];
    assert!((now - at).abs() <= 1.0, "{at} to {now}");
}
