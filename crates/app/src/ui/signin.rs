//! The sign-in screen and the helper run behind its button.

use super::{
    Signin, State,
    motion::Motion,
    switcher::fade_through,
    theme::{Theme, z},
};
use rune::{El, TextStyle, col, row, text};
use slack_auth::{
    Error, KeychainStore, SessionStore, StoredSession, helper_path, run_signin_helper,
};
use slack_core::{Source, Status};
use std::time::Duration;

impl State {
    /// Runs the helper off the UI thread, saves the sessions, then starts `Core` on the first team.
    pub(super) fn sign_in(&mut self) {
        self.signin = Signin::Running;
        let Some(app) = self.app.clone() else { return };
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
    let (id, label) = if running {
        ("label-waiting", "Waiting for the sign-in window...")
    } else if s.signin == Signin::Idle {
        ("label-idle", "Sign in to Slack")
    } else {
        ("label-retry", "Try again")
    };
    let mut button = row()
        .key("sign-in")
        .role("button")
        .px(z(24.0))
        .py(z(10.0))
        .radius(z(6.0))
        .fill(t.accent_blue)
        // The button resizes to its label; the label fades through so it never overflows.
        .frame_motion(Motion::size(Motion::MEDIUM))
        .opacity_motion(Motion::fade(Motion::SHORT, Duration::ZERO))
        .clip_x()
        .child(fade_through(
            id,
            text(label)
                .font(TextStyle::new(z(13.0), 600.0))
                .color(t.sidebar_selected_text),
        ));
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

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    /// Label opacities relative to the button's own (it dims while waiting), and the button width.
    struct Sample {
        old: f32,
        new: f32,
        width: f32,
        target: f32,
    }

    fn sample(rt: &Runtime<State>) -> Sample {
        let els = rt.elements();
        let b = els
            .iter()
            .find(|e| e.key.as_deref() == Some("sign-in"))
            .expect("button");
        let rel = |t: &str| {
            els.iter()
                .find(|e| e.text.as_deref() == Some(t))
                .map_or(0.0, |e| e.opacity / b.opacity)
        };
        Sample {
            old: rel("Sign in to Slack"),
            new: rel("Waiting for the sign-in window..."),
            width: b.rect[2],
            target: b.target[2],
        }
    }

    /// The click starts the swap; the frames then step 125 ms each (Rune advances by the `dt` given).
    #[test]
    fn signin_label_fades_through_while_button_resizes() {
        let state = State::new(None, None, chrono_tz::Tz::UTC);
        let mut rt = Runtime::new(
            state,
            super::super::view,
            (800.0, 600.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.click("sign-in");
        rt.frame(0.0);
        let t0 = sample(&rt);
        assert!(t0.old > 0.95 && t0.new < 0.01, "old label whole at 0 ms");
        assert!(
            t0.width < t0.target,
            "button starts narrower than its target"
        );

        rt.frame(0.125);
        let t125 = sample(&rt);
        assert!(t125.old < 0.02, "old label gone at 125 ms: {}", t125.old);
        assert!(
            t125.new < 0.1,
            "new label not yet shown at 125 ms: {}",
            t125.new
        );

        rt.frame(0.125);
        let t250 = sample(&rt);
        assert!(
            t250.new > 0.99 && t250.old < 0.01,
            "new label whole at 250 ms"
        );
        assert!(
            (t250.width - t250.target).abs() < 0.5,
            "button at its target at 250 ms"
        );
    }
}
