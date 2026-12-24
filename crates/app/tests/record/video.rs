//! Video clips on the fake camera, started without the button.

use super::*;
use rune::MicPermission;
use rusty_slack::ui::{FakeCamera, MicCapture};
use slack_camera::{CameraCapture, CameraError, CameraState, FinishReason, Frame, Limits};
use slack_core::record::RecordKind;
use std::sync::Arc;

/// The conversation the demo opens.
fn open_channel(rt: &Runtime<State>) -> String {
    let selected = rt.state.view_state().selected.clone();
    selected.expect("an open channel")
}

fn film(rt: &mut Runtime<State>) {
    let channel = open_channel(rt);
    rt.update(|s, tx| s.start_video(&channel, tx));
    settle(rt);
}

#[test]
fn video_records_and_reaches_preview() {
    let camera = FakeCamera::default();
    let devices = FakeDevices::default().with_camera(camera.clone());
    let (mut rt, dir) = rig(Box::new(devices));
    film(&mut rt);
    run(&mut rt, 2.0, 0.05);
    assert!(has_text(&rt, "0:02"), "the running time");
    assert_eq!(camera.released(), 0);
    click(&mut rt, STOP);
    assert!(has_key(&rt, PLAY) && !has_key(&rt, STOP));
    assert_eq!((camera.built(), camera.released()), (1, 1));
    let video = files(&dir, "mov");
    assert_eq!(video.len(), 1);
    assert!(fs::metadata(&video[0]).unwrap().len() > 0);
    let sidecar = fs::read_to_string(&files(&dir, "json")[0]).unwrap();
    assert!(sidecar.contains("\"finished\":true"), "{sidecar}");
    assert!(sidecar.contains("\"Video\""), "{sidecar}");
    assert!(sidecar.contains("\"levels\":[]"), "{sidecar}");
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
    let (mut rt, dir) = rig(Box::new(Untouched));
    rt.state.set_video_available(false);
    film(&mut rt);
    assert!(!has_key(&rt, BIN) && !disabled(&rt, MIC));
    assert!(files(&dir, "json").is_empty());
}

/// A camera of `fake` that records, its file and the count of its pictures.
fn started(fake: &FakeCamera, name: &str) -> (Box<dyn CameraCapture>, PathBuf, Arc<AtomicUsize>) {
    let name = format!("rusty-slack-fake-camera-{}-{name}.mov", std::process::id());
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    let frames = Arc::new(AtomicUsize::new(0));
    let count = frames.clone();
    let sink = move |frame| {
        let Frame::Bgra { w, h, data } = frame else {
            panic!("not a drawn frame");
        };
        assert_eq!(data.len(), (w * h * 4) as usize);
        count.fetch_add(1, Ordering::Relaxed);
    };
    let camera = FakeDevices::default().with_camera(fake.clone()).camera();
    camera.start(&path, Limits::default(), Box::new(sink));
    (camera, path, frames)
}

#[test]
fn it_moves_by_the_clock_and_ends_at_its_limit() {
    let fake = FakeCamera::default();
    let (camera, path, frames) = started(&fake, "limit");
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
    let (camera, ..) = started(&fake, "refused");
    assert_eq!(camera.state(), CameraState::Failed(CameraError::NoCamera));

    let (camera, path, _) = started(&fake, "interrupted");
    fake.interrupt();
    assert!(matches!(camera.state(), CameraState::Interrupted { .. }));
    assert!(path.exists());

    let (camera, path, _) = started(&fake, "early");
    fake.end(FinishReason::Other, 7.0);
    let duration = 7.0;
    assert_eq!(camera.state(), CameraState::Interrupted { path, duration });

    let (camera, path, _) = started(&fake, "lost");
    let error = CameraError::Save("full".into());
    fake.fail(error.clone());
    camera.stop();
    assert_eq!(camera.state(), CameraState::Failed(error));
    assert!(!path.exists());

    // Nobody releases it: the deadline keeps what is there.
    fake.hold_finish();
    let (camera, ..) = started(&fake, "never");
    camera.stop();
    assert!(camera.wait_finished(Duration::from_secs(30)));
    assert!(matches!(camera.state(), CameraState::Interrupted { .. }));
}

#[test]
fn a_held_file_closes_when_released() {
    let fake = FakeCamera::default();
    fake.hold_finish();
    let (camera, ..) = started(&fake, "held");
    camera.stop();
    assert_eq!(camera.state(), CameraState::Finishing);
    assert_eq!(fake.released(), 0);
    fake.release_finish();
    assert!(matches!(camera.state(), CameraState::Done { .. }));
    assert_eq!(fake.released(), 1);
}
