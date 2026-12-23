//! The real microphone. Only this file asks macOS for permission, opens System Settings or
//! listens (`tests/ui_boundary.rs` checks). Every other run keeps what its state came with:
//! fake devices in the demo, none on a real account, whose record buttons then stay disabled.

use crate::notify::real_allowed;
use crate::startup::{INSPECT_ENV, RunMode};
use crate::ui::{Devices, MicCapture, RecorderMic};
use rune::privacy::{self, SystemSettingsPane};
use rune::{MicPermission, Recorder};
use slack_core::record::RecordKind;
use std::ffi::OsString;
use std::path::Path;

/// The real devices, when this run may use them. `window`: there is one, or will be.
pub fn devices_for(
    env: impl Fn(&str) -> Option<OsString>,
    mode: RunMode,
    window: bool,
) -> Option<Box<dyn Devices>> {
    let supported = cfg!(target_os = "macos") && Recorder::supported();
    if real_microphone_allowed(env, mode, window, supported) {
        Some(Box::new(RealDevices))
    } else {
        None
    }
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

struct RealDevices;

impl Devices for RealDevices {
    fn permission(&self, kind: RecordKind) -> MicPermission {
        match kind {
            RecordKind::Voice => Recorder::permission(),
            // No camera yet.
            RecordKind::Video => MicPermission::Restricted,
        }
    }

    fn request(&self, kind: RecordKind, done: Box<dyn FnOnce(MicPermission) + Send>) {
        match kind {
            RecordKind::Voice => Recorder::request_permission(done),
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

    /// `path` ends in `.m4a`, which is what the recorder writes then.
    fn mic(&self, path: &Path) -> Box<dyn MicCapture> {
        Box::new(RecorderMic::new(Recorder::to_file(path), "m4a"))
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
            assert!(!allowed(&plain, mode, true, false), "Windows and Linux");
        }
    }
}
