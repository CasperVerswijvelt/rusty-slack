//! Start at login: asks the system off the UI thread; `slack-core` says what the switch shows.

use super::*;
use crate::login::LoginItems;
use slack_core::{LoginRow, LoginStart};

#[derive(Default)]
pub(super) struct Login {
    items: Option<Arc<dyn LoginItems>>,
    start: LoginStart,
}

impl State {
    /// The login item of this run, or why there is none.
    pub fn set_login_items(&mut self, items: Result<Arc<dyn LoginItems>, String>) {
        self.login = match items {
            Ok(items) => Login {
                items: Some(items),
                start: LoginStart::new(),
            },
            Err(why) => Login {
                items: None,
                start: LoginStart::unavailable(why),
            },
        };
    }

    pub(super) fn login_row(&self) -> LoginRow {
        self.login.start.row()
    }

    /// Reads the system's answer: it may have been changed there.
    pub(super) fn read_login(&self) {
        if let Some(items) = self.login.items.clone() {
            self.login.start.look(move || items.status(), self.wake());
        }
    }

    /// The pane came on screen.
    pub(super) fn show_login(&self) {
        self.login.start.dismiss_failure();
        self.read_login();
    }

    pub(super) fn set_start_at_login(&mut self, on: bool) {
        let Some(items) = self.login.items.clone() else {
            return;
        };
        let apply = move || {
            if let Err(e) = items.set(on) {
                eprintln!("rusty-slack: start at login: {e}");
            }
            items.status()
        };
        self.login.start.change(on, apply, self.wake());
    }

    pub(super) fn open_login_settings(&self) {
        if let Some(items) = self.login.items.clone() {
            std::thread::spawn(move || items.open_settings());
        }
    }
}
