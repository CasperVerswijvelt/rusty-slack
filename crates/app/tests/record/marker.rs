//! The microphone that marks a conversation or thread holding an unsent recording.

use super::kept::leave;
use super::*;
use slack_core::{ViewKind, ViewStatus};

/// The demo's channel open at start and another one.
const HERE: &str = "CDEMOGEN";
const THERE: &str = "CDEMOENG";

fn open(rt: &mut Runtime<State>, id: &'static str) {
    rt.click(id);
    wait(rt, "the channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(id) && !v.messages.is_empty()
    });
}

fn mic(rt: &Runtime<State>, id: &str) -> bool {
    has_key(rt, &format!("recording-{id}"))
}

fn pencil(rt: &Runtime<State>, id: &str) -> bool {
    has_key(rt, &format!("draft-{id}"))
}

fn row_label(rt: &Runtime<State>, id: &str) -> String {
    info(rt, id).expect("the row").label.expect("a label")
}

/// [`fake`] on #general with an empty box.
fn on_general() -> (tempfile::TempDir, Runtime<State>, PathBuf) {
    let (tmp, mut rt, dir) = fake(FakeMicrophone::default());
    open(&mut rt, HERE);
    rt.update(|s, _| s.set_composer_doc(&slack_core::Doc::default()));
    settle(&mut rt);
    (tmp, rt, dir)
}

#[test]
fn the_row_shows_the_mic_from_stop_until_the_recording_goes() {
    let (_tmp, mut rt, _) = on_general();
    click(&mut rt, MIC);
    run(&mut rt, 1.0, 0.05);
    assert!(!mic(&rt, HERE), "still recording");
    click(&mut rt, STOP);
    assert!(mic(&rt, HERE));
    assert!(row_label(&rt, HERE).ends_with(", unsent recording"));
    open(&mut rt, THERE);
    assert!(mic(&rt, HERE), "after leaving");
    assert!(!mic(&rt, THERE));
    open(&mut rt, HERE);
    click(&mut rt, BIN);
    assert!(!mic(&rt, HERE), "deleted");
    assert!(!row_label(&rt, HERE).contains("unsent recording"));
}

#[test]
fn the_mic_stays_while_sending_and_goes_once_sent() {
    let (_tmp, mut rt, _) = on_general();
    click(&mut rt, MIC);
    run(&mut rt, 1.0, 0.05);
    click(&mut rt, STOP);
    rt.click("composer-send");
    assert!(mic(&rt, HERE), "sending");
    wait(&mut rt, "the outcome", |s| {
        !s.view_state().recordings_sent.is_empty()
    });
    settle(&mut rt);
    assert!(!mic(&rt, HERE), "sent");
}

#[test]
fn the_mic_takes_the_pencils_place() {
    let (_tmp, mut rt, _) = on_general();
    write(&mut rt, INPUT, "half a thought");
    open(&mut rt, THERE);
    assert!(pencil(&rt, HERE));
    open(&mut rt, HERE);
    click(&mut rt, MIC);
    run(&mut rt, 1.0, 0.05);
    open(&mut rt, THERE);
    assert!(mic(&rt, HERE) && !pencil(&rt, HERE));
    let label = row_label(&rt, HERE);
    assert!(label.ends_with(", draft, unsent recording"), "{label}");
}

#[test]
fn a_recording_of_an_earlier_run_marks_its_own_workspaces_row() {
    let (_tmp, dir) = scratch();
    leave(&dir, "TDEMO", THERE, 1, Some(3.0));
    leave(&dir, "TOTHER", HERE, 2, Some(3.0));
    let mut rt = rig_on(demo_state(), Box::new(FakeDevices::default()), &dir);
    settle(&mut rt);
    assert!(mic(&rt, THERE));
    assert!(!mic(&rt, HERE), "another workspace's");
}

fn threads(rt: &mut Runtime<State>) {
    press(rt, Key::Command('t'), Mods::CMD | Mods::SHIFT);
    wait(rt, "the threads", |s| {
        s.view_state().view.as_ref().is_some_and(|d| {
            d.kind == ViewKind::Threads
                && d.state == ViewStatus::Ready
                && d.threads().is_some_and(|t| !t.items.is_empty())
        })
    });
    settle(rt);
}

#[test]
fn a_threads_recording_marks_the_threads_list_and_not_the_channel() {
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    threads(&mut rt);
    let data = rt.state.view_state().view.clone().unwrap();
    let item = &data.threads().unwrap().items[0];
    let (channel, ts) = (item.channel.clone(), item.thread_ts.clone());
    let card = format!("thread-item-{channel}-{ts}");
    let marker = format!("thread-recording-{channel}-{ts}");
    rt.click(&card);
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    click(&mut rt, "thread-composer-mic");
    run(&mut rt, 1.0, 0.05);
    click(&mut rt, "thread-record-stop");
    assert!(!mic(&rt, &channel), "not the channel row");
    threads(&mut rt);
    assert!(has_key(&rt, &marker));
    let spoken = info(&rt, &marker).unwrap().label;
    assert_eq!(spoken.as_deref(), Some("Unsent recording"));
    rt.click(&card);
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    click(&mut rt, "thread-record-discard");
    threads(&mut rt);
    assert!(!has_key(&rt, &marker), "deleted");
}
