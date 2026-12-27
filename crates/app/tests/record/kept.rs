//! A recording is never lost silently: it comes back after a restart, a message names it, and
//! only the person deletes it.

use super::*;
use rune::MicPermission;
use rusty_slack::ui::MicCapture;
use slack_auth::{SessionStore, StoredSession};
use slack_core::Status;
#[cfg(unix)]
use slack_core::record::NOT_DELETED;
use slack_core::record::{RecordKind, RecordTarget, RecordingStore, SignOutNote};
use std::sync::mpsc::{Sender, channel};

const SIGN_OUT: &str = "sign-out-confirm-signout";

/// A recording an earlier run left in `dir`; `seconds`: it was finished.
pub fn leave(dir: &Path, team: &str, composer: &str, n: u32, seconds: Option<f64>) -> String {
    let store = RecordingStore::new(dir.to_path_buf());
    let id = format!("{n:013}-1-{n:06}");
    let target = RecordTarget {
        team: team.into(),
        composer: composer.into(),
    };
    let entry = store
        .create(&target, RecordKind::Voice, &format!("{id}.wav"))
        .unwrap();
    fs::write(entry.path, b"not a sound").unwrap();
    if let Some(seconds) = seconds {
        store.finish(&id, seconds, &[9, 200]).unwrap();
    }
    id
}

fn holds(dir: &Path, id: &str) -> bool {
    RecordingStore::new(dir.to_path_buf()).holds(id)
}

fn start(state: State, dir: &Path) -> Runtime<State> {
    rig_on(state, Box::new(FakeDevices::default()), dir)
}

/// As [`start`], up to the launch message.
fn start_to_toast(mut state: State, dir: &Path) -> Runtime<State> {
    set_recording(&mut state, Box::new(FakeDevices::default()), dir);
    let mut rt = launch(state, true);
    rt.poll = Some(ui::poll);
    see_toast(&mut rt);
    ready(&mut rt);
    rt
}

pub fn two_workspaces() -> State {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    state
}

/// The first channel the demo opens.
fn open_id() -> String {
    support::channel(&launch(demo_state(), true))
}

pub fn toasts(rt: &Runtime<State>) -> Vec<String> {
    let sent = rt.state.sent_commands().iter();
    sent.filter_map(|c| match c {
        Command::ShowToast { text } | Command::ShowOpenToast { text, .. } => Some(text.clone()),
        _ => None,
    })
    .collect()
}

#[cfg(unix)]
fn mode(dir: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_restart_shows_the_preview_again() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    click(&mut rt, MIC);
    run(&mut rt, 2.5, 0.05);
    // Quit while it records.
    rt.update(ui::on_quit);
    drop(rt);
    let mut rt = start(demo_state(), &dir);
    settle(&mut rt);
    assert!(has_key(&rt, PLAY) && has_text(&rt, "0:03"));
    assert!(disabled(&rt, MIC), "one recording per composer");
    click(&mut rt, BIN);
    assert!(!has_key(&rt, PLAY) && !disabled(&rt, MIC));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

/// A state whose restore waits until the returned sender is dropped.
fn stuck() -> (tempfile::TempDir, Runtime<State>, Sender<()>) {
    let (tmp, at) = scratch();
    let (hold, go) = channel();
    let mut state = demo_state();
    state.set_recording_held(Box::new(FakeDevices::default()), at, go);
    state.set_recording_supported(true);
    let mut rt = launch(state, true);
    rt.poll = Some(ui::poll);
    wait(&mut rt, "the channel", |s| {
        !s.view_state().messages.is_empty()
    });
    (tmp, rt, hold)
}

#[test]
fn restore_runs_off_the_ui_thread() {
    // The window came up and loaded its channel while the folder is still being read.
    let (_tmp, mut rt, hold) = stuck();
    assert!(!rt.state.recordings_restored());
    drop(hold);
    ready(&mut rt);
    assert!(toasts(&rt).is_empty());
}

#[test]
fn recording_is_off_until_restore_is_done() {
    let (_tmp, mut rt, hold) = stuck();
    assert!(disabled(&rt, MIC));
    click(&mut rt, "composer-plus");
    assert!(disabled(&rt, "record-audio"));
    esc(&mut rt);
    drop(hold);
    ready(&mut rt);
    click(&mut rt, MIC);
    assert!(has_key(&rt, STOP));
}

/// A folder that lists nothing: the restore fails, a new recording still works.
#[cfg(unix)]
#[test]
fn a_failed_restore_says_so_and_recording_works() {
    let (_tmp, dir) = scratch();
    let id = leave(&dir, "TDEMO", &open_id(), 1, Some(4.0));
    mode(&dir, 0o300);
    let mut rt = start_to_toast(demo_state(), &dir);
    let said = "Couldn't read your unsent recordings. They are kept.";
    // [`see_toast`] saw it drawn.
    assert_eq!(toasts(&rt), [said]);
    click(&mut rt, MIC);
    assert!(has_key(&rt, STOP));
    drop(rt);
    mode(&dir, 0o700);
    assert!(holds(&dir, &id));
}

#[test]
fn a_broken_file_shows_and_can_be_removed() {
    let (_tmp, dir) = scratch();
    let id = leave(&dir, "TDEMO", &open_id(), 1, None);
    let mut rt = start(demo_state(), &dir);
    assert!(has_key(&rt, PREVIEW) && has_text(&rt, "0:00"));
    assert!(holds(&dir, &id));
    click(&mut rt, BIN);
    assert!(!has_key(&rt, PREVIEW));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn one_launch_message_names_the_conversation() {
    let (_tmp, dir) = scratch();
    leave(&dir, "TDEMO", &open_id(), 1, Some(4.0));
    leave(&dir, "TDEMO", &open_id(), 2, Some(4.0));
    // The newest one is a thread's.
    leave(&dir, "TDEMO", "CDEMOGEN:1.5", 3, Some(4.0));
    let mut state = demo_state();
    set_recording(&mut state, Box::new(FakeDevices::default()), &dir);
    let mut rt = launch(state, true);
    rt.poll = Some(ui::poll);
    let mut spoken = heard(&mut rt, 0.1);
    support::wait_state(&mut rt.state, "the recordings", |s| {
        s.recordings_restored() && s.view_state().status == Status::Ready
    });
    rt.invalidate();
    spoken.extend(heard(&mut rt, 0.05));
    see_toast(&mut rt);
    spoken.extend(heard(&mut rt, 1.0));
    let said = "Unsent recordings in a thread in #general and 2 more";
    assert!(has_text(&rt, said));
    assert_eq!(spoken, [said]);
    assert_eq!(toasts(&rt), [said], "once");
}

/// "Open" goes to the thread, in another workspace too.
#[test]
fn the_launch_message_opens_its_composer() {
    let (_tmp, dir) = scratch();
    leave(&dir, "TDEMO2", "CNWLGEN:1.5", 1, Some(4.0));
    let mut rt = start_to_toast(two_workspaces(), &dir);
    let name = rt.state.view_in("TDEMO2").unwrap().workspace_name.clone();
    assert!(
        toasts(&rt)[0].ends_with(&format!(" ({name})")),
        "{:?}",
        toasts(&rt)
    );
    click(&mut rt, "toast-undo");
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    let opened = |c: &Command| matches!(c, Command::OpenThread { channel, ts } if channel == "CNWLGEN" && ts == "1.5");
    assert_eq!(count(&rt, opened), 1);
}

struct Full;

impl Devices for Full {
    fn permission(&self, _: RecordKind) -> MicPermission {
        MicPermission::Granted
    }
    fn request(&self, _: RecordKind, _: devices::Answer) {
        unreachable!("it was answered before");
    }
    fn open_settings(&self, _: RecordKind) {}
    fn mic(&self, _: &Path) -> Box<dyn MicCapture> {
        unreachable!("no room for a recording");
    }
    fn free_bytes(&self, _: &RecordingStore) -> Option<u64> {
        Some(49_999_999)
    }
}

#[test]
fn low_disk_refuses_to_start() {
    let (_tmp, mut rt, dir) = rig(Box::new(Full));
    click(&mut rt, MIC);
    assert!(has_text(&rt, "Not enough free space to record"));
    assert!(!has_key(&rt, STOP) && !has_key(&rt, RETRY));
    assert!(files(&dir, "json").is_empty());
    click(&mut rt, DISMISS);
    assert!(!disabled(&rt, MIC));
}

/// Opens the sign-out confirm of the active workspace.
fn ask(rt: &mut Runtime<State>) {
    let (teams, active) = rt.state.workspace_teams();
    click(rt, &format!("workspace-tile-{}", teams[active]));
    click(rt, "workspace-menu-signout");
}

fn signed_out(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::SignOut))
}

#[test]
fn sign_out_by_the_user_deletes_that_teams_recordings() {
    let (_tmp, dir) = scratch();
    let old = leave(&dir, "TDEMO", "CDEMOGEN", 1, Some(4.0));
    let other = leave(&dir, "TDEMO2", "CNWLGEN", 2, Some(4.0));
    let mut rt = start(two_workspaces(), &dir);
    // One more that runs right now.
    click(&mut rt, MIC);
    run(&mut rt, 1.0, 0.05);
    assert_eq!(files(&dir, "wav").len(), 3);
    ask(&mut rt);
    assert!(has_text(&rt, SignOutNote::Deletes.text()));
    click(&mut rt, "sign-out-confirm-cancel");
    assert_eq!(files(&dir, "wav").len(), 3, "cancelled");
    ask(&mut rt);
    click(&mut rt, SIGN_OUT);
    assert_eq!(signed_out(&rt), 1);
    assert!(!ticking(&rt), "the microphone is off");
    assert!(!holds(&dir, &old) && holds(&dir, &other));
    assert_eq!(files(&dir, "wav").len(), 1);
    assert_eq!(files(&dir, "json").len(), 1);
    wait(&mut rt, "the workspace gone", |s| {
        s.workspace_teams().0 == ["TDEMO2"]
    });
}

#[test]
fn the_sign_out_confirm_names_recordings_only_when_there_are_some() {
    let (_tmp, dir) = scratch();
    leave(&dir, "TDEMO2", "CNWLGEN", 1, Some(4.0));
    let mut rt = start(two_workspaces(), &dir);
    ask(&mut rt);
    assert!(has_text(&rt, SignOutNote::None.text()));
}

#[cfg(unix)]
#[test]
fn a_sign_out_that_cannot_delete_asks_again() {
    let (_tmp, dir) = scratch();
    let id = leave(&dir, "TDEMO", &open_id(), 1, Some(4.0));
    let mut rt = start(two_workspaces(), &dir);
    mode(&dir, 0o500);
    ask(&mut rt);
    said(&mut rt);
    click(&mut rt, SIGN_OUT);
    assert_eq!(signed_out(&rt), 0, "the files go first");
    assert!(has_text(&rt, SignOutNote::Failed.text()));
    assert_eq!(said(&mut rt), [SignOutNote::Failed.text()]);
    // Staying keeps it in sight.
    click(&mut rt, "sign-out-confirm-cancel");
    assert!(has_key(&rt, PREVIEW) && holds(&dir, &id));
    ask(&mut rt);
    click(&mut rt, SIGN_OUT);
    click(&mut rt, SIGN_OUT);
    assert_eq!(signed_out(&rt), 1, "the user decided");
    mode(&dir, 0o700);
    assert!(holds(&dir, &id));
}

/// No saved session: what a workspace has after it expired and its secret went.
pub struct NoSessions;

impl SessionStore for NoSessions {
    fn save(&self, _: &StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn load_all(&self) -> slack_auth::Result<Vec<StoredSession>> {
        Ok(Vec::new())
    }
    fn load(&self, _: &str) -> slack_auth::Result<Option<StoredSession>> {
        Ok(None)
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        Ok(())
    }
}

#[test]
fn an_expired_session_keeps_them_and_sign_in_shows_them_again() {
    let (_tmp, dir) = scratch();
    let (_tmp, data) = scratch();
    let mut rt = start(two_workspaces(), &dir);
    press(&mut rt, Key::Command('2'), Mods::CMD);
    ready(&mut rt);
    click(&mut rt, MIC);
    run(&mut rt, 1.0, 0.05);
    // It ends while it records.
    let set = |rt: &mut Runtime<State>, status: Status| {
        rt.state.edit_view(|v| v.status = status);
        rt.invalidate();
        settle(rt);
    };
    set(&mut rt, Status::SignedOut { by_user: false });
    assert!(!ticking(&rt));
    assert!(!has_key(&rt, PREVIEW) && disabled(&rt, MIC), "hidden");
    assert_eq!(files(&dir, "wav").len(), 1);
    set(&mut rt, Status::Ready);
    assert!(has_key(&rt, PREVIEW));
    // The workspace is replaced, and leaves the rail.
    let tz = chrono_tz::Tz::UTC;
    rt.state.add_session("TDEMO2", data, NoSessions, tz);
    wait(&mut rt, "the workspace gone", |s| {
        s.workspace_teams().0 == ["TDEMO"]
    });
    assert!(!has_key(&rt, PREVIEW));
    assert_eq!(files(&dir, "wav").len(), 1);
    // Signed in again.
    rt.state.add_second_demo();
    press(&mut rt, Key::Command('2'), Mods::CMD);
    ready(&mut rt);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    assert!(has_key(&rt, PREVIEW));
}

#[test]
fn a_signed_out_workspaces_recordings_stay_hidden() {
    let (_tmp, dir) = scratch();
    let id = leave(&dir, "TDEMO2", "CNWLGEN", 1, Some(4.0));
    let mut rt = start(demo_state(), &dir);
    settle(&mut rt);
    assert!(!has_key(&rt, PREVIEW) && toasts(&rt).is_empty());
    assert!(holds(&dir, &id));
    // Named once it is signed in.
    rt.state.add_second_demo();
    wait(&mut rt, "the second workspace", |s| {
        s.view_in("TDEMO2")
            .is_some_and(|v| v.status == Status::Ready)
    });
    assert_eq!(toasts(&rt).len(), 1);
}

#[test]
fn the_next_recording_of_a_composer_shows_once_the_first_is_gone() {
    let (_tmp, dir) = scratch();
    let first = leave(&dir, "TDEMO", &open_id(), 1, Some(4.0));
    let next = leave(&dir, "TDEMO", &open_id(), 2, Some(7.0));
    let mut rt = start(demo_state(), &dir);
    assert!(has_text(&rt, "0:04") && !has_text(&rt, "0:07"));
    // A double click takes one.
    rt.click(BIN);
    step(&mut rt, 0.05);
    rt.click(BIN);
    settle(&mut rt);
    assert!(has_text(&rt, "0:07"));
    assert!(!holds(&dir, &first) && holds(&dir, &next));
    // By keyboard the focus is on the next one's Play, not on its bin.
    let third = leave(&dir, "TDEMO", &open_id(), 3, Some(9.0));
    drop(rt);
    let mut rt = start(demo_state(), &dir);
    tab_to(&mut rt, BIN);
    enter(&mut rt);
    assert!(has_text(&rt, "0:09"));
    assert_eq!(focused_key(&rt).as_deref(), Some(PLAY));
    assert!(holds(&dir, &third));
}

#[test]
fn a_double_click_on_stop_keeps_the_recording() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    click(&mut rt, MIC);
    run(&mut rt, 1.0, 0.05);
    let (x, y) = rt.find(STOP).unwrap();
    for _ in 0..2 {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        run(&mut rt, 0.2, 0.05);
    }
    assert!(has_key(&rt, PREVIEW));
    assert_eq!(files(&dir, "wav").len(), 1);
}

#[cfg(unix)]
#[test]
fn a_delete_that_fails_says_so_and_keeps_the_card() {
    let (_tmp, dir) = scratch();
    let id = leave(&dir, "TDEMO", &open_id(), 1, Some(4.0));
    let mut rt = start(demo_state(), &dir);
    said(&mut rt);
    mode(&dir, 0o500);
    click(&mut rt, BIN);
    assert!(has_key(&rt, PREVIEW) && holds(&dir, &id));
    assert_eq!(said(&mut rt), [NOT_DELETED]);
    assert_eq!(toasts(&rt).last().map(String::as_str), Some(NOT_DELETED));
    mode(&dir, 0o700);
    click(&mut rt, BIN);
    assert!(!has_key(&rt, PREVIEW) && !holds(&dir, &id));
}

#[test]
fn after_a_restart_a_started_send_is_named_on_its_card() {
    const MAYBE: &str =
        "This may have been sent already. Check the conversation before you send it again.";
    for started in [false, true] {
        let (_tmp, dir) = scratch();
        let id = leave(&dir, "TDEMO", &open_id(), 1, Some(4.0));
        if started {
            let store = RecordingStore::new(dir.to_path_buf());
            store.set_send_started(&id, true).unwrap();
        }
        let rt = start_to_toast(demo_state(), &dir);
        assert!(has_key(&rt, PREVIEW));
        assert_eq!(has_text(&rt, MAYBE), started);
        let toast = &toasts(&rt)[0];
        assert_eq!(toast.ends_with("It may have been sent already."), started);
        assert!(!disabled(&rt, "composer-send"));
    }
}

/// The "Drafts & sent" count in the sidebar.
fn drafts_count(rt: &Runtime<State>) -> usize {
    let items = &rt.state.view_state().top_items;
    let item = items.iter().find(|t| t.title == "Drafts & sent");
    item.expect("always listed").plain
}

#[test]
fn an_unsent_recording_is_listed_in_its_workspace_and_delete_discards_it() {
    let (_tmp, dir) = scratch();
    let old = leave(&dir, "TDEMO", "CDEMORND", 1, Some(4.0));
    let other = leave(&dir, "TDEMO2", "CNWLGEN", 2, Some(4.0));
    let mut rt = start(two_workspaces(), &dir);
    click(&mut rt, "top-drafts");
    // The recordings the drafts list shows.
    let listed = |s: &State| -> Vec<String> {
        let view = s.view_state().view.as_ref();
        let rows = view.map_or(&[][..], |d| d.drafts()).iter();
        rows.filter_map(|r| r.recording.as_ref().map(|x| x.id.clone()))
            .collect()
    };
    let mine = old.clone();
    wait(&mut rt, "the recording's row", move |s| {
        listed(s) == [mine.clone()]
    });
    assert!(has_text(&rt, "Voice clip, 0:04"));
    let view = rt.state.view_state().view.as_ref().unwrap();
    assert_eq!(drafts_count(&rt), view.drafts().len());
    let before = drafts_count(&rt);
    support::hover(&mut rt, "draft-open-CDEMORND");
    settle(&mut rt);
    click(&mut rt, "draft-delete-CDEMORND");
    assert!(has_text(
        &rt,
        "Its recording is deleted too. This cannot be undone."
    ));
    assert!(holds(&dir, &old), "asked first");
    click(&mut rt, "draft-delete-confirm-delete");
    wait(&mut rt, "the row to go", move |s| listed(s).is_empty());
    assert_eq!(drafts_count(&rt), before - 1);
    assert!(!holds(&dir, &old) && holds(&dir, &other));
}
