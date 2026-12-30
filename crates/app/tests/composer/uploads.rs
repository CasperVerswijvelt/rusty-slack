//! Attaching files: Cmd+O, drops and pastes reach the right composer, the strip's remove button,
//! Send with only files, and the restored text of a failed send. Headless, on demo data.

use crate::support;
use rune::{ClipboardContent, ClipboardImage, Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{
    Command, ComposerRestore, Doc, DocBlock, PendingFileRow, PendingStrip, composer_key,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{count, demo_runtime_keys, focused_key, info, press, settle, wait};

/// Opens #general and its thread; returns the root's ts.
fn open_thread(rt: &mut Runtime<State>) -> String {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(rt);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    settle(rt);
    root
}

fn open_channel(rt: &mut Runtime<State>) {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(rt);
}

fn center(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

fn file(name: &str) -> PathBuf {
    PathBuf::from(format!("/no/such/dir/{name}"))
}

/// The attach commands sent so far, in order.
fn attached(rt: &Runtime<State>) -> Vec<(String, Vec<PathBuf>)> {
    rt.state
        .sent_commands()
        .iter()
        .filter_map(|c| match c {
            Command::AttachFiles { key, paths } => Some((key.clone(), paths.clone())),
            _ => None,
        })
        .collect()
}

/// A PNG header with a valid size: all the clipboard checks before it hands the image over.
fn png() -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend([0, 0, 0, 13]);
    b.extend(b"IHDR");
    b.extend(8u32.to_be_bytes());
    b.extend(8u32.to_be_bytes());
    b.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    b
}

/// Publishes the view with `edit` applied, as the core would.
fn publish(rt: &mut Runtime<State>, edit: impl FnOnce(&mut slack_core::ViewState)) {
    let mut v = rt.state.view_state().clone();
    edit(&mut v);
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

fn strip(files: Vec<PendingFileRow>, can_send_files: bool) -> PendingStrip {
    PendingStrip {
        files,
        gifs: Vec::new(),
        sending: false,
        can_send_files,
    }
}

fn row(local_id: u64, name: &str) -> PendingFileRow {
    PendingFileRow {
        local_id,
        name: name.into(),
        title: name.into(),
        alt: None,
        size_label: "12 KB".into(),
        kind_label: "PDF".into(),
        class: slack_core::FileClass::Pdf,
        preview: None,
        progress: None,
        failed: None,
        completing: false,
        can_edit: true,
        can_describe: false,
        can_move: false,
    }
}

fn pend(rt: &mut Runtime<State>, key: &str, s: PendingStrip) {
    let key = key.to_string();
    publish(rt, move |v| {
        v.pending_files = Arc::new(HashMap::from([(key, s)]));
    });
}

#[test]
fn cmd_o_attaches_to_focused_composer() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let channel_key = composer_key("CDEMOGEN", None);
    // The headless runtime can answer the dialog it was asked for.
    press(&mut rt, Key::Command('o'), Mods::CMD);
    assert!(rt.file_dialog().is_some(), "Cmd+O opens the file dialog");
    rt.resolve_file_dialog_files(Some(vec![file("a.pdf")]))
        .unwrap();
    rt.frame(1.0 / 60.0);
    assert_eq!(attached(&rt), vec![(channel_key, vec![file("a.pdf")])]);

    // With the thread's composer focused the files go to the reply.
    let root = open_thread(&mut rt);
    rt.click("thread-composer-input");
    rt.frame(1.0 / 60.0);
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
    press(&mut rt, Key::Command('o'), Mods::CMD);
    rt.resolve_file_dialog_files(Some(vec![file("b.pdf")]))
        .unwrap();
    rt.frame(1.0 / 60.0);
    assert_eq!(
        attached(&rt).last(),
        Some(&(composer_key("CDEMOGEN", Some(&root)), vec![file("b.pdf")]))
    );
    // A cancelled dialog attaches nothing.
    let n = attached(&rt).len();
    press(&mut rt, Key::Command('o'), Mods::CMD);
    rt.resolve_file_dialog_files(None).unwrap();
    rt.frame(1.0 / 60.0);
    assert_eq!(attached(&rt).len(), n);
}

#[test]
fn a_file_dialog_that_fails_says_so() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    press(&mut rt, Key::Command('o'), Mods::CMD);
    rt.refuse_file_dialog("no portal");
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "the toast", |s| {
        let toast = s.view_state().toast.as_ref();
        toast.is_some_and(|t| t.text == "Couldn't open the file dialog. Try again.")
    });
}

#[test]
fn dropped_files_attach_to_the_pane_under_the_pointer() {
    let mut rt = demo_runtime_keys();
    let root = open_thread(&mut rt);
    let (x, y) = center(&rt, "thread-header");
    rt.drop_files(vec![file("t.png")], Some((x, y)));
    rt.frame(1.0 / 60.0);
    let (x, y) = center(&rt, "channel-header");
    rt.drop_files(vec![file("c.png")], Some((x, y)));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        attached(&rt),
        vec![
            (composer_key("CDEMOGEN", Some(&root)), vec![file("t.png")]),
            (composer_key("CDEMOGEN", None), vec![file("c.png")]),
        ]
    );
}

#[test]
fn pasted_image_attaches() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    rt.click("composer-input");
    rt.frame(1.0 / 60.0);
    let image = ClipboardImage::from_png(png()).expect("a valid png header");
    rt.paste_content(ClipboardContent::new("").with_image(image));
    rt.frame(1.0 / 60.0);
    let pasted = rt
        .state
        .sent_commands()
        .iter()
        .find_map(|c| match c {
            Command::AttachBytes {
                key, name, mime, ..
            } => Some((key.clone(), name.clone(), mime.clone())),
            _ => None,
        })
        .expect("the image was attached");
    assert_eq!(
        pasted,
        (
            composer_key("CDEMOGEN", None),
            None,
            "image/png".to_string()
        )
    );
    // Text still pastes into the field.
    rt.paste("hello");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.composer_text().ends_with("hello"));
    assert_eq!(count(&rt, |c| matches!(c, Command::AttachBytes { .. })), 1);
}

#[test]
fn strip_remove_button_sends_remove() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    pend(&mut rt, &key, strip(vec![row(7, "plan.pdf")], true));
    assert!(info(&rt, "pending-7").is_some(), "the tile shows");
    let (x, y) = center(&rt, "pending-7");
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.click("pending-remove-7");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::RemovePending { key, local_id: 7 })
    );
}

/// The clicked X goes with its tile: what is typed next lands in the message box.
#[test]
fn typing_after_removing_a_file_lands_in_the_box() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    pend(&mut rt, &key, strip(vec![row(7, "plan.pdf")], true));
    rt.click("composer-input");
    let draft = rt.state.composer_text().to_string();
    let (x, y) = center(&rt, "pending-7");
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.click("pending-remove-7");
    rt.frame(1.0 / 60.0);
    pend(&mut rt, &key, strip(Vec::new(), false));
    support::type_text(&mut rt, "typed");
    assert_eq!(rt.state.composer_text(), format!("{draft}typed"));

    // A Threads card: its own box takes the focus back.
    let shift_cmd = Mods {
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Command('t'), shift_cmd);
    wait(&mut rt, "threads", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.threads().is_some_and(|t| !t.items.is_empty()))
    });
    settle(&mut rt);
    let view = rt.state.view_state().view.as_ref().unwrap();
    let mut items = view.threads().unwrap().items.iter();
    let card = items.find(|i| i.can_reply).expect("a card to answer");
    let (channel, root) = (card.channel.clone(), card.thread_ts.clone());
    rt.click(&format!("card-reply-line-{channel}-{root}"));
    settle(&mut rt);
    let key = composer_key(&channel, Some(&root));
    pend(&mut rt, &key, strip(vec![row(8, "plan.pdf")], true));
    let (x, y) = center(&rt, "card-pending-8");
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.click("card-pending-remove-8");
    rt.frame(1.0 / 60.0);
    pend(&mut rt, &key, strip(Vec::new(), false));
    assert_eq!(focused_key(&rt).as_deref(), Some("card-composer-input"));
}

#[test]
fn failed_tile_keeps_name_visible() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    let mut failed = row(7, "plan.pdf");
    failed.failed = Some("Upload failed".into());
    pend(&mut rt, &key, strip(vec![failed], false));
    let name = info(&rt, "pending-7-name").expect("the name shows").rect;
    let retry = info(&rt, "pending-retry-7").expect("Retry shows").rect;
    let apart = name[0] + name[2] <= retry[0]
        || retry[0] + retry[2] <= name[0]
        || name[1] + name[3] <= retry[1]
        || retry[1] + retry[3] <= name[1];
    assert!(apart, "Retry {retry:?} covers the name {name:?}");
}

#[test]
fn send_enabled_with_only_files() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    // The demo channel starts with a draft: empty the composer.
    rt.click("composer-input");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    assert_eq!(rt.state.composer_text(), "");
    // No text, no files: Send does nothing.
    rt.click("composer-send");
    assert_eq!(count(&rt, |c| matches!(c, Command::SendDoc { .. })), 0);
    // A failed file blocks it.
    let mut bad = row(1, "bad.pdf");
    bad.failed = Some("Upload failed".into());
    pend(&mut rt, &key, strip(vec![bad], false));
    rt.click("composer-send");
    assert_eq!(count(&rt, |c| matches!(c, Command::SendDoc { .. })), 0);
    // Files that may go: Send posts with empty text.
    pend(&mut rt, &key, strip(vec![row(2, "ok.pdf")], true));
    rt.click("composer-send");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::SendDoc {
            conversation: "CDEMOGEN".into(),
            thread: None,
            doc: Doc {
                blocks: vec![DocBlock::Paragraph(vec![])],
            },
            broadcast: false,
        })
    );
}

#[test]
fn thread_reply_with_files_keeps_broadcast() {
    let mut rt = demo_runtime_keys();
    let root = open_thread(&mut rt);
    let key = composer_key("CDEMOGEN", Some(&root));
    pend(&mut rt, &key, strip(vec![row(1, "a.pdf")], true));
    rt.click("thread-broadcast");
    rt.click("thread-composer-send");
    let send = rt
        .state
        .sent_commands()
        .iter()
        .rev()
        .find(|c| matches!(c, Command::SendDoc { .. }))
        .cloned();
    assert!(
        matches!(
            send,
            Some(Command::SendDoc { thread: Some(ref t), broadcast: true, .. }) if *t == root
        ),
        "{send:?}"
    );
}

#[test]
fn composer_restore_keeps_what_is_there() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    let restore = |seq| ComposerRestore {
        key: key.clone(),
        text: "the report".into(),
        doc: None,
        seq,
    };
    // The channel's stored draft stays; the restored text follows a blank line.
    let draft = rt.state.composer_text().to_string();
    publish(&mut rt, |v| {
        v.composer_restores = Arc::new(vec![restore(1)])
    });
    assert_eq!(rt.state.composer_text(), format!("{draft}\n\nthe report"));
    // The same seq again (any later publish) leaves what was typed since.
    rt.click("composer-input");
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Text(" more".into()), Mods::NONE);
    let typed = rt.state.composer_text().to_string();
    assert!(typed.contains(" more"));
    publish(&mut rt, |v| {
        v.composer_restores = Arc::new(vec![restore(1)])
    });
    assert_eq!(rt.state.composer_text(), typed);
    // A new seq keeps what was typed since and adds the restored text after a blank line.
    publish(&mut rt, |v| {
        v.composer_restores = Arc::new(vec![restore(2)])
    });
    assert_eq!(rt.state.composer_text(), format!("{typed}\n\nthe report"));
}

#[test]
fn a_failed_described_picture_keeps_its_controls_apart() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    let mut failed = row(7, "boat.png");
    failed.preview = Some(slack_core::MediaKey("pending-boat".into()));
    failed.failed = Some("Upload failed".into());
    failed.alt = Some("A boat".into());
    failed.can_describe = true;
    pend(&mut rt, &key, strip(vec![failed], false));
    let keys = [
        "pending-edit-7",
        "pending-retry-7",
        "pending-remove-7",
        "pending-7-alt",
    ];
    let rects = keys.map(|k| info(&rt, k).unwrap_or_else(|| panic!("{k}")).rect);
    for (i, a) in rects.iter().enumerate() {
        for (j, b) in rects.iter().enumerate().skip(i + 1) {
            assert!(
                support::overlap_points(*a, *b).is_empty(),
                "{} {a:?} and {} {b:?}",
                keys[i],
                keys[j]
            );
        }
    }
}

/// While a Send waits for its uploads, a second one is not on offer and keeps what was typed.
#[test]
fn enter_while_a_send_waits_for_uploads_keeps_the_text() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    let waiting = PendingStrip {
        sending: true,
        ..strip(vec![row(1, "a.pdf")], false)
    };
    pend(&mut rt, &key, waiting);
    rt.click("composer-input");
    press(&mut rt, Key::Text(" next one".into()), Mods::NONE);
    let typed = rt.state.composer_text().to_string();
    let sent = rt.state.sent_commands().len();
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);

    assert!(typed.contains("next one"));
    assert_eq!(rt.state.composer_text(), typed);
    let sends = &rt.state.sent_commands()[sent..];
    assert!(!sends.iter().any(|c| matches!(c, Command::SendDoc { .. })));
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("composer-send"));
    assert!(button.expect("the Send button").disabled);
}

#[test]
fn pending_files_of_one_name_are_numbered() {
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    let key = composer_key("CDEMOGEN", None);
    let files = vec![row(1, "a.pdf"), row(2, "a.pdf")];
    pend(&mut rt, &key, strip(files, true));
    let named = |k: &str| info(&rt, k).unwrap().label.unwrap();
    assert_eq!(named("pending-remove-1"), "Remove a.pdf, 1 of 2");
    assert_eq!(named("pending-remove-2"), "Remove a.pdf, 2 of 2");
}

#[test]
fn a_sent_file_is_announced() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("plan.pdf");
    std::fs::write(&path, b"%PDF-1.4").unwrap();
    let mut rt = demo_runtime_keys();
    open_channel(&mut rt);
    rt.click("composer-input");
    rt.drop_files(vec![path], Some(center(&rt, "composer-input")));
    rt.frame(1.0 / 60.0);
    let key = composer_key("CDEMOGEN", None);
    wait(&mut rt, "the file", |s| {
        let strip = s.view_state().pending_files.get(&key);
        strip.is_some_and(|p| p.can_send_files)
    });
    settle(&mut rt);
    rt.take_announcements();
    press(&mut rt, Key::Enter, Mods::NONE);
    // Said when the window wakes for what the upload published.
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut said = Vec::new();
    while !said.iter().any(|s| s == "File sent") {
        assert!(Instant::now() < deadline, "{said:?}");
        std::thread::yield_now();
        rt.update(|s, tx| s.take_news(tx));
        said.extend(rt.take_announcements().into_iter().map(|a| a.0));
    }
}
