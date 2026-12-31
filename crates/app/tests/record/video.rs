//! Video clips on the fake camera.

use super::clip_rig;
use super::*;
use devices::Answer;
use rune::{App, AppSpec, Env, MicPermission};
use rusty_slack::ui::{FakeCamera, MicCapture};
use slack_camera::{CameraCapture, CameraError, CameraState, FinishReason, Frame, Limits};
use slack_core::record::RecordKind;
use std::sync::Arc;

const EARLY: &str = "Recording stopped early. What was recorded is kept.";
const BOX: &str = "record-camera";
/// The preview's play button before it plays.
pub(super) const BIG: &str = "record-big";
const NO_CAMERA_ALLOWED: &str = "Rusty Slack can't use the camera";

/// The conversation the demo opens.
fn open_channel(rt: &Runtime<State>) -> String {
    let selected = rt.state.view_state().selected.clone();
    selected.expect("an open channel")
}

fn film(rt: &mut Runtime<State>) {
    let channel = open_channel(rt);
    film_in(rt, &channel);
}

fn film_in(rt: &mut Runtime<State>, channel: &str) {
    rt.update(|s, tx| s.start_video(channel, tx));
    settle(rt);
}

#[test]
fn the_video_button_records_in_demo() {
    let (_tmp, mut rt, dir) = on(&FakeCamera::default());
    let button = info(&rt, VIDEO).unwrap();
    assert!(!button.disabled);
    assert_eq!(button.help.as_deref(), Some("Record video clip"));
    click(&mut rt, VIDEO);
    assert!(disabled(&rt, VIDEO) && disabled(&rt, MIC));
    run(&mut rt, 1.0, 0.05);
    click(&mut rt, STOP);
    assert!(has_key(&rt, BIG) && kept(&dir));
}

/// `inner` lies inside `outer`.
pub(super) fn within(rt: &Runtime<State>, inner: &str, outer: &str) -> bool {
    let rect = |key| {
        let shown = info(rt, key).unwrap_or_else(|| panic!("{key} not shown"));
        shown.rect
    };
    let ([x, y, w, h], [ox, oy, ow, oh]) = (rect(inner), rect(outer));
    x >= ox && y >= oy && x + w <= ox + ow + 0.5 && y + h <= oy + oh + 0.5
}

#[test]
fn the_camera_box_shows_stop_and_bin() {
    let (_tmp, mut rt, _, camera) = filming();
    assert!(within(&rt, STOP, BOX) && within(&rt, BIN, BOX));
    let group = info(&rt, BOX).unwrap().accessible_name;
    assert_eq!(group.as_deref(), Some("Recording, 0:02"));
    named(&rt, &[(BIN, "Discard recording"), (STOP, "Stop recording")]);
    // While the file closes the box stays, with Stop off.
    click(&mut rt, STOP);
    assert!(has_key(&rt, BOX) && disabled(&rt, STOP) && !disabled(&rt, BIN));
    camera.release_finish();
    settle(&mut rt);
    assert!(!has_key(&rt, BOX) && has_key(&rt, BIG));
}

#[test]
fn the_plus_menu_records_video_in_a_narrow_thread() {
    let (_tmp, mut rt, _) = on(&FakeCamera::default());
    narrow_thread(&mut rt);
    click(&mut rt, "thread-composer-plus");
    click(&mut rt, "record-video");
    assert!(has_key(&rt, "thread-record-stop"));
    assert!(within(&rt, "thread-record-camera", "thread-composer"));
    let [_, _, w, h] = info(&rt, "thread-record-camera").unwrap().rect;
    assert!((w / h - 16.0 / 9.0).abs() < 0.02, "{w} x {h}");
}

#[test]
fn a_covered_camera_box_stops_recording() {
    // In sight it goes on.
    let (_tmp, mut rt, _) = on(&FakeCamera::default());
    click(&mut rt, VIDEO);
    run(&mut rt, 2.0, 0.05);
    assert!(has_key(&rt, STOP) && ticking(&rt));
    // The channel browser lies over it.
    press(
        &mut rt,
        Key::Command('l'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    settle(&mut rt);
    assert!(has_key(&rt, "channel-browser"));
    assert!(has_key(&rt, BIG) && !ticking(&rt));
    // Nothing covers it, but there is no room.
    let (_tmp, mut rt, dir) = on(&FakeCamera::default());
    click(&mut rt, VIDEO);
    run(&mut rt, 1.0, 0.05);
    rt.set_viewport((1200.0, 60.0), 1.0);
    settle(&mut rt);
    assert!(kept(&dir) && !ticking(&rt));
}

#[test]
fn video_records_and_reaches_preview() {
    let camera = FakeCamera::default();
    let (_tmp, mut rt, dir) = on(&camera);
    film(&mut rt);
    run(&mut rt, 2.0, 0.05);
    assert!(has_text(&rt, "0:02"), "the running time");
    assert_eq!(camera.released(), 0);
    click(&mut rt, STOP);
    assert!(has_key(&rt, BIG) && !has_key(&rt, STOP));
    assert_eq!((camera.built(), camera.released()), (1, 1));
    let video = files(&dir, "mov");
    assert_eq!(video.len(), 1);
    assert!(fs::metadata(&video[0]).unwrap().len() > 0);
    let sidecar = fs::read_to_string(&files(&dir, "json")[0]).unwrap();
    assert!(sidecar.contains("\"finished\":true"), "{sidecar}");
    assert!(sidecar.contains("\"Video\""), "{sidecar}");
    assert!(sidecar.contains("\"levels\":[]"), "{sidecar}");
}

/// The demo's open channel with `camera`. Its players are fake: the platform's need a media
/// backend, which not every machine has.
fn on(camera: &FakeCamera) -> (tempfile::TempDir, Runtime<State>, PathBuf) {
    let (tmp, mut rt, dir) = rig(Box::new(FakeDevices::default().with_camera(camera.clone())));
    clip_rig::fake_players(&mut rt.state);
    (tmp, rt, dir)
}

/// `camera` films in the channel for two seconds, and will not close its file when told to.
fn filming() -> (tempfile::TempDir, Runtime<State>, PathBuf, FakeCamera) {
    let camera = FakeCamera::default().with_deadline(Duration::from_secs(600));
    camera.hold_finish();
    let (tmp, mut rt, dir) = on(&camera);
    film(&mut rt);
    run(&mut rt, 1.5, 0.05);
    assert!(has_key(&rt, STOP));
    (tmp, rt, dir, camera)
}

/// The one recording of `dir` has its video and a finished sidecar.
fn kept(dir: &Path) -> bool {
    let (video, sidecar) = (files(dir, "mov"), files(dir, "json"));
    video.len() == 1
        && fs::metadata(&video[0]).unwrap().len() > 0
        && sidecar.len() == 1
        && fs::read_to_string(&sidecar[0])
            .unwrap()
            .contains("\"finished\":true")
}

/// Permissions that are answered when the test says, or were before.
#[derive(Clone, Default)]
struct Asks {
    camera: FakeCamera,
    given: Vec<(RecordKind, MicPermission)>,
    asked: Rc<RefCell<Vec<(RecordKind, Answer)>>>,
    settings: Rc<RefCell<Vec<RecordKind>>>,
}

impl Asks {
    fn given(given: &[(RecordKind, MicPermission)]) -> Self {
        Asks {
            given: given.to_vec(),
            ..Asks::default()
        }
    }

    /// The kinds that wait for an answer.
    fn waiting(&self) -> Vec<RecordKind> {
        self.asked.borrow().iter().map(|(kind, _)| *kind).collect()
    }

    /// Answers the oldest prompt, on the system's thread.
    fn say(&self, rt: &mut Runtime<State>, answer: MicPermission) {
        let (_, done) = self.asked.borrow_mut().remove(0);
        std::thread::spawn(move || done(answer)).join().unwrap();
        settle(rt);
    }
}

impl Devices for Asks {
    fn permission(&self, kind: RecordKind) -> MicPermission {
        let given = self.given.iter().find(|(of, _)| *of == kind);
        given.map_or(MicPermission::Undetermined, |(_, answer)| *answer)
    }
    fn request(&self, kind: RecordKind, done: Answer) {
        self.asked.borrow_mut().push((kind, done));
    }
    fn open_settings(&self, kind: RecordKind) {
        self.settings.borrow_mut().push(kind);
    }
    fn mic(&self, _: &Path) -> Box<dyn MicCapture> {
        unreachable!("a video opens no microphone of its own")
    }
    fn camera(&self) -> Box<dyn CameraCapture> {
        let fake = FakeDevices::default().with_camera(self.camera.clone());
        fake.camera()
    }
}

use MicPermission::{Denied as No, Granted as Yes};
use RecordKind::{Video, Voice};

#[test]
fn it_asks_for_the_camera_then_the_microphone() {
    let asks = Asks::default();
    let (_tmp, mut rt, _) = rig(Box::new(asks.clone()));
    film(&mut rt);
    assert_eq!(asks.waiting(), [Video]);
    asks.say(&mut rt, Yes);
    assert_eq!(asks.waiting(), [Voice]);
    assert!(has_text(&rt, "Waiting for permission"));
    assert_eq!(asks.camera.built(), 0);
    asks.say(&mut rt, Yes);
    assert_eq!(asks.camera.built(), 1);
    assert!(has_key(&rt, STOP));
}

#[test]
fn a_late_answer_starts_nothing() {
    let asks = Asks::default();
    let (_tmp, mut rt, dir) = rig(Box::new(asks.clone()));
    film(&mut rt);
    click(&mut rt, BIN);
    film(&mut rt);
    // The first one's camera answer, while the second one asks.
    asks.say(&mut rt, Yes);
    assert_eq!(asks.waiting(), [Video], "no microphone is asked for");
    asks.say(&mut rt, Yes);
    assert_eq!(asks.waiting(), [Voice]);
    // The microphone's comes after the window is hidden.
    rt.update(|s, tx| ui::on_visibility(s, false, tx));
    asks.say(&mut rt, Yes);
    assert!(!has_text(&rt, "Waiting for permission") && !has_key(&rt, STOP));
    assert_eq!(asks.camera.built(), 0);
    assert!(files(&dir, "json").is_empty());
}

#[test]
fn a_denied_camera_shows_the_camera_card() {
    let asks = Asks::given(&[(Video, No)]);
    let (_tmp, mut rt, dir) = rig(Box::new(asks.clone()));
    film(&mut rt);
    assert!(has_text(&rt, NO_CAMERA_ALLOWED));
    assert!(asks.waiting().is_empty(), "no microphone is asked for");
    if refusal().1.is_some() {
        click(&mut rt, SETTINGS);
        assert_eq!(*asks.settings.borrow(), [Video]);
    }
    assert_eq!(asks.camera.built(), 0);
    assert!(files(&dir, "json").is_empty());
}

#[test]
fn a_denied_microphone_stops_video_before_capture() {
    let asks = Asks::given(&[(Video, Yes)]);
    let (_tmp, mut rt, dir) = rig(Box::new(asks.clone()));
    film(&mut rt);
    asks.say(&mut rt, No);
    assert!(has_text(&rt, DENIED) && !has_text(&rt, NO_CAMERA_ALLOWED));
    if refusal().1.is_some() {
        click(&mut rt, SETTINGS);
        assert_eq!(*asks.settings.borrow(), [Voice]);
    }
    assert_eq!(asks.camera.built(), 0);
    assert!(files(&dir, "json").is_empty());
}

#[test]
fn no_camera_shows_the_card() {
    let camera = FakeCamera::default();
    camera.fail(CameraError::NoCamera);
    let (_tmp, mut rt, dir) = on(&camera);
    film(&mut rt);
    assert!(has_text(&rt, "No camera found"));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    click(&mut rt, DISMISS);
    assert!(!disabled(&rt, MIC));
}

/// The camera is told to stop and takes its time: whatever happens meanwhile, the file is saved
/// once it is closed and nothing else records.
#[test]
fn switching_away_releases_the_camera() {
    type Way = fn(&mut Runtime<State>);
    let ways: [(&str, Way); 5] = [
        ("another channel", |rt| {
            rt.click("CDEMOGEN");
            wait(rt, "the channel", |s| {
                s.view_state().selected.as_deref() == Some("CDEMOGEN")
            });
        }),
        ("Stop again", |rt| {
            click(rt, STOP);
            click(rt, STOP);
        }),
        ("a hidden window", |rt| rt.set_live_visible(false)),
        ("a closed window", |rt| rt.update(ui::on_close)),
        ("an expired session", |rt| {
            rt.state
                .edit_view(|v| v.status = Status::SignedOut { by_user: false });
            rt.invalidate();
        }),
    ];
    for (what, away) in ways {
        let (_tmp, mut rt, dir, camera) = filming();
        away(&mut rt);
        settle(&mut rt);
        assert!(camera.holds_a_file(), "{what}: told to stop");
        assert!(!kept(&dir) && files(&dir, "mov").len() == 1, "{what}");
        assert!(!has_key(&rt, BIG), "{what}");
        // Nothing records meanwhile.
        if has_key(&rt, MIC) {
            assert!(disabled(&rt, MIC), "{what}");
        }
        film(&mut rt);
        assert_eq!(camera.built(), 1, "{what}");
        camera.release_finish();
        settle(&mut rt);
        assert_eq!(camera.released(), 1, "{what}");
        assert!(kept(&dir), "{what}");
        assert!(!ticking(&rt), "{what}");
    }
}

/// A camera closes its file later than a microphone: the row is marked all that time.
#[test]
fn a_video_still_closing_its_file_marks_its_conversation() {
    let (_tmp, mut rt, _, camera) = filming();
    let here = open_channel(&rt);
    let mark = format!("recording-{here}");
    assert!(!has_key(&rt, &mark), "still recording, as voice");
    rt.click("CDEMOENG");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    settle(&mut rt);
    assert!(camera.holds_a_file() && has_key(&rt, &mark), "finishing");
    camera.release_finish();
    settle(&mut rt);
    assert!(has_key(&rt, &mark), "unsent");
}

#[test]
fn a_finishing_video_becomes_a_preview() {
    let (_tmp, mut rt, dir, camera) = filming();
    tab_to(&mut rt, STOP);
    enter(&mut rt);
    assert!(has_key(&rt, BIN) && !has_key(&rt, BIG));
    camera.release_finish();
    settle(&mut rt);
    assert!(has_key(&rt, BIG) && kept(&dir));
    let sidecar = fs::read_to_string(&files(&dir, "json")[0]).unwrap();
    assert!(!sidecar.contains("\"duration\":0.0"), "{sidecar}");
    assert_eq!(focused_key(&rt).as_deref(), Some(BIG));
}

#[test]
fn a_file_that_closes_late_leaves_the_focus_of_the_next_channel() {
    let camera = FakeCamera::default().with_deadline(Duration::from_secs(600));
    let (_tmp, mut rt, _) = on(&camera);
    let here = open_channel(&rt);
    let open = |rt: &mut Runtime<State>, id: &str| {
        rt.state.notification_clicked(id, None);
        wait(rt, "the channel", |s| {
            let v = s.view_state();
            v.selected.as_deref() == Some(id) && !v.messages.is_empty()
        });
        settle(rt);
    };
    // The other channel has a video too.
    open(&mut rt, "CDEMOENG");
    film(&mut rt);
    run(&mut rt, 1.0, 0.05);
    click(&mut rt, STOP);
    open(&mut rt, &here);
    camera.hold_finish();
    film(&mut rt);
    run(&mut rt, 1.0, 0.05);
    open(&mut rt, "CDEMOENG");
    assert!(camera.holds_a_file());
    tab_to(&mut rt, BIN);
    camera.release_finish();
    settle(&mut rt);
    assert!(!disabled(&rt, BIG), "the file is closed");
    assert_eq!(focused_key(&rt).as_deref(), Some(BIN));
}

#[test]
fn the_focus_goes_to_the_bin_of_a_lost_video() {
    let (_tmp, mut rt, _, camera) = filming();
    tab_to(&mut rt, STOP);
    enter(&mut rt);
    camera.fail(CameraError::Save("full".into()));
    camera.release_finish();
    settle(&mut rt);
    assert!(has_text(&rt, LOST) && !has_key(&rt, BIG));
    assert_eq!(focused_key(&rt).as_deref(), Some(BIN));
}

#[test]
fn a_video_stopped_by_closing_the_window_is_saved() {
    let (_tmp, dir) = scratch();
    // The default deadline is real time: a busy machine would give the file up before the release.
    let camera = FakeCamera::default().with_deadline(Duration::from_secs(600));
    camera.hold_finish();
    let devices = FakeDevices::default().with_camera(camera.clone());
    let app = App::new(AppSpec::without_init("record", (1200.0, 800.0), ui::view));
    let (handle, own) = (app.handle(), dir.clone());
    // No `poll`: only the waker brings news of the camera.
    let mut rt = app
        .init(move || {
            let mut state = State::demo(Some(handle), false, chrono_tz::Tz::UTC, None);
            set_recording(&mut state, Box::new(devices), &own);
            state
        })
        .headless_runtime((1200.0, 800.0), Env::new(true, 1.0));
    ready(&mut rt);
    film(&mut rt);
    assert!(has_key(&rt, STOP));
    rt.update(ui::on_close);
    settle(&mut rt);
    assert!(!kept(&dir));
    std::thread::spawn(move || camera.release_finish())
        .join()
        .unwrap();
    settle(&mut rt);
    assert!(kept(&dir));
}

#[test]
fn an_interrupted_video_is_kept_once_its_file_is_closed() {
    let (_tmp, mut rt, dir, camera) = filming();
    camera.interrupt();
    settle(&mut rt);
    assert!(!has_key(&rt, BIG) && !kept(&dir), "the file is still open");
    camera.release_finish();
    settle(&mut rt);
    assert!(has_key(&rt, BIG) && has_text(&rt, EARLY));
    assert!(kept(&dir));
    // Told to stop after it was interrupted.
    let (_tmp, mut rt, dir, camera) = filming();
    camera.interrupt();
    click(&mut rt, STOP);
    camera.release_finish();
    settle(&mut rt);
    assert!(has_text(&rt, EARLY) && kept(&dir));
}

#[test]
fn a_video_that_ends_by_itself_says_why() {
    let limit = "Reached the 5 minute limit";
    for (reason, seconds, note) in [
        (FinishReason::Other, 7.0, EARLY),
        (FinishReason::Limit, 300.0, limit),
    ] {
        let (_tmp, mut rt, dir, camera) = filming();
        camera.end(reason, seconds);
        settle(&mut rt);
        assert!(has_key(&rt, BIG) && has_text(&rt, note), "{note}");
        assert!(kept(&dir), "{note}");
    }
}

#[test]
fn a_video_that_cannot_be_saved_says_so() {
    let (_tmp, mut rt, dir, camera) = filming();
    click(&mut rt, STOP);
    camera.fail(CameraError::Save("full".into()));
    camera.release_finish();
    settle(&mut rt);
    assert!(has_text(&rt, LOST) && has_text(&rt, "0:02"));
    assert!(!ticking(&rt));
    click(&mut rt, BIN);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert!(!disabled(&rt, MIC));
}

/// Signs out of the open workspace through its menu.
pub(super) fn sign_out(rt: &mut Runtime<State>) {
    let (teams, active) = rt.state.workspace_teams();
    click(rt, &format!("workspace-tile-{}", teams[active]));
    click(rt, "workspace-menu-signout");
    click(rt, "sign-out-confirm-signout");
}

#[test]
fn a_cancelled_video_is_deleted_when_it_closes_late() {
    type Way = fn(&mut Runtime<State>);
    let ways: [(&str, Way); 3] = [
        ("the bin", |rt| click(rt, BIN)),
        ("the bin after Stop", |rt| {
            click(rt, STOP);
            run(rt, 1.0, 0.05);
            click(rt, BIN);
        }),
        ("sign out", sign_out),
    ];
    for (what, cancel) in ways {
        let (_tmp, mut rt, dir, camera) = filming();
        let video = files(&dir, "mov").remove(0);
        let channel = open_channel(&rt);
        cancel(&mut rt);
        assert!(camera.holds_a_file(), "{what}");
        assert!(files(&dir, "json").is_empty(), "{what}");
        // One camera at a time, also one that only cleans up.
        if has_key(&rt, MIC) {
            assert!(disabled(&rt, MIC), "{what}");
        }
        film_in(&mut rt, &channel);
        assert_eq!(camera.built(), 1, "{what}");
        // The device still writes.
        fs::write(&video, b"late").unwrap();
        camera.release_finish();
        settle(&mut rt);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "{what}");
        if has_key(&rt, MIC) {
            assert!(!disabled(&rt, MIC), "{what}");
        }
    }
}

#[test]
fn a_video_start_that_is_hidden_is_cancelled() {
    let camera = FakeCamera::default();
    camera.hold_start();
    camera.hold_finish();
    let (_tmp, mut rt, dir) = on(&camera);
    film(&mut rt);
    assert!(has_text(&rt, "Starting"));
    let video = files(&dir, "mov").remove(0);
    rt.update(|s, tx| ui::on_visibility(s, false, tx));
    fs::write(&video, b"late").unwrap();
    camera.release_finish();
    settle(&mut rt);
    assert!(!has_key(&rt, BIG));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

/// Closes the file `camera` holds once something waits for it, on the camera's own thread. Whether
/// `there` was still there then.
fn answers(camera: &FakeCamera, there: &Path) -> std::thread::JoinHandle<bool> {
    let (camera, there) = (camera.clone(), there.to_path_buf());
    let waits = camera.waits();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(20);
        // A quit that does not wait never gets here.
        while !camera.holds_a_file() || camera.waits() == waits {
            assert!(Instant::now() < deadline, "never waited for");
            std::thread::sleep(Duration::from_millis(1));
        }
        let there = there.exists();
        camera.release_finish();
        there
    })
}

#[test]
fn quit_waits_for_the_video_with_a_deadline() {
    let (_tmp, media) = scratch();
    // It answers: saved before the demo's media goes.
    let (_tmp, mut rt, dir, camera) = filming();
    fs::create_dir_all(&media).unwrap();
    rt.state.demo_media = Some(media.clone());
    rt.poll = None;
    let camera = answers(&camera, &media);
    rt.update(ui::on_quit);
    assert!(kept(&dir) && !media.exists());
    assert!(camera.join().unwrap(), "the media waited");

    // It never does: the quit goes on, and the recording is back at the next launch.
    let (_tmp, mut rt, dir, camera) = filming();
    rt.state.demo_media = Some(media);
    let start = Instant::now();
    rt.update(ui::on_quit);
    // Two limits would take 10 s. The limit is the product's, so the gap cannot grow.
    assert!(start.elapsed() < Duration::from_secs(9), "one limit in all");
    assert!(!kept(&dir) && files(&dir, "json").len() == 1);
    drop(rt);
    assert!(camera.holds_a_file());
    let rt = rig_on(demo_state(), Box::new(FakeDevices::default()), &dir);
    assert!(has_key(&rt, PREVIEW));
}

#[test]
fn quit_waits_for_a_cancelled_video_to_go() {
    let (_tmp, at) = scratch();
    let (_tmp, mut rt, dir, camera) = filming();
    let video = files(&dir, "mov").remove(0);
    click(&mut rt, BIN);
    fs::write(&video, b"late").unwrap();
    rt.state.demo_media = Some(at);
    rt.poll = None;
    let answers = answers(&camera, &dir);
    rt.update(ui::on_quit);
    assert_eq!(camera.released(), 1);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    answers.join().unwrap();
}

/// Nothing here calls `set_video_available`: the run decides. The second state has a demo's
/// workspace, but is not one.
#[test]
fn only_the_demo_has_video() {
    let (_tmp, at) = scratch();
    let (_tmp, demo, _) = on(&FakeCamera::default());
    assert!(!disabled(&demo, VIDEO));
    let mut state = State::new(None, None, chrono_tz::Tz::UTC);
    state.add_second_demo();
    let mut rt = rig_on(state, Box::new(FakeDevices::default()), &at);
    settle(&mut rt);
    assert!(!disabled(&rt, MIC));
    assert!(disabled(&rt, VIDEO));
    let help = info(&rt, VIDEO).unwrap().help;
    assert_eq!(help.as_deref(), Some(VIDEO_HELP));
    film(&mut rt);
    assert!(!has_key(&rt, BIN), "nothing asks or records");
}

#[test]
fn video_cannot_start_when_it_is_off() {
    /// Whoever asks for anything fails the test.
    struct Untouched;
    impl Devices for Untouched {
        fn permission(&self, _: RecordKind) -> MicPermission {
            unreachable!("asked for permission")
        }
        fn request(&self, _: slack_core::record::RecordKind, _: devices::Answer) {
            unreachable!("asked for permission")
        }
        fn open_settings(&self, _: RecordKind) {}
        fn mic(&self, _: &Path) -> Box<dyn MicCapture> {
            unreachable!("made a microphone")
        }
        fn camera(&self) -> Box<dyn CameraCapture> {
            unreachable!("made a camera")
        }
    }
    let (_tmp, mut rt, dir) = rig(Box::new(Untouched));
    rt.state.set_video_available(false);
    film(&mut rt);
    assert!(!has_key(&rt, BIN) && !disabled(&rt, MIC));
    assert!(files(&dir, "json").is_empty());
}

/// A camera of `fake` that records, its file and the count of its pictures.
fn started(
    fake: &FakeCamera,
) -> (
    tempfile::TempDir,
    Box<dyn CameraCapture>,
    PathBuf,
    Arc<AtomicUsize>,
) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("clip.mov");
    let frames = Arc::new(AtomicUsize::new(0));
    let count = frames.clone();
    let sink = move |frame| match frame {
        Frame::Bgra { w, h, data } => {
            assert_eq!(data.len(), (w * h * 4) as usize);
            count.fetch_add(1, Ordering::Relaxed);
        }
        #[cfg(target_os = "macos")]
        Frame::Pixels(_) => panic!("not a drawn frame"),
    };
    let camera = FakeDevices::default().with_camera(fake.clone()).camera();
    camera.start(&path, Limits::new(300.0), Box::new(sink));
    (tmp, camera, path, frames)
}

#[test]
fn it_moves_by_the_clock_and_ends_at_its_limit() {
    let fake = FakeCamera::default();
    let (_tmp, camera, path, frames) = started(&fake);
    camera.tick(10.0);
    camera.tick(12.5);
    assert_eq!((camera.elapsed(), frames.load(Ordering::Relaxed)), (2.5, 2));
    camera.tick(400.0);
    let duration = 300.0;
    assert_eq!(camera.state(), CameraState::Done { path, duration });
    assert_eq!((fake.built(), fake.released()), (1, 1));
}

#[test]
fn its_controls_reach_each_end() {
    let fake = FakeCamera::default().with_deadline(Duration::from_millis(50));
    fake.fail(CameraError::NoCamera);
    let (_tmp, camera, ..) = started(&fake);
    assert_eq!(camera.state(), CameraState::Failed(CameraError::NoCamera));

    let (_tmp, camera, path, _) = started(&fake);
    fake.interrupt();
    assert!(matches!(camera.state(), CameraState::Interrupted { .. }));
    assert!(path.exists());

    let (_tmp, camera, path, _) = started(&fake);
    fake.end(FinishReason::Other, 7.0);
    let duration = 7.0;
    assert_eq!(camera.state(), CameraState::Interrupted { path, duration });

    let (_tmp, camera, path, _) = started(&fake);
    let error = CameraError::Save("full".into());
    fake.fail(error.clone());
    camera.stop();
    assert_eq!(camera.state(), CameraState::Failed(error));
    assert!(!path.exists());

    // Nobody releases it: the deadline keeps what is there.
    fake.hold_finish();
    let (_tmp, camera, ..) = started(&fake);
    camera.stop();
    assert!(camera.wait_finished(Duration::from_secs(30)));
    assert!(matches!(camera.state(), CameraState::Interrupted { .. }));
}

#[test]
fn a_held_file_closes_when_released() {
    let fake = FakeCamera::default();
    fake.hold_finish();
    let (_tmp, camera, ..) = started(&fake);
    camera.stop();
    assert_eq!(camera.state(), CameraState::Finishing);
    assert_eq!(fake.released(), 0);
    fake.release_finish();
    assert!(matches!(camera.state(), CameraState::Done { .. }));
    assert_eq!(fake.released(), 1);
}
