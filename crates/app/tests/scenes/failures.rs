//! Failures and the other states a screen reader is told of: banners, refusals, loads that
//! failed, and pages no other scene opens.

use super::support::{settle, wait};
use super::{cmd, pictures, profile, search_for, type_text};
use rune::{Key, KeyEvent, MicPermission, Mods, Runtime};
use rusty_slack::ui::{self, FakeDevices, State};
use slack_core::record::RecordKind;
use slack_core::{GifStatus, Status};
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    /// The folder of the recordings scene, kept while its app runs.
    static RECORDINGS: RefCell<Option<tempfile::TempDir>> = const { RefCell::new(None) };
}

fn recording(rt: &mut Runtime<State>, devices: FakeDevices) {
    let tmp = tempfile::tempdir().unwrap();
    rt.state
        .set_recording(Box::new(devices), tmp.path().join("recordings"));
    rt.state.set_recording_supported(true);
    RECORDINGS.with(|r| *r.borrow_mut() = Some(tmp));
    rt.on_key = Some(ui::on_key);
    rt.poll = Some(ui::poll);
    wait(rt, "the recordings", |s| s.recordings_restored());
    rt.invalidate();
    settle(rt);
    rt.click("composer-mic");
}

/// The microphone is refused: the card says why.
pub fn record_refused(rt: &mut Runtime<State>) {
    let refused = FakeDevices::default().refuse(RecordKind::Voice, MicPermission::Denied);
    recording(rt, refused);
    settle(rt);
}

/// A voice recording stopped, waiting to be sent.
pub fn record_preview(rt: &mut Runtime<State>) {
    recording(rt, FakeDevices::default());
    wait(rt, "the recording", |s| s.recordings_restored());
    settle(rt);
    rt.click("record-stop");
    settle(rt);
}

pub fn gif_none(rt: &mut Runtime<State>) {
    pictures::gif_picker(rt);
    type_text(rt, "nothing like it");
    wait(rt, "no GIFs", |s| {
        let gifs = s.view_state().gifs.as_ref();
        gifs.is_some_and(|g| g.status == GifStatus::Ready && g.tiles.is_empty())
    });
    settle(rt);
}

pub fn gif_failed(rt: &mut Runtime<State>) {
    pictures::gif_picker(rt);
    rt.state.edit_view(|v| {
        let gifs = Arc::make_mut(v.gifs.as_mut().expect("the GIFs"));
        gifs.status = GifStatus::Failed;
        gifs.tiles.clear();
    });
    rt.invalidate();
    settle(rt);
}

/// An address that is none, after Enter: the dialog says why.
pub fn link_invalid(rt: &mut Runtime<State>) {
    type_text(rt, "See the release notes");
    cmd(rt, 'a');
    rt.key(KeyEvent {
        key: Key::Command('u'),
        mods: Mods {
            shift: true,
            ..Mods::CMD
        },
    });
    rt.frame(1.0 / 60.0);
    type_text(rt, "not an address");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::NONE,
    });
    settle(rt);
}

fn status_is(rt: &mut Runtime<State>, status: Status) {
    rt.state.edit_view(|v| v.status = status);
    rt.invalidate();
    settle(rt);
}

pub fn offline(rt: &mut Runtime<State>) {
    status_is(rt, Status::Offline);
}

pub fn session_ended(rt: &mut Runtime<State>) {
    status_is(rt, Status::SignedOut { by_user: false });
}

fn search_tab(rt: &mut Runtime<State>, tab: &str) {
    search_for(rt, "de");
    rt.click(&format!("search-tab-{tab}"));
    settle(rt);
}

pub fn search_files(rt: &mut Runtime<State>) {
    search_tab(rt, "Files");
}

pub fn search_channels(rt: &mut Runtime<State>) {
    search_tab(rt, "Channels");
}

pub fn search_people(rt: &mut Runtime<State>) {
    search_tab(rt, "People");
}

fn prefs_page(rt: &mut Runtime<State>, page: &str) {
    cmd(rt, ',');
    settle(rt);
    rt.click(&format!("prefs-nav-{page}"));
    settle(rt);
}

pub fn prefs_advanced(rt: &mut Runtime<State>) {
    prefs_page(rt, "advanced");
}

pub fn prefs_accessibility(rt: &mut Runtime<State>) {
    prefs_page(rt, "accessibility");
}

/// A status with an emoji: its button names it.
pub fn status_emoji(rt: &mut Runtime<State>) {
    profile::status(rt);
    settle(rt);
    rt.click("status-preset-0");
    settle(rt);
}
