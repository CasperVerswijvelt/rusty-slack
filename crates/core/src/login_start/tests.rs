use super::*;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(30);

/// A question to the system that answers when the test says so.
struct Held {
    answer: Sender<LoginState>,
    done: Receiver<()>,
}

impl Held {
    fn start(
        ask: impl FnOnce(Box<dyn FnOnce() -> LoginState + Send>, Box<dyn FnOnce() + Send>),
    ) -> Held {
        let (answer, asked) = channel();
        let (finished, done) = channel();
        ask(
            Box::new(move || asked.recv_timeout(LIMIT).unwrap()),
            Box::new(move || finished.send(()).unwrap()),
        );
        Held { answer, done }
    }

    fn says(self, state: LoginState) {
        self.answer.send(state).unwrap();
        self.done.recv_timeout(LIMIT).unwrap();
    }
}

fn look(login: &LoginStart) -> Held {
    Held::start(|read, done| login.look(read, done))
}

fn change(login: &LoginStart, on: bool) -> Held {
    Held::start(|apply, done| login.change(on, apply, done))
}

fn read(state: LoginState) -> LoginStart {
    let login = LoginStart::new();
    look(&login).says(state);
    login
}

#[test]
fn the_row_shows_each_state() {
    let row = |state: &LoginState| {
        let r = row_on("linux", state, false, false);
        (r.on, r.enabled, r.note.is_some())
    };
    assert_eq!(row(&LoginState::Checking), (false, false, false));
    assert_eq!(row(&LoginState::On), (true, true, false));
    assert_eq!(row(&LoginState::Off), (false, true, false));
    assert_eq!(row(&LoginState::NeedsApproval), (false, false, true));
    let why = LoginState::Unavailable("why".to_string());
    assert_eq!(row(&why), (false, false, true));
    assert_eq!(
        row_on("linux", &why, false, false).note.as_deref(),
        Some("why")
    );
}

#[test]
fn approval_is_explained_per_system() {
    let row = |os| row_on(os, &LoginState::NeedsApproval, false, false);
    assert!(row("macos").note.unwrap().contains("System Settings"));
    assert!(row("windows").note.unwrap().contains("Task Manager"));
    assert!(row("macos").open_settings);
    assert!(!row("windows").open_settings);
    assert!(!row("linux").open_settings);
}

#[test]
fn a_change_holds_the_switch() {
    let login = read(LoginState::Off);
    let held = change(&login, true);
    assert_eq!((login.row().on, login.row().enabled), (true, false));
    held.says(LoginState::On);
    assert_eq!((login.row().on, login.row().enabled), (true, true));
    assert_eq!(login.row().note, None);
}

#[test]
fn a_change_that_did_not_take_flips_back_and_says_so() {
    let login = read(LoginState::Off);
    change(&login, true).says(LoginState::Off);
    assert!(!login.row().on);
    assert!(login.row().note.unwrap().contains("turn on"));
    // The same answer again keeps the note, another one drops it.
    look(&login).says(LoginState::Off);
    assert!(login.row().note.is_some());
    look(&login).says(LoginState::On);
    assert_eq!(login.row().note, None);
    change(&login, false).says(LoginState::On);
    assert!(login.row().note.unwrap().contains("turn off"));
    login.dismiss_failure();
    assert_eq!(login.row().note, None);
}

#[test]
fn an_older_answer_does_not_replace_a_newer_one() {
    let login = read(LoginState::Off);
    let (old, new) = (look(&login), look(&login));
    new.says(LoginState::On);
    old.says(LoginState::Off);
    assert!(login.row().on);
}

#[test]
fn an_answer_from_before_a_change_is_dropped() {
    let login = read(LoginState::Off);
    let early = look(&login);
    let held = change(&login, true);
    early.says(LoginState::Off);
    assert!(login.row().on, "the change in progress stays");
    held.says(LoginState::On);
    assert!(login.row().on);
}

#[test]
fn nothing_is_asked_during_a_change_or_where_it_cannot_be_set() {
    let login = read(LoginState::Off);
    let held = change(&login, true);
    let asked = |login: &LoginStart| {
        login.look(|| panic!("asked"), || {});
        login.change(false, || panic!("changed"), || {});
    };
    asked(&login);
    held.says(LoginState::On);
    asked(&LoginStart::unavailable("why".to_string()));
}

#[test]
fn only_an_installed_copy_can_start_at_login() {
    let at = |os, debug, path: &str| not_installed(os, debug, Path::new(path));
    let app = "/Applications/Rusty Slack.app/Contents/MacOS/rusty-slack";
    assert_eq!(at("macos", false, app), None);
    for path in [
        "/usr/local/bin/rusty-slack",
        "/u/src/target/release/bundle/Rusty Slack.app/Contents/MacOS/rusty-slack",
    ] {
        assert_eq!(at("macos", false, path), Some(NOT_INSTALLED), "{path}");
    }
    for path in [
        "/Volumes/Rusty Slack/Rusty Slack.app/Contents/MacOS/rusty-slack",
        "/private/var/folders/x/AppTranslocation/1/d/Rusty Slack.app/Contents/MacOS/rusty-slack",
    ] {
        assert_eq!(at("macos", false, path), Some(MOVE_FIRST), "{path}");
    }
    for os in ["linux", "windows"] {
        assert_eq!(at(os, false, "/opt/rusty-slack/rusty-slack"), None);
        assert_eq!(
            at(os, true, "/opt/rusty-slack/rusty-slack"),
            Some(NOT_INSTALLED)
        );
        assert_eq!(
            at(os, false, "/u/target/release/rusty-slack"),
            Some(NOT_INSTALLED)
        );
    }
}

#[test]
fn a_background_start_opens_its_window_without_a_tray_or_an_account() {
    assert!(!start_needs_window(true, true, false));
    assert!(start_needs_window(false, true, false));
    assert!(start_needs_window(true, false, false));
    // Only the button in the window reads a session again.
    assert!(start_needs_window(true, true, true));
}
