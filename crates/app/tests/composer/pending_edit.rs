//! Name, description and order of files before sending: the tile's Edit dialog, the order by keys
//! and by drag. Headless, on demo data and real temp files.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, FilesCommand, PendingFileRow, composer_key};
use std::sync::Arc;
use support::{
    count, demo_runtime_keys, focused_key, has_key, info, press, settle, type_text, wait,
};

fn open_channel(rt: &mut Runtime<State>) {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(rt);
}

fn open_thread(rt: &mut Runtime<State>) -> String {
    open_channel(rt);
    let rows = &rt.state.view_state().messages;
    let root = rows.iter().find(|m| m.reply_count > 0);
    let root = root.expect("a thread root").ts.clone();
    rt.click(&format!("replies-{root}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    settle(rt);
    composer_key("CDEMOGEN", Some(&root))
}

fn files<'a>(s: &'a State, key: &str) -> &'a [PendingFileRow] {
    let strip = s.view_state().pending_files.get(key);
    strip.map_or(&[], |p| &p.files)
}

fn titles(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let rows = files(&rt.state, key).iter();
    rows.map(|f| f.title.clone()).collect()
}

/// Attaches a picture and two other files to the composer of `input`, and waits for the uploads.
fn attach(rt: &mut Runtime<State>, input: &str, key: &str) -> (tempfile::TempDir, Vec<u64>) {
    let dir = tempfile::tempdir().unwrap();
    let png = rune::encode_png_rgba8(8, 8, &[200; 8 * 8 * 4]).unwrap();
    let paths = [
        ("boat.png", png),
        ("plan.pdf", b"plan".to_vec()),
        ("notes.txt", b"notes".to_vec()),
    ]
    .map(|(name, bytes)| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    });
    rt.click(input);
    press(rt, Key::Command('o'), Mods::CMD);
    rt.resolve_file_dialog_files(Some(paths.to_vec())).unwrap();
    rt.frame(1.0 / 60.0);
    let key = key.to_string();
    wait(rt, "the uploads", |s| {
        let rows = files(s, &key);
        rows.len() == 3 && rows.iter().all(|f| f.progress.is_none())
    });
    settle(rt);
    let ids = files(&rt.state, &key).iter().map(|f| f.local_id).collect();
    (dir, ids)
}

fn edits(rt: &Runtime<State>) -> usize {
    count(rt, |c| {
        matches!(c, Command::Files(FilesCommand::EditPending { .. }))
    })
}

fn moves(rt: &Runtime<State>) -> usize {
    count(rt, |c| {
        matches!(c, Command::Files(FilesCommand::MovePending { .. }))
    })
}

#[test]
fn edit_saves_the_name_and_description_and_esc_saves_nothing() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    let (_dir, ids) = attach(&mut rt, "composer-input", &key);
    let button = format!("pending-edit-{}", ids[0]);

    rt.click(&button);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("form-input"));
    assert!(has_key(&rt, "form-thumb"));
    press(&mut rt, Key::Command('a'), Mods::CMD);
    type_text(&mut rt, "Harbour");
    rt.click("form-input-2");
    type_text(&mut rt, "A boat");
    rt.click("form-input");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the new name", |s| {
        let f = &files(s, &composer_key("CDEMOGEN", None))[0];
        f.title == "Harbour.png" && f.alt.as_deref() == Some("A boat")
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "form-modal"));
    assert_eq!(focused_key(&rt), Some(button.clone()));

    rt.click(&button);
    settle(&mut rt);
    type_text(&mut rt, "x");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "form-modal"));
    assert_eq!(focused_key(&rt), Some(button));
    assert_eq!(edits(&rt), 1);

    // A file that is no picture takes no description.
    rt.click(&format!("pending-edit-{}", ids[1]));
    settle(&mut rt);
    assert!(has_key(&rt, "form-input"));
    assert!(!has_key(&rt, "form-input-2"));
}

#[test]
fn a_description_that_is_too_long_cannot_be_saved() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    let (_dir, ids) = attach(&mut rt, "composer-input", &key);
    rt.click(&format!("pending-edit-{}", ids[0]));
    settle(&mut rt);
    rt.click("form-input-2");
    rt.paste("a".repeat(slack_core::DESCRIPTION_MAX + 1));
    settle(&mut rt);
    assert!(has_key(&rt, "form-error-2"));
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(edits(&rt), 0);
    assert!(has_key(&rt, "form-modal"));
}

#[test]
fn the_dialog_closes_when_its_file_goes_or_can_no_longer_change() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    let (_dir, ids) = attach(&mut rt, "composer-input", &key);
    for gone in [true, false] {
        rt.click(&format!("pending-edit-{}", ids[0]));
        settle(&mut rt);
        assert!(has_key(&rt, "form-modal"));
        let mut v = rt.state.view_state().clone();
        let mut pending = (*v.pending_files).clone();
        let strip = pending.get_mut(&key).unwrap();
        let before = strip.clone();
        if gone {
            strip.files.remove(0);
        } else {
            strip.files[0].can_edit = false;
        }
        v.pending_files = Arc::new(pending.clone());
        rt.state.publish_view(Arc::new(v.clone()));
        rt.invalidate();
        settle(&mut rt);
        assert!(!has_key(&rt, "form-modal"), "gone: {gone}");
        pending.insert(key.clone(), before);
        v.pending_files = Arc::new(pending);
        rt.state.publish_view(Arc::new(v));
        rt.invalidate();
        settle(&mut rt);
    }
}

#[test]
fn option_arrows_move_the_focused_tile_and_stay_words_in_the_box() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    let (_dir, ids) = attach(&mut rt, "composer-input", &key);
    let tile = format!("pending-{}", ids[0]);
    rt.click(&tile);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(tile.clone()));

    // At the start there is nowhere to go.
    press(&mut rt, Key::Left, Mods::ALT);
    assert_eq!(moves(&rt), 0);
    rt.take_announcements();
    press(&mut rt, Key::Right, Mods::ALT);
    let said: Vec<String> = rt.take_announcements().into_iter().map(|a| a.0).collect();
    assert!(said.iter().any(|t| t == "boat.png, 2 of 3"), "{said:?}");
    wait(&mut rt, "the new order", |s| {
        files(s, &composer_key("CDEMOGEN", None))[1].name == "boat.png"
    });
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(tile));
    press(&mut rt, Key::Right, Mods::ALT);
    wait(&mut rt, "the last place", |s| {
        files(s, &composer_key("CDEMOGEN", None))[2].name == "boat.png"
    });
    assert_eq!(titles(&rt, &key), ["plan.pdf", "notes.txt", "boat.png"]);

    // In the box the word keys jump words: Option on macOS, Ctrl elsewhere (which the
    // toolkit reports with `cmd`).
    let word = if cfg!(target_os = "macos") {
        Mods::ALT
    } else {
        Mods {
            ctrl: true,
            ..Mods::CMD
        }
    };
    rt.click("composer-input");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    type_text(&mut rt, "two words");
    press(&mut rt, Key::Left, word);
    type_text(&mut rt, "X");
    assert_eq!(rt.state.composer_text(), "two Xwords");
    assert_eq!(moves(&rt), 2);
}

/// Alt+Left is Back off macOS, but not while someone types.
#[test]
fn alt_left_in_the_box_jumps_a_word_and_stays_in_the_conversation() {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMORND");
    wait(&mut rt, "another channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    settle(&mut rt);
    // Now Back has somewhere to go.
    open_channel(&mut rt);
    rt.click("composer-input");
    // Over the demo's draft.
    press(&mut rt, Key::Command('a'), Mods::CMD);
    type_text(&mut rt, "two words");
    press(&mut rt, Key::Left, Mods::ALT);
    settle(&mut rt);
    type_text(&mut rt, "X");
    assert_eq!(rt.state.view_state().selected.as_deref(), Some("CDEMOGEN"));
    assert_eq!(rt.state.composer_text(), "two Xwords");
}

/// With a message focused Alt+Left is Back off macOS; on macOS it is nothing.
#[test]
fn alt_left_on_a_message_goes_back_off_macos() {
    let mut rt = demo_runtime_keys();
    rt.click("CDEMORND");
    wait(&mut rt, "another channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    settle(&mut rt);
    open_channel(&mut rt);
    rt.click("composer-input");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    assert!(rt.state.focused_message().is_some());
    press(&mut rt, Key::Left, Mods::ALT);
    let want = if cfg!(target_os = "macos") {
        "CDEMOGEN"
    } else {
        "CDEMORND"
    };
    wait(&mut rt, "the conversation", |s| {
        s.view_state().selected.as_deref() == Some(want)
    });
}

#[test]
fn a_dragged_tile_of_a_thread_reply_takes_its_new_place() {
    let mut rt = demo_runtime_keys();
    let key = open_thread(&mut rt);
    let (_dir, ids) = attach(&mut rt, "thread-composer-input", &key);
    let rect = |rt: &Runtime<State>, id: u64| {
        let k = format!("thread-pending-{id}");
        info(rt, &k).expect("the tile").rect
    };
    let from = rect(&rt, ids[0]);
    let to = rect(&rt, ids[2]);
    // Grabbed left of its buttons; dropped on the right half of the last tile.
    let (x, y) = (from[0] + 16.0, from[1] + from[3] / 2.0);
    let (tx, ty) = (to[0] + to[2] * 0.75, to[1] + to[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 8.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(tx, ty);
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "drop-line"));
    rt.pointer_up(tx, ty);
    rt.frame(1.0 / 60.0);
    assert_eq!(moves(&rt), 1);
    wait(&mut rt, "the new order", |s| {
        let rows = s.view_state().pending_files.values();
        rows.flat_map(|p| &p.files).next().map(|f| f.name.as_str()) == Some("plan.pdf")
    });
    assert_eq!(titles(&rt, &key), ["plan.pdf", "notes.txt", "boat.png"]);

    // The thread's tiles open the same dialog.
    settle(&mut rt);
    rt.click(&format!("thread-pending-edit-{}", ids[1]));
    settle(&mut rt);
    assert!(has_key(&rt, "form-modal"));
}
