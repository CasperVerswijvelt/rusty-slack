//! "Start at login": what the switch shows. The system is the only store of the choice. Reading
//! and changing it block, so each runs on a thread of its own, and an answer older than what is
//! already known is dropped.

use std::path::{Component, Path};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const NOT_INSTALLED: &str = "Start at login needs the installed app.";
const MOVE_FIRST: &str = "Move the app to Applications first.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginState {
    /// Not read yet.
    Checking,
    On,
    Off,
    /// Registered, and switched off by the person in the system's settings.
    NeedsApproval,
    /// Cannot be set here, and why.
    Unavailable(String),
}

/// How long a start in the background waits for the tray before it opens the window.
pub const TRAY_START_GRACE: Duration = Duration::from_secs(30);

/// Whether a start in the background has to open its window after all: without a tray icon or
/// without anyone signed in there is nothing to run behind, and a session that could not be read
/// (a locked keyring) is only read again from the window.
pub fn start_needs_window(tray_on: bool, signed_in: bool, unreadable: bool) -> bool {
    !tray_on || !signed_in || unreadable
}

/// The "Start at login" row of Preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginRow {
    pub on: bool,
    pub enabled: bool,
    pub note: Option<String>,
    /// Offer a button that opens the system's Login Items.
    pub open_settings: bool,
}

/// The row for `state`. `busy`: a change is on its way. `failed`: the last one did not take.
pub fn login_row(state: &LoginState, busy: bool, failed: bool) -> LoginRow {
    row_on(std::env::consts::OS, state, busy, failed)
}

fn row_on(os: &str, state: &LoginState, busy: bool, failed: bool) -> LoginRow {
    let on = *state == LoginState::On;
    let note = match state {
        LoginState::Unavailable(why) => Some(why.clone()),
        LoginState::NeedsApproval => Some(
            match os {
                "macos" => "Allow Rusty Slack in System Settings, General, Login Items.",
                "windows" => "Turn Rusty Slack back on in Task Manager, Startup apps.",
                _ => "Allow Rusty Slack in your system's startup settings.",
            }
            .to_string(),
        ),
        LoginState::On if failed => Some("Couldn't turn off starting at login.".to_string()),
        LoginState::Off if failed => Some("Couldn't turn on starting at login.".to_string()),
        _ => None,
    };
    LoginRow {
        on,
        enabled: !busy && matches!(state, LoginState::On | LoginState::Off),
        note,
        open_settings: os == "macos" && *state == LoginState::NeedsApproval,
    }
}

/// Why the program at `exe` cannot be registered to start at login, `None` when it can: only an
/// installed copy stays where the system would look for it. `os` is [`std::env::consts::OS`].
pub fn not_installed(os: &str, debug: bool, exe: &Path) -> Option<&'static str> {
    let parts: Vec<&str> = exe
        .components()
        .filter_map(|c| match c {
            Component::Normal(p) => p.to_str(),
            _ => None,
        })
        .collect();
    let built = parts.contains(&"target");
    if os != "macos" {
        return (debug || built).then_some(NOT_INSTALLED);
    }
    let bundled = parts
        .windows(3)
        .any(|w| w[0].ends_with(".app") && w[1] == "Contents" && w[2] == "MacOS");
    if !bundled || built {
        Some(NOT_INSTALLED)
    } else if parts.first() == Some(&"Volumes") || parts.contains(&"AppTranslocation") {
        Some(MOVE_FIRST)
    } else {
        None
    }
}

/// The switch's state, cheap to clone: the threads that ask the system answer into it.
#[derive(Debug, Clone)]
pub struct LoginStart {
    shared: Arc<Mutex<Shared>>,
}

#[derive(Debug)]
struct Shared {
    state: LoginState,
    busy: bool,
    failed: bool,
    /// Questions asked, and the newest one whose answer counts no more.
    asked: u64,
    answered: u64,
}

impl Default for LoginStart {
    fn default() -> Self {
        LoginStart::unavailable("Not available here.".to_string())
    }
}

impl LoginStart {
    /// Not read yet.
    pub fn new() -> Self {
        LoginStart::with(LoginState::Checking)
    }

    pub fn unavailable(why: String) -> Self {
        LoginStart::with(LoginState::Unavailable(why))
    }

    fn with(state: LoginState) -> Self {
        LoginStart {
            shared: Arc::new(Mutex::new(Shared {
                state,
                busy: false,
                failed: false,
                asked: 0,
                answered: 0,
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    pub fn row(&self) -> LoginRow {
        let s = self.lock();
        login_row(&s.state, s.busy, s.failed)
    }

    /// Forgets that the last change did not take.
    pub fn dismiss_failure(&self) {
        self.lock().failed = false;
    }

    /// Asks the system with `read`, on a thread of its own, then calls `done`. Nothing to do
    /// where it cannot be set, or while a change is on its way.
    pub fn look(
        &self,
        read: impl FnOnce() -> LoginState + Send + 'static,
        done: impl FnOnce() + Send + 'static,
    ) {
        let n = {
            let mut s = self.lock();
            if s.busy || matches!(s.state, LoginState::Unavailable(_)) {
                return;
            }
            s.asked += 1;
            s.asked
        };
        let this = self.clone();
        std::thread::spawn(move || {
            this.looked(n, read());
            done();
        });
    }

    fn looked(&self, n: u64, state: LoginState) {
        let mut s = self.lock();
        if n <= s.answered {
            return;
        }
        s.answered = n;
        if s.state != state {
            s.failed = false;
            s.state = state;
        }
    }

    /// Shows `on` at once and holds the switch while `apply` changes it, on a thread of its own.
    /// `apply` answers with what the system says afterwards. Only the switch's own states can be
    /// changed, one change at a time.
    pub fn change(
        &self,
        on: bool,
        apply: impl FnOnce() -> LoginState + Send + 'static,
        done: impl FnOnce() + Send + 'static,
    ) {
        let wanted = if on { LoginState::On } else { LoginState::Off };
        {
            let mut s = self.lock();
            if s.busy || !matches!(s.state, LoginState::On | LoginState::Off) {
                return;
            }
            // What was asked before this change tells nothing about it.
            s.answered = s.asked;
            s.busy = true;
            s.failed = false;
            s.state = wanted.clone();
        }
        let this = self.clone();
        std::thread::spawn(move || {
            let state = apply();
            {
                let mut s = this.lock();
                s.busy = false;
                s.failed = state != wanted;
                s.state = state;
            }
            done();
        });
    }
}

#[cfg(test)]
mod tests;
