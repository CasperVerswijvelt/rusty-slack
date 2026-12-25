//! Start at login, as the system keeps it. Tests replace [`LoginItems`]; the real one is built
//! only by [`items_for`], in `main`.

use crate::APP_ID;
use crate::lifecycle::real_shell_allowed;
use crate::startup::{BACKGROUND_ARG, RunMode};
use rune::login_item::{self, LoginItemOptions, LoginItemStatus};
use slack_core::{APP_NAME, LoginState, not_installed};
use std::ffi::OsString;
use std::sync::Arc;

/// The system's login item of this app. Every call blocks: never on the UI thread.
pub trait LoginItems: Send + Sync + 'static {
    fn status(&self) -> LoginState;
    fn set(&self, on: bool) -> Result<(), String>;
    /// Opens the system's Login Items (macOS).
    fn open_settings(&self);
}

struct System(LoginItemOptions);

impl LoginItems for System {
    fn status(&self) -> LoginState {
        state_of(login_item::status_with(&self.0))
    }

    fn set(&self, on: bool) -> Result<(), String> {
        login_item::set_enabled_with(on, &self.0)
            .map(drop)
            .map_err(|e| e.to_string())
    }

    fn open_settings(&self) {
        if let Err(e) = login_item::open_settings() {
            eprintln!("rusty-slack: Login Items did not open: {e}");
        }
    }
}

fn state_of(status: LoginItemStatus) -> LoginState {
    match status {
        LoginItemStatus::Enabled => LoginState::On,
        // Not found: nothing is registered yet, and registering is how to find out more.
        LoginItemStatus::Disabled | LoginItemStatus::NotFound => LoginState::Off,
        LoginItemStatus::RequiresApproval => LoginState::NeedsApproval,
        LoginItemStatus::Unsupported => {
            LoginState::Unavailable("This system can't start apps at login.".to_string())
        }
    }
}

/// The login item of this run, or why it has none: only a real run of an installed copy has one.
pub fn items_for(
    env: impl Fn(&str) -> Option<OsString>,
    mode: RunMode,
) -> Result<Arc<dyn LoginItems>, String> {
    if mode.demo {
        return Err("Not available in the demo.".to_string());
    }
    if !real_shell_allowed(env, mode) {
        return Err("Not available in this run.".to_string());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(why) = not_installed(std::env::consts::OS, cfg!(debug_assertions), &exe) {
        return Err(why.to_string());
    }
    let options = LoginItemOptions::new()
        .app_id(APP_ID)
        .display_name(APP_NAME)
        // Rune passes arguments on Windows and Linux only.
        .arg(BACKGROUND_ARG);
    Ok(Arc::new(System(options)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_item_nobody_registered_can_be_turned_on() {
        assert_eq!(state_of(LoginItemStatus::NotFound), LoginState::Off);
        assert!(matches!(
            state_of(LoginItemStatus::Unsupported),
            LoginState::Unavailable(_)
        ));
    }

    #[test]
    fn a_demo_or_an_agent_run_has_no_login_item() {
        let real = RunMode {
            demo: false,
            headless: false,
        };
        let demo = RunMode { demo: true, ..real };
        assert!(items_for(|_| None, demo).is_err());
        assert!(items_for(|_| Some("1".into()), real).is_err());
    }
}
