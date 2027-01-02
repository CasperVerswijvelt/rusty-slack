//! The real microphone and camera. Only this file asks the system for permission, opens its
//! settings, listens or films (`tests/rules/ui_boundary.rs` checks). Every other run keeps what its state came with:
//! fake devices in the demo, none on a real account, whose record buttons then stay disabled.

use crate::notify::real_allowed;
use crate::startup::{INSPECT_ENV, RunMode};
use crate::ui::{Devices, FakeDevices, MicCapture, RecorderMic};
use rune::privacy::{self, Permission, PermissionStatus, SystemSettingsPane};
use rune::{MicPermission, Recorder};
use slack_camera::CameraCapture;
use slack_core::record::{RecordKind, video_available, video_supported, voice_ext};
use std::ffi::OsString;
use std::path::Path;

/// The real devices, when this run may use them. `window`: there is one, or will be.
pub fn devices_for(
    env: impl Fn(&str) -> Option<OsString>,
    mode: RunMode,
    window: bool,
) -> Option<Box<dyn Devices>> {
    // A constant: it opens and loads nothing. What a system lacks shows at the first press.
    if real_microphone_allowed(env, mode, window, Recorder::supported()) {
        Some(Box::new(RealDevices {
            camera: real_camera_allowed(mode),
        }))
    } else {
        None
    }
}

/// Fake devices in a state the demo cannot otherwise reach, for snaps:
/// `RUSTY_SLACK_DEMO_CAMERA=waiting` never answers the camera prompt, `denied` refuses the
/// camera. `None` without demo. A demo that asks for the real devices
/// (`RUSTY_SLACK_DEMO_DEVICES=1`) gets those, not these. A third value, `send-fails`, is read by
/// the demo's upload in `slack_core` and holds with either devices.
pub fn demo_devices(
    env: impl Fn(&str) -> Option<OsString>,
    mode: RunMode,
) -> Option<Box<dyn Devices>> {
    let value = env("RUSTY_SLACK_DEMO_CAMERA").filter(|_| mode.demo)?;
    let answer = match value.to_str()? {
        "waiting" => MicPermission::Undetermined,
        "denied" => MicPermission::Denied,
        _ => return None,
    };
    Some(Box::new(
        FakeDevices::default().refuse(RecordKind::Video, answer),
    ))
}

/// A run a person started in a window ([`real_allowed`], and no tool attached), on a real
/// account or in a demo that asks for it with `RUSTY_SLACK_DEMO_DEVICES=1`.
fn real_microphone_allowed(
    env: impl Fn(&str) -> Option<OsString>,
    mode: RunMode,
    window: bool,
    supported: bool,
) -> bool {
    supported
        && window
        && INSPECT_ENV.iter().all(|k| env(k).is_none())
        && (!mode.demo || env("RUSTY_SLACK_DEMO_DEVICES").is_some_and(|v| v == "1"))
        && real_allowed(env, mode)
}

/// The camera of a run that may use the real devices: macOS only, and never on a real account
/// while video is off.
fn real_camera_allowed(mode: RunMode) -> bool {
    video_supported(std::env::consts::OS) && video_available(mode.demo)
}

struct RealDevices {
    /// Without it nothing asks for the camera or opens it.
    camera: bool,
}

/// Rune's answer for the camera, as the recorder says it.
fn camera_answer(status: PermissionStatus) -> MicPermission {
    match status {
        PermissionStatus::NotDetermined => MicPermission::Undetermined,
        PermissionStatus::Granted => MicPermission::Granted,
        PermissionStatus::Denied => MicPermission::Denied,
        _ => MicPermission::Restricted,
    }
}

impl Devices for RealDevices {
    fn permission(&self, kind: RecordKind) -> MicPermission {
        match kind {
            RecordKind::Voice => Recorder::permission(),
            RecordKind::Video if self.camera => camera_answer(privacy::status(Permission::Camera)),
            RecordKind::Video => MicPermission::Restricted,
        }
    }

    fn request(&self, kind: RecordKind, done: Box<dyn FnOnce(MicPermission) + Send>) {
        match kind {
            RecordKind::Voice => Recorder::request_permission(done),
            RecordKind::Video if self.camera => {
                privacy::request(Permission::Camera, |status| done(camera_answer(status)));
            }
            RecordKind::Video => done(MicPermission::Restricted),
        }
    }

    fn open_settings(&self, kind: RecordKind) {
        let pane = match kind {
            RecordKind::Voice => SystemSettingsPane::Microphone,
            RecordKind::Video => SystemSettingsPane::Camera,
        };
        if let Err(e) = privacy::open_system_settings(pane) {
            eprintln!("rusty-slack: {e}");
        }
    }

    /// The system's own format, whatever `path` ends in.
    fn mic(&self, path: &Path) -> Box<dyn MicCapture> {
        let ext = voice_ext(std::env::consts::OS);
        let recorder = Recorder::to_file(path.with_extension(ext));
        Box::new(RecorderMic::new(recorder, ext))
    }

    fn camera(&self) -> Box<dyn CameraCapture> {
        if self.camera {
            slack_camera::system()
        } else {
            slack_camera::unsupported()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(set: &[(&str, &str)], mode: RunMode, window: bool, supported: bool) -> bool {
        let env = |k: &str| {
            let found = set.iter().find(|(name, _)| *name == k);
            found.map(|(_, value)| OsString::from(value))
        };
        real_microphone_allowed(env, mode, window, supported)
    }

    #[test]
    fn the_demo_camera_env_is_ignored_without_demo() {
        let real = RunMode {
            demo: false,
            headless: false,
        };
        let demo = RunMode { demo: true, ..real };
        let video = |value: &str, mode| {
            let env = |k: &str| (k == "RUSTY_SLACK_DEMO_CAMERA").then(|| value.into());
            demo_devices(env, mode).map(|devices| devices.permission(RecordKind::Video))
        };
        for value in ["waiting", "denied", "send-fails", "other"] {
            assert_eq!(video(value, real), None, "{value}");
        }
        assert_eq!(video("waiting", demo), Some(MicPermission::Undetermined));
        assert_eq!(video("denied", demo), Some(MicPermission::Denied));
        assert_eq!(video("send-fails", demo), None);
        assert_eq!(video("other", demo), None);
    }

    #[test]
    fn a_real_account_never_gets_the_real_camera() {
        use slack_camera::{CameraError, CameraState, Limits};
        use std::sync::mpsc;
        let real = RunMode {
            demo: false,
            headless: false,
        };
        assert!(!real_camera_allowed(real));
        // `devices_for` makes them where a recorder is supported; the devices themselves are
        // checked everywhere.
        let made = devices_for(|_| None, real, true);
        let own: Box<dyn Devices> = Box::new(RealDevices { camera: false });
        for devices in made.into_iter().chain([own]) {
            let video = RecordKind::Video;
            assert_eq!(devices.permission(video), MicPermission::Restricted);
            let (tx, rx) = mpsc::channel();
            devices.request(video, Box::new(move |answer| tx.send(answer).unwrap()));
            assert_eq!(rx.try_recv(), Ok(MicPermission::Restricted));
            let camera = devices.camera();
            let tmp = tempfile::tempdir().unwrap();
            let path = tmp.path().join("no-camera.mov");
            camera.start(&path, Limits::new(300.0), Box::new(|_| {}));
            let refused = CameraState::Failed(CameraError::Unsupported);
            assert_eq!(camera.state(), refused);
        }
    }

    #[test]
    fn agents_headless_and_demo_get_fake_devices() {
        let real = RunMode {
            demo: false,
            headless: false,
        };
        let demo = RunMode { demo: true, ..real };
        let on = ("RUSTY_SLACK_DEMO_DEVICES", "1");
        assert!(allowed(&[], real, true, true));
        assert!(allowed(&[on], demo, true, true));

        assert!(!allowed(&[], demo, true, true), "the demo does not ask");
        let zero = ("RUSTY_SLACK_DEMO_DEVICES", "0");
        assert!(!allowed(&[zero], demo, true, true));
        // Each of these alone is enough, on a real account and in a demo that asks.
        for (mode, asks) in [(real, None), (demo, Some(on))] {
            let env = |more| asks.into_iter().chain([more]).collect::<Vec<_>>();
            let plain: Vec<_> = asks.into_iter().collect();
            assert!(!allowed(&env(("CLAUDECODE", "1")), mode, true, true));
            for key in INSPECT_ENV {
                assert!(!allowed(&env((key, "1")), mode, true, true), "{key}");
            }
            let snap = RunMode {
                headless: true,
                ..mode
            };
            assert!(!allowed(&plain, snap, true, true), "headless");
            assert!(!allowed(&plain, mode, false, true), "no window");
            assert!(!allowed(&plain, mode, true, false), "no recorder");
        }
    }
}
