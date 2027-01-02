//! The microphone is never on without a visible recorder: what hides the message box stops the
//! recording and keeps it, and what leaves the card in sight does not.

use super::devices::{Answer, ByHand, Prompt};
use super::*;
use rune::{MicPermission, PowerEvent, RecorderState};
use rusty_slack::ui::MicCapture;
use slack_core::record::RecordKind;
use slack_core::{GifOpen, Status};
use std::sync::Arc;

const CMD_SHIFT: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

/// The fake microphone, recording in the channel for a second.
fn recording() -> (tempfile::TempDir, Runtime<State>, PathBuf) {
    let (tmp, mut rt, dir) = fake(FakeMicrophone::default());
    record(&mut rt, MIC);
    (tmp, rt, dir)
}

fn record(rt: &mut Runtime<State>, mic: &str) {
    click(rt, mic);
    run(rt, 1.0, 0.05);
    assert!(ticking(rt), "recording");
}

/// The one recording of `dir` ended and its sidecar says so.
fn finished(dir: &Path) -> bool {
    let sidecar = fs::read_to_string(&files(dir, "json")[0]).unwrap();
    sidecar.contains("\"finished\":true")
}

/// The recording whose Stop is `stop` still runs.
fn goes_on(rt: &Runtime<State>, dir: &Path, stop: &str) -> bool {
    has_key(rt, stop) && ticking(rt) && !finished(dir)
}

/// The device stopped, the file and its finished sidecar are there and no wake is armed.
fn kept(rt: &Runtime<State>, dir: &Path, what: &str) {
    let wav = files(dir, "wav");
    assert_eq!(wav.len(), 1, "{what}: the file");
    assert!(fs::metadata(&wav[0]).unwrap().len() > 44, "{what}");
    assert!(finished(dir), "{what}: the sidecar");
    assert!(!ticking(rt), "{what}: no wake");
}

fn cmd(rt: &mut Runtime<State>, c: char, mods: Mods) {
    press(rt, Key::Command(c), mods);
    settle(rt);
}

fn open_channel(rt: &mut Runtime<State>, id: &'static str) {
    rt.click(id);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(id) && !s.view_state().messages.is_empty()
    });
}

#[test]
fn channel_switch_stops_and_keeps() {
    let (_tmp, mut rt, dir) = recording();
    let first = support::channel(&rt);
    open_channel(&mut rt, "CDEMOGEN");
    kept(&rt, &dir, "another channel");
    assert!(!has_key(&rt, PLAY) && !disabled(&rt, MIC));
    rt.click(&first);
    wait(&mut rt, "the first channel", |s| {
        s.view_state().selected.as_ref() == Some(&first)
    });
    assert!(has_key(&rt, PLAY), "the preview waits there");
}

#[test]
fn workspace_switch_stops_and_keeps() {
    let (_tmp, dir) = scratch();
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = rig_on(state, Box::new(FakeDevices::default()), &dir);
    record(&mut rt, MIC);
    cmd(&mut rt, '2', Mods::CMD);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    kept(&rt, &dir, "another workspace");
    assert!(!has_key(&rt, PLAY));
    cmd(&mut rt, '1', Mods::CMD);
    assert!(has_key(&rt, PLAY));
}

#[test]
fn closing_the_thread_stops_and_keeps() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    open_thread(&mut rt);
    record(&mut rt, "thread-composer-mic");
    // A view beside the thread leaves its message box.
    cmd(&mut rt, 'a', CMD_SHIFT);
    assert!(goes_on(&rt, &dir, "thread-record-stop"));
    cmd(&mut rt, '.', Mods::CMD);
    wait(&mut rt, "the thread closed", |s| {
        s.view_state().thread.is_none()
    });
    kept(&rt, &dir, "the thread closed");
}

/// Suggestions left open in a reply box go with its thread: Esc still stops the channel's
/// recording.
#[test]
fn suggestions_of_a_closed_thread_do_not_take_esc() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    open_thread(&mut rt);
    settle(&mut rt);
    rt.click("thread-composer-input");
    type_text(&mut rt, "@");
    wait(&mut rt, "the suggestions", |s| {
        s.autocomplete_list().is_some()
    });
    record(&mut rt, MIC);
    cmd(&mut rt, '.', Mods::CMD);
    wait(&mut rt, "the thread closed", |s| {
        s.view_state().thread.is_none()
    });
    assert!(goes_on(&rt, &dir, STOP));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    kept(&rt, &dir, "Esc");
}

#[test]
fn a_thread_that_covers_the_channel_stops_the_channels_only() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    open_thread(&mut rt);
    record(&mut rt, MIC);
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(&mut rt);
    kept(&rt, &dir, "the covered channel");
    // The thread's card is drawn anew where it covers: its recording goes on.
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    open_thread(&mut rt);
    record(&mut rt, "thread-composer-mic");
    for width in [1000.0, 1200.0] {
        rt.set_viewport((width, 800.0), 1.0);
        run(&mut rt, 2.0, 0.05);
        assert!(goes_on(&rt, &dir, "thread-record-stop"), "{width}");
    }
    // A view that opens closes a covering thread before core knows.
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(&mut rt);
    rt.key(rune::KeyEvent {
        key: Key::Command('n'),
        mods: Mods::CMD,
    });
    step(&mut rt, 0.0);
    assert!(finished(&dir), "at once");
}

#[test]
fn a_view_or_search_stops_and_keeps() {
    let (_tmp, mut rt, dir) = recording();
    cmd(&mut rt, 'a', CMD_SHIFT);
    wait(&mut rt, "unreads", |s| s.view_state().view.is_some());
    kept(&rt, &dir, "a view");

    let (_tmp, mut rt, dir) = recording();
    cmd(&mut rt, 'g', Mods::CMD);
    type_text(&mut rt, "engine");
    settle(&mut rt);
    assert!(has_key(&rt, STOP), "typing hides nothing");
    enter(&mut rt);
    wait(&mut rt, "results", |s| s.view_state().search.is_some());
    kept(&rt, &dir, "the search results");
}

#[test]
fn the_new_message_pane_stops_and_keeps() {
    let (_tmp, mut rt, dir) = recording();
    cmd(&mut rt, 'n', Mods::CMD);
    assert!(has_key(&rt, "new-message-to"));
    kept(&rt, &dir, "New message");
}

#[test]
fn the_sign_in_screen_stops_and_keeps() {
    for status in [Status::NoSession, Status::SignedOut { by_user: false }] {
        let (_tmp, mut rt, dir) = recording();
        rt.state.edit_view(|v| v.status = status.clone());
        rt.state.edit_view_in("TDEMO", |v| v.status = status);
        rt.invalidate();
        settle(&mut rt);
        assert!(!has_key(&rt, "composer"), "the sign-in screen");
        kept(&rt, &dir, "sign-in");
    }
}

/// Runs `hook` on a recording: it is kept before the next frame.
fn at_once(
    what: &str,
    hook: impl FnOnce(&mut State, &mut rune::Tx),
) -> (tempfile::TempDir, Runtime<State>) {
    let (tmp, mut rt, dir) = recording();
    // Without the poll the hook alone must do it.
    rt.poll = None;
    rt.update(hook);
    assert!(finished(&dir), "{what}: at once");
    settle(&mut rt);
    kept(&rt, &dir, what);
    rt.poll = Some(ui::poll);
    (tmp, rt)
}

#[test]
fn closing_the_window_stops_and_keeps() {
    let (_tmp, mut rt) = at_once("closed", ui::on_close);
    // The app stays: the preview is there when the window is back.
    rt.update(|s, tx| ui::on_visibility(s, true, tx));
    settle(&mut rt);
    assert!(has_key(&rt, PLAY));
}

#[test]
fn a_hidden_window_stops_and_keeps() {
    let (_tmp, _rt) = at_once("hidden", |s, tx| ui::on_visibility(s, false, tx));
    // As the system reports it, with the poll alone.
    let (_tmp, mut rt, dir) = recording();
    rt.set_live_visible(false);
    settle(&mut rt);
    kept(&rt, &dir, "hidden, by the poll");
}

#[test]
fn sleep_lock_and_user_switch_stop_and_keep() {
    for event in [
        PowerEvent::WillSleep,
        PowerEvent::ScreenLocked,
        PowerEvent::SessionInactive,
    ] {
        let (_tmp, mut rt) = at_once(&format!("{event:?}"), |s, tx| ui::on_power(s, event, tx));
        // Whatever comes back, or nothing: the next recording works.
        click(&mut rt, BIN);
        click(&mut rt, MIC);
        run(&mut rt, 1.0, 0.05);
        assert!(has_key(&rt, STOP), "{event:?}");
        rt.update(|s, tx| ui::on_power(s, PowerEvent::ScreenUnlocked, tx));
        settle(&mut rt);
        assert!(has_key(&rt, STOP), "{event:?}: coming back stops nothing");
    }
}

#[test]
fn a_dialog_on_top_keeps_recording() {
    let (_tmp, mut rt, dir) = recording();
    // The status dialog leaves the card in sight in a large window, not in this one.
    rt.set_viewport((1600.0, 1100.0), 1.0);
    cmd(&mut rt, 'y', CMD_SHIFT);
    assert!(rt.state.status_modal_fields().is_some());
    run(&mut rt, 2.0, 0.05);
    assert!(goes_on(&rt, &dir, STOP));
    // So do a menu and an open list.
    esc(&mut rt);
    rt.set_viewport((1200.0, 800.0), 1.0);
    settle(&mut rt);
    click(&mut rt, "composer-plus");
    run(&mut rt, 2.0, 0.05);
    assert!(has_key(&rt, "upload-menu"));
    esc(&mut rt);
    write(&mut rt, INPUT, "@");
    run(&mut rt, 2.0, 0.05);
    assert!(goes_on(&rt, &dir, STOP));
}

#[test]
fn a_dialog_that_hides_the_whole_card_stops_and_keeps() {
    let (_tmp, mut rt, dir) = recording();
    cmd(&mut rt, 'l', CMD_SHIFT);
    assert!(has_key(&rt, "channel-browser"));
    kept(&rt, &dir, "the channel browser");

    let (_tmp, mut rt, dir) = recording();
    click(&mut rt, "sidebar-manage");
    click(&mut rt, "manage-bulk");
    assert!(has_key(&rt, "bulk-manage"));
    run(&mut rt, 2.0, 0.05);
    kept(&rt, &dir, "bulk manage");

    // Preferences leave the card in sight in a large window, not in the smallest.
    let (_tmp, mut rt, dir) = recording();
    rt.set_viewport((1600.0, 1100.0), 1.0);
    cmd(&mut rt, ',', Mods::CMD);
    run(&mut rt, 2.0, 0.05);
    assert!(goes_on(&rt, &dir, STOP));
    rt.set_viewport(slack_core::MIN_WINDOW, 1.0);
    settle(&mut rt);
    kept(&rt, &dir, "preferences in a small window");

    // At the usual size the status dialog covers the recorder.
    let (_tmp, mut rt, dir) = recording();
    rt.set_viewport((1200.0, 800.0), 1.0);
    cmd(&mut rt, 'y', CMD_SHIFT);
    assert!(rt.state.status_modal_fields().is_some());
    run(&mut rt, 2.0, 0.05);
    kept(&rt, &dir, "the status dialog");
}

#[test]
fn a_zoomed_card_is_in_sight() {
    let (_tmp, mut rt, dir) = recording();
    for _ in 0..3 {
        cmd(&mut rt, '=', Mods::CMD);
    }
    run(&mut rt, 2.0, 0.05);
    assert!(goes_on(&rt, &dir, STOP));
}

#[test]
fn the_image_viewer_stops_and_keeps() {
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    open_channel(&mut rt, "CDEMODSN");
    let (ts, id) = {
        let messages = &rt.state.view_state().messages;
        let mut images = messages.iter().rev().flat_map(|m| {
            let files = m.files.iter().filter(|f| f.preview.is_some());
            files.map(|f| (m.ts.clone(), f.id.clone()))
        });
        images.next().expect("an image")
    };
    record(&mut rt, MIC);
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle(&mut rt);
    click(&mut rt, &format!("preview-{id}"));
    assert!(has_key(&rt, "viewer"));
    kept(&rt, &dir, "the viewer");
}

#[test]
fn the_large_clip_view_stops_and_keeps() {
    let (_tmp, dir) = scratch();
    let (mut rt, _players) = clip_rig::tall();
    set_recording(&mut rt.state, Box::new(FakeDevices::default()), &dir);
    rt.poll = Some(ui::poll);
    ready(&mut rt);
    let clip = clip_rig::VIDEO;
    clip_rig::play(&mut rt, clip);
    record(&mut rt, MIC);
    assert!(goes_on(&rt, &dir, STOP), "a paused clip hides nothing");
    click(&mut rt, &format!("clip-large-{clip}"));
    assert_eq!(rt.state.viewer_file(), Some(clip));
    assert!(finished(&dir));
}

#[test]
fn the_composers_picker_stops_and_keeps() {
    let (_tmp, mut rt, dir) = recording();
    click(&mut rt, "composer-emoji");
    assert!(has_key(&rt, "emoji-search"));
    kept(&rt, &dir, "the emoji picker");
    esc(&mut rt);
    assert!(has_key(&rt, PLAY));

    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    wait(&mut rt, "the GIF pref", |s| s.view_state().gifs_allowed);
    record(&mut rt, MIC);
    click(&mut rt, "composer-plus");
    // Its grid loads a row at a time: not waited for.
    rt.click("attach-gif");
    support::settle_frames(&mut rt);
    kept(&rt, &dir, "the GIF picker");

    // The answer to `/gif` opens it as a click does.
    let (_tmp, mut rt, dir) = recording();
    let mut view = rt.state.view_state().clone();
    view.gif_open = Some(GifOpen {
        seq: 1,
        key: support::channel(&rt),
        query: "ship it".into(),
        window: None,
    });
    rt.state.publish_view(Arc::new(view));
    rt.invalidate();
    settle(&mut rt);
    kept(&rt, &dir, "/gif");

    // The other message box's picker leaves the card in sight.
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
    open_thread(&mut rt);
    record(&mut rt, "thread-composer-mic");
    click(&mut rt, "composer-emoji");
    run(&mut rt, 2.0, 0.05);
    assert!(has_key(&rt, "emoji-search"));
    assert!(goes_on(&rt, &dir, "thread-record-stop"));
}

/// No flag says so: the card is just not drawn, as under a surface nobody thought of.
#[test]
fn a_card_that_is_not_drawn_stops_and_keeps() {
    let (_tmp, mut rt, dir) = recording();
    rt.set_viewport((1200.0, 60.0), 1.0);
    settle(&mut rt);
    kept(&rt, &dir, "no room for the card");
    rt.set_viewport((1200.0, 800.0), 1.0);
    settle(&mut rt);
    assert!(has_key(&rt, PLAY));
}

#[test]
fn a_recording_right_after_the_bin_goes_on() {
    let (_tmp, mut rt, dir) = recording();
    rt.click(BIN);
    step(&mut rt, 1.0 / 60.0);
    rt.click(MIC);
    run(&mut rt, 2.0, 0.05);
    assert!(goes_on(&rt, &dir, STOP));
}

#[test]
fn a_hidden_prompt_is_dropped_and_its_late_yes_starts_nothing() {
    type Hide = fn(&mut Runtime<State>);
    let ways: [(&str, Hide); 2] = [
        ("a channel", |rt| open_channel(rt, "CDEMOGEN")),
        ("the window", |rt| {
            rt.update(|s, tx| ui::on_visibility(s, false, tx))
        }),
    ];
    for (what, hide) in ways {
        let answer = Rc::new(RefCell::new(None::<Answer>));
        let mics = Rc::new(RefCell::new(0));
        let (_tmp, mut rt, dir) = rig(Box::new(Prompt {
            answer: answer.clone(),
            mics: mics.clone(),
        }));
        click(&mut rt, MIC);
        assert!(has_text(&rt, "Waiting for permission"));
        hide(&mut rt);
        let yes = answer.borrow_mut().take().unwrap();
        yes(MicPermission::Granted);
        settle(&mut rt);
        assert_eq!(*mics.borrow(), 0, "{what}");
        assert!(files(&dir, "json").is_empty(), "{what}");
        assert!(!has_text(&rt, "Waiting for permission"), "{what}");
    }
}

#[test]
fn a_start_that_is_hidden_is_cancelled() {
    let mic = ByHand::new();
    let (_tmp, mut rt, dir) = rig(Box::new(mic.clone()));
    click(&mut rt, MIC);
    assert_eq!(files(&dir, "json").len(), 1);
    rt.update(|s, tx| ui::on_visibility(s, false, tx));
    settle(&mut rt);
    let stops = mic.stops.load(Ordering::Relaxed);
    assert_eq!(stops, 0, "cancelled, not stopped");
    assert_ne!(mic.state(), RecorderState::Starting);
    assert!(files(&dir, "json").is_empty());
    assert!(!has_key(&rt, PLAY) && !disabled(&rt, MIC));
}

#[test]
fn a_stop_that_fails_keeps_the_recording_and_its_length() {
    // With a file, one without data and none.
    let files_and_notes: [(Option<&[u8]>, &str); 3] = [
        (Some(b"sound"), SAVE_FAILED),
        (Some(b""), LOST),
        (None, LOST),
    ];
    for (file, note) in files_and_notes {
        let mic = ByHand::new();
        let (_tmp, mut rt, dir) = rig(Box::new(mic.clone()));
        click(&mut rt, MIC);
        mic.becomes(RecorderState::Recording);
        settle(&mut rt);
        if let Some(data) = file {
            let sidecar = files(&dir, "json").remove(0);
            fs::write(sidecar.with_extension("m4a"), data).unwrap();
        }
        rt.update(|s, tx| ui::on_visibility(s, false, tx));
        settle(&mut rt);
        assert_eq!(mic.stops.load(Ordering::Relaxed), 1);
        assert!(has_key(&rt, PLAY) && has_text(&rt, note), "{file:?}");
        assert!(has_text(&rt, "0:02"), "the last time read");
        assert_eq!(files(&dir, "json").len(), 1);
        assert!(!ticking(&rt));
    }
}

/// Notes whether the demo's media was still there when it was stopped.
struct Watched(Rc<RefCell<Vec<bool>>>, Box<dyn MicCapture>, PathBuf);

impl MicCapture for Watched {
    fn file_ext(&self) -> &str {
        self.1.file_ext()
    }
    fn start(&self) {
        self.1.start();
    }
    fn stop(&self) -> Result<rune::Recording, String> {
        self.0.borrow_mut().push(self.2.exists());
        self.1.stop()
    }
    fn cancel(&self) {
        self.1.cancel();
    }
    fn state(&self) -> RecorderState {
        self.1.state()
    }
    fn elapsed(&self) -> f64 {
        self.1.elapsed()
    }
    fn level(&self) -> f32 {
        self.1.level()
    }
    fn set_waker(&self, waker: rune::Waker) {
        self.1.set_waker(waker);
    }
}

struct WatchedDevices(Rc<RefCell<Vec<bool>>>, PathBuf);

impl Devices for WatchedDevices {
    fn permission(&self, _: RecordKind) -> MicPermission {
        MicPermission::Granted
    }
    fn request(&self, _: RecordKind, _: Answer) {
        unreachable!("it was answered before");
    }
    fn open_settings(&self, _: RecordKind) {}
    fn mic(&self, path: &Path) -> Box<dyn MicCapture> {
        let mic = FakeDevices::default().mic(path);
        Box::new(Watched(self.0.clone(), mic, self.1.clone()))
    }
}

#[test]
fn quit_finalizes_the_file_before_demo_media_goes() {
    let (_tmp, media) = scratch();
    fs::create_dir_all(&media).unwrap();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (_tmp, mut rt, dir) = rig(Box::new(WatchedDevices(seen.clone(), media.clone())));
    rt.state.demo_media = Some(media.clone());
    record(&mut rt, MIC);
    rt.poll = None;
    rt.update(ui::on_quit);
    settle(&mut rt);
    assert_eq!(seen.borrow().first(), Some(&true), "stopped first");
    assert!(!media.exists(), "then the media goes");
    kept(&rt, &dir, "quit");
}

/// Every layer drawn over the window, and whether it stops a recording. A new one is decided
/// here. The poll sees one that covers the card, but takes what spans the whole window for a
/// scrim: such a layer needs its flag in `State::recorder_shown`.
#[test]
fn every_layer_over_the_window_is_judged() {
    const KEEPS: &[&str] = &[
        "status_modal::view",
        "schedule_modal::view",
        "forward::view",
        "snippet_modal::view",
        "profile::edit_dialog",
        "details::view",
        "group::view",
        "add_people::view",
        "menu::view",
        "controls::popover_view",
        "controls::picker_view",
        "controls::confirm_view",
        "broadcast_confirm::view",
        "absent_confirm::view",
        "alt_confirm::view",
        "mark_all_confirm::view",
        "day_jump::calendar",
        "status_modal::calendar",
        "search_pickers::view",
        "views::files_picker",
        "reaction_tip::view",
        "list_over::view",
        "autocomplete::popover",
        "profile::popover",
        "pins::popover",
        "modal::delete_confirm",
        "super::file_delete::confirm",
        "modal::delete_section_confirm",
        "modal::delete_scheduled_confirm",
        "modal::sign_out_confirm",
        "bookmarks::confirm",
        "form_modal::view",
        "details::confirm",
        "link_dialog::view",
        "edit_tabs::view",
        "workspace_menu::popover",
        "nav_bar::popover",
        "new_message::dropdown",
        "channel_browser::view",
        "bulk_manage::view",
        "cleanup::view",
        "super::section_find::view",
        "shortcuts::view",
        "prefs::modal",
        "prefs::picker_view",
        "emoji_add::view",
        "app_dialog::view",
        "toast::over_dialog",
        "super::draft_intent::delete_confirm",
        "quit_confirm::view",
    ];
    const STOPS: &[&str] = &["viewer::view", "emoji_picker::popover"];
    let source = include_str!("../../src/ui/window.rs");
    let layers = source
        .split("\n    let mut over = ")
        .nth(1)
        .expect("the layers");
    let layers = layers.split("\n    root(window, over)\n").next().unwrap();
    let mut drawn: Vec<&str> = (layers.rsplit("(s, t").skip(1))
        .map(|before| {
            let name = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == ':';
            let start = before.rfind(|c| !name(c)).map_or(0, |i| i + 1);
            &before[start..]
        })
        .collect();
    let mut judged: Vec<&str> = KEEPS.iter().chain(STOPS).copied().collect();
    drawn.sort_unstable();
    // The picker has a second place, over the preferences, for a target with no composer.
    drawn.dedup();
    judged.sort_unstable();
    assert_eq!(drawn, judged);
}
