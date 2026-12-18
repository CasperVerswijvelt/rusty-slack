//! The sign-in screen and the helper run behind its button.

use super::{
    Signin, State,
    theme::{Theme, z},
};
use rune::{El, TextStyle, col, row, text};
use slack_auth::{
    Error, KeychainStore, SessionStore, StoredSession, helper_path, run_signin_helper,
};
use slack_core::{Source, Status};

impl State {
    /// Runs the helper off the UI thread, saves the sessions, then starts `Core` on the first team.
    pub(super) fn sign_in(&mut self) {
        let Some(app) = self.app.clone() else { return };
        self.signin = Signin::Running;
        std::thread::spawn(move || {
            let result = run_signin_helper(&helper_path()).and_then(save_sessions);
            app.update(move |s, _| match result {
                Ok(first) => {
                    s.signin = Signin::Idle;
                    s.start_core(Source::Session(first), crate::system_tz());
                }
                Err(Error::Cancelled) => s.signin = Signin::Cancelled,
                Err(e) => s.signin = Signin::Failed(e.to_string()),
            });
        });
    }
}

/// Saves every session and returns the first. Errors never contain a token or cookie.
fn save_sessions(sessions: Vec<StoredSession>) -> slack_auth::Result<StoredSession> {
    let store = KeychainStore::new()?;
    for s in &sessions {
        store.save(s)?;
    }
    sessions.into_iter().next().ok_or(Error::Cancelled)
}

pub(super) fn screen(s: &State, t: &Theme) -> El {
    let running = s.signin == Signin::Running;
    let mut button = row()
        .key("sign-in")
        .role("button")
        .px(z(24.0))
        .py(z(10.0))
        .radius(z(6.0))
        .fill(t.accent_blue)
        .child(
            text(if running {
                "Waiting for the sign-in window..."
            } else if s.signin == Signin::Idle {
                "Sign in to Slack"
            } else {
                "Try again"
            })
            .font(TextStyle::new(z(13.0), 600.0))
            .color(t.sidebar_selected_text),
        );
    if running {
        button = button.opacity(0.6);
    } else {
        button = button.focusable(true).on_press(|s: &mut State| s.sign_in());
    }
    let note = match &s.signin {
        Signin::Cancelled => Some(("Sign-in cancelled.".to_string(), t.text_secondary)),
        Signin::Failed(e) => Some((format!("Sign-in failed: {e}"), t.danger)),
        Signin::Idle | Signin::Running if s.view_state().status == Status::SignedOut => Some((
            "Your Slack session has ended. Sign in again.".to_string(),
            t.text_secondary,
        )),
        Signin::Idle | Signin::Running => None,
    };
    let mut c = col()
        .key("sign-in-screen")
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .center()
        .gap(z(12.0))
        .child(
            text("rusty-slack")
                .font(TextStyle::new(z(22.0), 700.0))
                .color(t.text_strong),
        )
        .child(button)
        .child(
            text("A Slack sign-in window opens.")
                .key("sign-in-hint")
                .font(TextStyle::new(z(11.0), 400.0))
                .color(t.text_tertiary),
        );
    if let Some((msg, color)) = note {
        c = c.child(text(msg).key("sign-in-note").color(color));
    }
    c
}
