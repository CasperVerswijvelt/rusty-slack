//! "Download all": the More menu's item and the button under a message's files. Headless, on the
//! demo's #design, whose downloads go to the demo's own temp folder.

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, DemoWorkspace, DownloadState, FilesCommand, MessageRow, Source};

use crate::support;
use support::{clean_demo_media, focused_key, has_key, info, press, settle, step, wait};

const DESIGN: &str = "CDEMODSN";

fn message(s: &State, files: usize) -> Option<&MessageRow> {
    let found = (s.view_state().messages.iter().rev()).find(|m| m.files.len() == files);
    found.map(|m| &**m)
}

/// #design, showing the newest message with `files` files; its ts. The downloads folder is
/// removed with the guard: keep it bound.
fn design(files: usize) -> (Runtime<State>, String, tempfile::TempDir) {
    clean_demo_media();
    let folder = tempfile::tempdir().unwrap();
    let demo = Source::Demo {
        live: false,
        workspace: DemoWorkspace::Main,
    };
    let mut state = State::with_downloads(
        None,
        Some(demo),
        chrono_tz::Tz::UTC,
        Some(folder.path().to_path_buf()),
    );
    state.record_commands();
    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.click(DESIGN);
    wait(&mut rt, "#design", |s| {
        s.view_state().selected.as_deref() == Some(DESIGN) && message(s, files).is_some()
    });
    let ts = message(&rt.state, files).unwrap().ts.clone();
    show(&mut rt, &ts);
    (rt, ts, folder)
}

fn show(rt: &mut Runtime<State>, ts: &str) {
    let ts = ts.to_string();
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle(rt);
}

fn button(ts: &str) -> String {
    format!("download-all-{ts}")
}

fn menu(rt: &mut Runtime<State>, ts: &str) {
    support::hover(rt, ts);
    support::click(rt, &format!("more-{ts}"));
    assert!(has_key(rt, "message-menu"));
}

fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .disabled
}

fn asked(rt: &Runtime<State>) -> usize {
    (rt.state.sent_commands().iter())
        .filter(|c| matches!(c, Command::Files(FilesCommand::DownloadAll { .. })))
        .count()
}

/// Tab until `key` has the focus.
fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..200 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
        step(rt, 1.0 / 60.0);
    }
    panic!("{key} not reached by Tab, at {:?}", focused_key(rt));
}

#[test]
fn one_file_offers_no_download_all() {
    let (mut rt, one, _folder) = design(1);
    assert!(!has_key(&rt, &button(&one)));
    menu(&mut rt, &one);
    assert!(!has_key(&rt, "menu-download-all"));
}

#[test]
fn two_files_offer_it_in_both_places() {
    let (mut rt, two, _folder) = design(2);
    assert!(!disabled(&rt, &button(&two)));
    menu(&mut rt, &two);
    assert!(!disabled(&rt, "menu-download-all"));
}

#[test]
fn the_button_saves_all_by_keyboard_and_then_rests() {
    let (mut rt, ts, _folder) = design(2);
    let key = button(&ts);
    let shown = info(&rt, &key).unwrap();
    assert_eq!(shown.label.as_deref(), Some("Download all"));
    tab_to(&mut rt, &key);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(asked(&rt), 1);
    wait(&mut rt, "all saved", |s| {
        let m = (s.view_state().messages.iter())
            .find(|m| m.ts == ts)
            .unwrap();
        (m.files.iter()).all(|f| s.view_state().downloads.get(&f.id) == Some(&DownloadState::Done))
            && s.view_state().download_batches.is_empty()
    });
    settle(&mut rt);
    assert!(disabled(&rt, &key), "all saved");
    menu(&mut rt, &ts);
    assert!(disabled(&rt, "menu-download-all"));
}

#[test]
fn a_running_batch_disables_both() {
    let (mut rt, ts, _folder) = design(2);
    let batch = (DESIGN.to_string(), ts.clone());
    rt.state.edit_view(move |v| {
        v.download_batches.insert(batch.clone());
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(disabled(&rt, &button(&ts)));
    menu(&mut rt, &ts);
    assert!(disabled(&rt, "menu-download-all"));
}

#[test]
fn the_menu_item_sends_the_command() {
    let (mut rt, ts, _folder) = design(2);
    menu(&mut rt, &ts);
    support::click(&mut rt, "menu-download-all");
    assert_eq!(asked(&rt), 1);
    assert!(!has_key(&rt, "message-menu"));
}
