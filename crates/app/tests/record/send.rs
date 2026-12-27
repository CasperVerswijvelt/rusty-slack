//! Sending a recording as a file: Send and Enter, what comes back on a failure, and that the
//! files go only once the message is on Slack.

use super::clip_rig::{self, player};
use super::kept::{NoSessions, toasts, two_workspaces};
use super::*;
use rune::{ClipboardContent, ClipboardImage};
use slack_core::{Doc, MessageRow, Status, set_command_hold};
use std::sync::Arc;

const SEND: &str = "composer-send";
const EMPTY_WHY: &str = "The recording is empty.";
const SENDING: &str = "Sending";

/// An empty, focused channel composer: the demo starts with a draft.
fn clear(rt: &mut Runtime<State>) {
    rt.update(|s, _| s.set_composer_doc(&Doc::default()));
    click(rt, INPUT);
}

/// A recording of the channel composer, stopped.
fn record(rt: &mut Runtime<State>) {
    click(rt, MIC);
    run(rt, 1.0, 0.05);
    click(rt, STOP);
}

/// The recording sends: id, composer, file, text and "also send to channel".
fn sent(rt: &Runtime<State>) -> Vec<(String, String, PathBuf, String, bool)> {
    let all = rt.state.sent_commands().iter();
    all.filter_map(|c| match c {
        Command::SendRecording {
            id,
            key,
            path,
            doc,
            broadcast,
        } => Some((
            id.clone(),
            key.clone(),
            path.clone(),
            doc.to_draft(),
            *broadcast,
        )),
        _ => None,
    })
    .collect()
}

/// The commands a test held go. Core has answered, later than the answer numbered `after`; the
/// app then takes it. The new answer's number.
fn answered(rt: &mut Runtime<State>, after: u64) -> u64 {
    set_command_hold(false);
    support::wait_state(&mut rt.state, "the outcome", |s| {
        let all = s.view_state().recordings_sent.iter();
        all.into_iter().any(|o| o.seq > after)
    });
    let seq = rt.state.view_state().recordings_sent.last().unwrap().seq;
    rt.invalidate();
    settle(rt);
    seq
}

/// The file cannot be sent from now on. Returns what it held.
fn spoil(dir: &Path) -> (PathBuf, Vec<u8>) {
    let wav = files(dir, "wav").remove(0);
    let data = fs::read(&wav).unwrap();
    fs::write(&wav, b"").unwrap();
    (wav, data)
}

/// A message of `rows` with a playable audio file.
fn voice(rows: &[Arc<MessageRow>]) -> Option<&Arc<MessageRow>> {
    let audio = |f: &slack_core::FileRow| {
        (f.clip.as_ref()).is_some_and(|c| c.kind == slack_core::ClipKind::Audio)
    };
    rows.iter()
        .rfind(|m| m.local_id.is_none() && m.files.iter().any(audio))
}

#[test]
fn enter_sends_a_recording_without_text() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    clear(&mut rt);
    record(&mut rt);
    assert!(!disabled(&rt, SEND), "nothing typed");
    click(&mut rt, INPUT);
    set_command_hold(true);
    enter(&mut rt);
    let all = sent(&rt);
    assert_eq!(all.len(), 1);
    let (_, key, path, text, broadcast) = &all[0];
    assert_eq!(*key, rt.state.view_state().selected.clone().unwrap());
    assert_eq!(*path, files(&dir, "wav")[0]);
    assert!(text.is_empty() && !broadcast);
    assert_eq!(sends(&rt), 0, "no text message of its own");
    // Sending: nothing to press.
    assert!(has_text(&rt, SENDING));
    assert!(disabled(&rt, SEND) && disabled(&rt, PLAY) && disabled(&rt, BIN));
    assert_eq!(focused_key(&rt).as_deref(), Some(INPUT));
    enter(&mut rt);
    assert_eq!(sent(&rt).len(), 1, "once");
    set_command_hold(false);

    // Text goes along and leaves the box. A command goes as text.
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    clear(&mut rt);
    record(&mut rt);
    write(&mut rt, INPUT, "/away");
    // Enter would take the command from the list.
    click(&mut rt, SEND);
    assert!(sent(&rt)[0].3.ends_with("/away"));
    assert_eq!(count(&rt, |c| matches!(c, Command::RunSlash { .. })), 0);
    assert_eq!(rt.state.composer_text(), "");
    // The button, from anywhere, ends in the box too.
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    record(&mut rt);
    tab_to(&mut rt, SEND);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(sent(&rt).len(), 1);
    assert_eq!(focused_key(&rt).as_deref(), Some(INPUT));
}

#[test]
fn success_reports_sent_then_the_files_are_deleted() {
    let (_tmp, dir) = scratch();
    let (mut rt, players) = clip_rig::rig();
    set_recording(&mut rt.state, Box::new(FakeDevices::default()), &dir);
    ready(&mut rt);
    record(&mut rt);
    click(&mut rt, PLAY);
    said(&mut rt);
    set_command_hold(true);
    click(&mut rt, SEND);
    assert!(player(&players, 0).borrow().dropped, "stops on Send");
    assert_eq!(files(&dir, "wav").len(), 1, "until Slack has it");
    assert!(has_key(&rt, PREVIEW));
    answered(&mut rt, 0);
    assert!(!has_key(&rt, PREVIEW) && !has_text(&rt, SENDING));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert!(player(&players, 0).borrow().file_at_drop);
    assert!(!disabled(&rt, MIC));
    assert_eq!(said(&mut rt), ["Recording sent"]);
    wait(&mut rt, "the outcome forgotten", |s| {
        s.view_state().recordings_sent.is_empty()
    });
    assert!(said(&mut rt).is_empty(), "once");
}

#[test]
fn a_failed_send_shows_retry_and_keeps_the_file() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    clear(&mut rt);
    record(&mut rt);
    write(&mut rt, INPUT, "notes");
    let (wav, data) = spoil(&dir);
    said(&mut rt);
    set_command_hold(true);
    enter(&mut rt);
    // Typed while it goes: kept.
    write(&mut rt, INPUT, "newer");
    let first = answered(&mut rt, 0);
    let why = format!("Couldn't send the recording: {EMPTY_WHY}");
    assert_eq!(said(&mut rt), [why]);
    assert!(toasts(&rt).is_empty(), "the card says it");
    assert!(has_text(&rt, EMPTY_WHY) && !has_text(&rt, SENDING));
    assert!(has_key(&rt, RETRY) && !disabled(&rt, BIN) && !disabled(&rt, PLAY));
    let text = rt.state.composer_doc().to_draft();
    assert!(text.contains("newer") && text.contains("notes"), "{text:?}");
    assert!(wav.exists());
    // Retry is the same recording again.
    fs::write(&wav, data).unwrap();
    set_command_hold(true);
    click(&mut rt, RETRY);
    let all = sent(&rt);
    assert_eq!((all.len(), &all[1].0), (2, &all[0].0));
    assert_eq!(all[1].3, text);
    assert_eq!(focused_key(&rt).as_deref(), Some(INPUT));
    answered(&mut rt, first);
    assert!(!has_key(&rt, PREVIEW) && !wav.exists());
    assert_eq!(rt.state.composer_text(), "");

    // The bin after a failure tells core too.
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    record(&mut rt);
    spoil(&dir);
    set_command_hold(true);
    click(&mut rt, SEND);
    answered(&mut rt, 0);
    let id = sent(&rt)[0].0.clone();
    click(&mut rt, BIN);
    let discards = count(
        &rt,
        |c| matches!(c, Command::DiscardRecording { id: gone } if *gone == id),
    );
    assert_eq!(discards, 1);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn a_reply_goes_with_also_send_to_channel() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    open_thread(&mut rt);
    click(&mut rt, "thread-composer-mic");
    run(&mut rt, 1.0, 0.05);
    click(&mut rt, "thread-record-stop");
    click(&mut rt, "thread-broadcast");
    let (wav, data) = spoil(&dir);
    set_command_hold(true);
    click(&mut rt, "thread-composer-send");
    let root = rt
        .state
        .view_state()
        .thread
        .as_ref()
        .unwrap()
        .root_ts
        .clone();
    assert_eq!(sent(&rt)[0].1, format!("CDEMOGEN:{root}"));
    assert!(sent(&rt)[0].4);
    answered(&mut rt, 0);
    // Retry still goes to the channel too.
    fs::write(&wav, data).unwrap();
    click(&mut rt, "thread-record-retry");
    assert!(sent(&rt)[1].4);
    wait(&mut rt, "the reply in both", |s| {
        let v = s.view_state();
        let thread = v.thread.as_ref().and_then(|t| voice(&t.rows));
        thread.is_some() && voice(&v.messages).is_some_and(|m| m.broadcast)
    });
    assert!(files(&dir, "wav").is_empty());
}

#[test]
fn the_outcome_lands_on_its_recording_after_a_switch() {
    // Another channel of the workspace.
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    let home = rt.state.view_state().selected.clone().unwrap();
    let other = if home == "CDEMOGEN" {
        "CDEMOANN"
    } else {
        "CDEMOGEN"
    };
    clear(&mut rt);
    record(&mut rt);
    write(&mut rt, INPUT, "notes");
    spoil(&dir);
    set_command_hold(true);
    enter(&mut rt);
    click(&mut rt, other);
    set_command_hold(false);
    support::wait_state(&mut rt.state, "the other channel", |s| {
        s.view_state().selected.as_deref() == Some(other)
            && !s.view_state().recordings_sent.is_empty()
    });
    see_toast(&mut rt);
    assert!(!has_key(&rt, PREVIEW) && !rt.state.composer_text().contains("notes"));
    // Its card is not on screen: a toast says it, and goes there.
    let all = toasts(&rt);
    assert_eq!(all.len(), 1);
    assert!(
        all[0].contains('#') && all[0].ends_with(EMPTY_WHY),
        "{all:?}"
    );
    click(&mut rt, "toast-undo");
    wait(&mut rt, "back", |s| {
        s.view_state().selected.as_deref() == Some(home.as_str())
    });
    assert!(has_text(&rt, EMPTY_WHY));
    assert!(rt.state.composer_text().ends_with("notes"));

    // Another workspace: the files go all the same.
    let mut rt = rig_on(two_workspaces(), Box::new(FakeDevices::default()), &dir);
    record(&mut rt);
    set_command_hold(true);
    click(&mut rt, SEND);
    press(&mut rt, Key::Command('2'), Mods::CMD);
    set_command_hold(false);
    ready(&mut rt);
    assert!(files(&dir, "wav").is_empty());
}

#[test]
fn quit_during_send_restores_the_preview() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    record(&mut rt);
    set_command_hold(true);
    click(&mut rt, SEND);
    assert!(has_text(&rt, SENDING));
    // The window closes and the app ends without an answer.
    rt.update(ui::on_close);
    drop(rt);
    set_command_hold(false);
    let mut rt = rig_on(demo_state(), Box::new(FakeDevices::default()), &dir);
    settle(&mut rt);
    assert!(has_key(&rt, PREVIEW) && !disabled(&rt, PLAY));
    assert!(!has_text(&rt, SENDING));
}

/// Core knows it was sent, the app has not looked yet: it does not come back.
#[test]
fn quit_takes_a_send_that_is_done() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    record(&mut rt);
    set_command_hold(true);
    click(&mut rt, SEND);
    set_command_hold(false);
    support::wait_state(&mut rt.state, "the outcome", |s| {
        !s.view_state().recordings_sent.is_empty()
    });
    assert_eq!(files(&dir, "wav").len(), 1, "not looked yet");
    rt.update(ui::on_quit);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn a_replaced_core_returns_sending_to_preview() {
    let (_tmp, dir) = scratch();
    let (_tmp, at) = scratch();
    let mut rt = rig_on(two_workspaces(), Box::new(FakeDevices::default()), &dir);
    press(&mut rt, Key::Command('2'), Mods::CMD);
    ready(&mut rt);
    record(&mut rt);
    set_command_hold(true);
    click(&mut rt, SEND);
    assert!(has_text(&rt, SENDING));
    // The session ends.
    for status in [Status::SignedOut { by_user: false }, Status::Ready] {
        rt.state.edit_view(|v| v.status = status);
        rt.invalidate();
        settle(&mut rt);
    }
    assert!(has_key(&rt, PREVIEW) && !has_text(&rt, SENDING));
    assert!(!disabled(&rt, PLAY) && !disabled(&rt, BIN));
    // The workspace is replaced, and leaves the rail; then signed in again.
    click(&mut rt, SEND);
    assert!(has_text(&rt, SENDING));
    let tz = chrono_tz::Tz::UTC;
    rt.state.add_session("TDEMO2", at, NoSessions, tz);
    set_command_hold(false);
    wait(&mut rt, "the workspace gone", |s| {
        s.workspace_teams().0 == ["TDEMO"]
    });
    rt.state.add_second_demo();
    press(&mut rt, Key::Command('2'), Mods::CMD);
    ready(&mut rt);
    assert!(has_key(&rt, PREVIEW) && !has_text(&rt, SENDING));
    assert_eq!(files(&dir, "wav").len(), 1);
}

#[test]
fn a_recording_goes_from_the_button_to_a_sent_message() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    clear(&mut rt);
    // With an attached image.
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend([0, 0, 0, 13]);
    png.extend(b"IHDR");
    png.extend(8u32.to_be_bytes());
    png.extend(8u32.to_be_bytes());
    png.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    let image = ClipboardImage::from_png(png).unwrap();
    rt.paste_content(ClipboardContent::new("").with_image(image));
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "the upload", |s| {
        let strips = &s.view_state().pending_files;
        strips.values().any(|p| p.can_send_files)
    });
    record(&mut rt);
    click(&mut rt, SEND);
    wait(&mut rt, "the message", |s| {
        voice(&s.view_state().messages).is_some()
    });
    let message = voice(&rt.state.view_state().messages).unwrap();
    assert_eq!(message.files.len(), 2);
    assert!(rt.state.view_state().pending_files.is_empty());
    assert!(!has_key(&rt, PREVIEW));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}
