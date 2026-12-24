//! The large view of a text file (D12): opening from a message and from the Files view,
//! scrolling, copying, closing and a failed load. Headless, on demo data.

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, LargeView, TextFilesCommand, TextLoad, TextView, ViewStatus};
use std::time::Instant;

mod support;
use support::{
    click, demo_runtime_keys, focused_key, has_key, has_text, info, press, settle, wait,
};

/// The demo's 10,000 line log and its 140 line snippet, both in the DM with Grace.
const LOG: &str = "FDEMOTEXT2";
const SNIPPET: &str = "FDEMOTEXT1";

fn ready(s: &State) -> bool {
    (s.view_state().text_view.as_ref()).is_some_and(|t| matches!(t.load, TextLoad::Ready(_)))
}

/// The DM with the text files open.
fn dm() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    click(&mut rt, "DDEMO2");
    wait(&mut rt, "the DM", |s| {
        s.view_state().selected.as_deref() == Some("DDEMO2") && !s.view_state().messages.is_empty()
    });
    rt
}

/// Presses the card of file `id` and waits for its text.
fn open(rt: &mut Runtime<State>, id: &str) {
    click(rt, &format!("file-open-{id}"));
    wait(rt, "the text", ready);
}

fn texts(rt: &Runtime<State>) -> Vec<TextFilesCommand> {
    (rt.state.sent_commands().iter())
        .filter_map(|c| match c {
            Command::TextFiles(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

fn rows_built(rt: &Runtime<State>) -> usize {
    (rt.elements().iter())
        .filter(|e| (e.key.as_deref()).is_some_and(|k| k.starts_with("text-row-")))
        .count()
}

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

/// What the last copy put on the clipboard.
fn copied(rt: &mut Runtime<State>) -> String {
    rt.frame(1.0 / 60.0);
    rt.take_copy_request().expect("a copy").to_string()
}

#[test]
fn a_card_opens_the_large_view_and_closing_returns_the_focus() {
    let mut rt = dm();
    open(&mut rt, LOG);
    assert_eq!(rt.state.viewer_file(), Some(LOG));
    assert!(matches!(
        &texts(&rt)[..],
        [TextFilesCommand::Open { file_id, message: Some((channel, _)) }]
            if file_id == LOG && channel == "DDEMO2"
    ));
    for key in [
        "viewer-header",
        "viewer-copy-all",
        "viewer-download",
        "viewer-more",
    ] {
        assert!(has_key(&rt, key), "{key}");
    }
    assert!(!has_key(&rt, "viewer-zoom-in") && !has_key(&rt, "viewer-rotate"));
    key(&mut rt, Key::Escape);
    assert_eq!(rt.state.viewer_file(), None);
    assert_eq!(texts(&rt).last(), Some(&TextFilesCommand::Close));
    assert_eq!(focused_key(&rt), Some(format!("file-open-{LOG}")));
}

#[test]
fn a_row_of_the_files_view_opens_it() {
    let mut rt = demo_runtime_keys();
    click(&mut rt, "rail-tile-Files");
    wait(&mut rt, "files", |s| {
        (s.view_state().view.as_ref()).is_some_and(|d| d.state == ViewStatus::Ready)
    });
    let snippet = (rt.state.view_state().view.as_ref())
        .and_then(|d| d.files())
        .and_then(|f| f.iter().find(|f| f.large == Some(LargeView::Text)))
        .expect("a text file in the list")
        .id
        .clone();
    let row = format!("file-row-{snippet}");
    click(&mut rt, &row);
    wait(&mut rt, "the text", ready);
    assert_eq!(
        texts(&rt),
        [TextFilesCommand::Open {
            file_id: snippet,
            message: None,
        }]
    );
    assert!(has_key(&rt, "text-row-0"));
    key(&mut rt, Key::Escape);
    assert_eq!(texts(&rt).last(), Some(&TextFilesCommand::Close));
    assert_eq!(focused_key(&rt), Some(row));
}

#[test]
fn only_the_rows_in_sight_are_built_from_end_to_end() {
    let mut rt = dm();
    let start = Instant::now();
    open(&mut rt, LOG);
    eprintln!("10,000 lines open and settled in {:?}", start.elapsed());
    let built = rows_built(&rt);
    assert!(built > 10 && built < 200, "{built}");
    assert!(has_key(&rt, "text-row-0") && !has_key(&rt, "text-row-9999"));
    key(&mut rt, Key::End);
    assert!(has_key(&rt, "text-row-9999") && !has_key(&rt, "text-row-0"));
    assert!(rows_built(&rt) < 200);
    key(&mut rt, Key::Home);
    assert!(has_key(&rt, "text-row-0") && !has_key(&rt, "text-row-9999"));
}

#[test]
fn the_keys_and_the_wheel_scroll_and_nothing_zooms() {
    let mut rt = dm();
    open(&mut rt, LOG);
    let top = |rt: &Runtime<State>| info(rt, "text-row-30").map(|e| e.rect[1]);
    let size = |rt: &Runtime<State>| info(rt, "text-row-30").map(|e| e.rect[3]);
    let (at, high) = (top(&rt).expect("row 30"), size(&rt));
    key(&mut rt, Key::Down);
    let down = top(&rt).expect("row 30");
    assert!(down < at, "{down} {at}");
    key(&mut rt, Key::Up);
    assert_eq!(top(&rt), Some(at));
    key(&mut rt, Key::PageDown);
    assert!(top(&rt).is_none_or(|y| y < down));
    key(&mut rt, Key::PageUp);
    assert_eq!(top(&rt), Some(at));
    rt.wheel_xy(600.0, 400.0, 0.0, -90.0);
    settle(&mut rt);
    assert_ne!(top(&rt), Some(at));
    assert_eq!(size(&rt), high);
}

#[test]
fn a_selection_copies_across_rows_without_the_numbers() {
    let mut rt = dm();
    open(&mut rt, SNIPPET);
    let from = info(&rt, "text-line-0").expect("line 1").rect;
    // The first line wraps: its row is taller.
    assert!(from[3] > 1.5 * info(&rt, "text-line-1").expect("line 2").rect[3]);
    let to = info(&rt, "text-line-1").expect("line 2").rect;
    let (x, y) = (from[0] + 1.0, from[1] + to[3] / 2.0);
    let (ex, ey) = (to[0] + to[2] - 1.0, to[1] + to[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(ex, ey);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(ex, ey);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(SNIPPET));
    press(&mut rt, Key::Command('c'), Mods::CMD);
    let copy = copied(&mut rt);
    let (first, second) = copy.split_once('\n').expect("two lines");
    assert!(first.starts_with("# Rolls") && first.ends_with("as they were."));
    assert_eq!(second, "import time");
    // Everything, also the rows never built.
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Command('c'), Mods::CMD);
    let all = copied(&mut rt);
    assert_eq!(all.lines().count(), 140);
    assert!(
        all.starts_with("# Rolls") && all.ends_with("step=140)"),
        "{all}"
    );
}

#[test]
fn copy_all_takes_the_whole_file() {
    let mut rt = dm();
    open(&mut rt, LOG);
    click(&mut rt, "viewer-copy-all");
    let all = copied(&mut rt);
    assert_eq!(all.lines().count(), 10_000);
    assert!(all.starts_with("00001 INFO"));
}

#[test]
fn a_press_in_the_panel_keeps_it_open_and_one_outside_closes() {
    let mut rt = dm();
    open(&mut rt, SNIPPET);
    click(&mut rt, "text-line-2");
    click(&mut rt, "viewer-text");
    click(&mut rt, "viewer-header");
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(SNIPPET));
    rt.pointer_move(8.0, 400.0);
    rt.pointer_down(8.0, 400.0);
    rt.pointer_up(8.0, 400.0);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), None);
    assert_eq!(texts(&rt).last(), Some(&TextFilesCommand::Close));
}

#[test]
fn a_failed_load_offers_retry_and_download() {
    let mut rt = dm();
    open(&mut rt, SNIPPET);
    rt.state.edit_view(|v| {
        v.text_view = Some(TextView {
            file_id: SNIPPET.into(),
            name: "rollout.py".into(),
            load: TextLoad::Failed("Couldn't load the file".into()),
            deleted: false,
        });
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(has_text(&rt, "Couldn't load the file"));
    assert!(has_key(&rt, "viewer-text-download"));
    assert!(info(&rt, "viewer-copy-all").expect("copy all").disabled);
    click(&mut rt, "viewer-text-retry");
    wait(&mut rt, "the text again", ready);
    let opens = texts(&rt);
    assert_eq!(opens.len(), 2);
    assert_eq!(opens[0], opens[1]);
    assert!(has_key(&rt, "text-row-0"));
}

/// `cargo test --test viewer_text memory -- --ignored --nocapture`: the resident size around
/// opening the 10,000 line file.
#[test]
#[ignore = "prints numbers; Unix only"]
fn memory_of_the_open_log() {
    let resident = || {
        let out = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .expect("ps");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let mut rt = dm();
    settle(&mut rt);
    let before = resident();
    let start = Instant::now();
    open(&mut rt, LOG);
    let took = start.elapsed();
    let opened = resident();
    let bytes = (rt.state.view_state().text_view.as_ref())
        .and_then(|t| match &t.load {
            TextLoad::Ready(doc) => Some(doc.text().len()),
            _ => None,
        })
        .unwrap();
    key(&mut rt, Key::End);
    let at_end = resident();
    key(&mut rt, Key::Escape);
    eprintln!(
        "text {bytes} B, open {took:?}; rss KiB before {before}, open {opened}, at end {at_end}, \
         closed {}",
        resident()
    );
}
