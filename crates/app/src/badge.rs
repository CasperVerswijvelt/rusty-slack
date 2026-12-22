//! The app icon badge (Dock, taskbar button, launcher icon). The real sink exists only in a run a
//! person started with an account: never in the demo, a snap, a test or under Claude Code.

use crate::notify::real_allowed;
use crate::startup::RunMode;
use rune::taskbar::{AppBadge, set_badge};
use rune::{Taskbar, WindowHandle};
use slack_core::DockBadge;
use std::cell::RefCell;
use std::ffi::OsString;
use std::sync::Arc;
#[cfg(feature = "test-support")]
use std::sync::Mutex;

/// Where the badge goes. Called on the UI thread, only when it changes.
pub trait BadgeSink: Send + Sync {
    fn set(&self, badge: DockBadge);
}

/// Shows nothing.
pub struct NoopBadge;

impl BadgeSink for NoopBadge {
    fn set(&self, _: DockBadge) {}
}

/// Keeps what was set, for tests. Clones share the record.
#[cfg(feature = "test-support")]
#[derive(Clone, Default)]
pub struct RecordingBadge(Arc<Mutex<Vec<DockBadge>>>);

#[cfg(feature = "test-support")]
impl RecordingBadge {
    pub fn history(&self) -> Vec<DockBadge> {
        self.0.lock().unwrap().clone()
    }

    pub fn last(&self) -> Option<DockBadge> {
        self.0.lock().unwrap().last().copied()
    }
}

#[cfg(feature = "test-support")]
impl BadgeSink for RecordingBadge {
    fn set(&self, badge: DockBadge) {
        self.0.lock().unwrap().push(badge);
    }
}

thread_local! {
    /// The native window, while there is one (Windows and Linux badge the window's button).
    static WINDOW: RefCell<Option<WindowHandle>> = const { RefCell::new(None) };
    /// What the window's button shows, set again on each new native window.
    static SHOWN: RefCell<DockBadge> = const { RefCell::new(DockBadge::None) };
}

/// `App::on_window`: a native window exists, its button gets the badge.
pub fn window_created(window: &WindowHandle) {
    WINDOW.with(|w| *w.borrow_mut() = Some(window.clone()));
    SHOWN.with(|b| apply_to_window(*b.borrow()));
}

/// `App::on_window_released`: the native window is going.
pub fn window_released(_: &WindowHandle) {
    WINDOW.with(|w| *w.borrow_mut() = None);
}

fn apply_to_window(badge: DockBadge) {
    WINDOW.with(|w| {
        let Some(window) = &*w.borrow() else { return };
        let state = match badge {
            DockBadge::None => Taskbar::new(),
            DockBadge::Dot => Taskbar::new().dot(badge.describe()),
            DockBadge::Count(n) => Taskbar::new().badge(n, badge.describe()),
        };
        window.set_taskbar(state);
    });
}

/// Sets the Dock badge on macOS (app-wide, it outlives the window) and the window button's badge
/// elsewhere.
struct RealBadge;

impl BadgeSink for RealBadge {
    fn set(&self, badge: DockBadge) {
        SHOWN.with(|b| *b.borrow_mut() = badge);
        if cfg!(target_os = "macos") {
            // Off the main thread or before AppKit started it is an error, and no badge is a
            // cosmetic loss.
            let _ = set_badge(match badge {
                DockBadge::None => None,
                DockBadge::Dot => Some(AppBadge::Dot),
                DockBadge::Count(n) => Some(AppBadge::Count(n)),
            });
        } else {
            apply_to_window(badge);
        }
    }
}

/// Clears the badge for good (quit): the Dock keeps an app-wide label until told otherwise.
pub fn clear() {
    RealBadge.set(DockBadge::None);
}

/// Whether this run may touch the real badge: [`real_allowed`], and never the demo.
pub fn real_badge_allowed(env: impl Fn(&str) -> Option<OsString>, mode: RunMode) -> bool {
    !mode.demo && real_allowed(env, mode)
}

/// The sink for this run: real only when [`real_badge_allowed`], otherwise a no-op.
pub fn badge_for(env: impl Fn(&str) -> Option<OsString>, mode: RunMode) -> Arc<dyn BadgeSink> {
    if real_badge_allowed(env, mode) {
        Arc::new(RealBadge)
    } else {
        Arc::new(NoopBadge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_is_never_real_in_demo_snap_or_claude_code() {
        let env = |set: &'static [&'static str]| {
            move |k: &str| set.contains(&k).then(|| OsString::from("1"))
        };
        let run = RunMode {
            demo: false,
            headless: false,
        };
        assert!(real_badge_allowed(env(&[]), run));
        assert!(!real_badge_allowed(env(&["CLAUDECODE"]), run));
        assert!(!real_badge_allowed(env(&[]), RunMode { demo: true, ..run }));
        assert!(!real_badge_allowed(
            env(&[]),
            RunMode {
                headless: true,
                ..run
            }
        ));
    }
}
