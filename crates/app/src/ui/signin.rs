//! The sign-in screen and the helper run behind its button.

use super::{
    Signin, State,
    clickable::clickable,
    motion::Motion,
    nav_bar,
    switcher::{fade_through, fade_through_slot},
    theme::{Theme, z},
};
use super::{clickable::waiting, theme::DISABLED_OPACITY};
use rune::{El, TextStyle, Tx, col, row, text};
use slack_auth::{
    Error, KeychainStore, SessionStore, StoredSession, failure_text, helper_path, run_signin_helper,
};
use slack_core::Status;

impl State {
    /// Runs the helper off the UI thread, saves the sessions, then starts a workspace for each
    /// team (one that is already on the rail is replaced). The first team becomes the active one.
    pub(super) fn sign_in(&mut self) {
        self.signin = Signin::Running;
        self.signin_failed = false;
        let Some(app) = self.app.clone() else { return };
        std::thread::spawn(move || {
            let result = run_signin_helper(&helper_path()).and_then(save_sessions);
            // The result arrives unprompted, so the note asks for its fade (`Tx::animated`).
            app.update(move |s, tx| match result {
                Ok(teams) => {
                    s.signin = Signin::Idle;
                    s.start_saved(&teams);
                }
                Err(e) => s.signin_failed_with(&e, tx),
            });
        });
    }

    /// A helper run ended without a session. The sign-in screen shows a note for either end. Over
    /// the main view only a failure shows a banner: a cancel the person chose says nothing.
    fn signin_failed_with(&mut self, e: &Error, tx: &mut Tx) {
        self.end_signin(e);
        tx.animated();
    }

    fn end_signin(&mut self, e: &Error) {
        let cancelled = matches!(e, Error::Cancelled);
        self.signin = match cancelled {
            true => Signin::Cancelled,
            false => Signin::Failed(failure_text(e).to_string()),
        };
        if !self.shows_signin() {
            self.signin = Signin::Idle;
            self.signin_failed = !cancelled;
            self.signin_failed_text = failure_text(e);
        }
    }

    /// The "+" and "Sign in again": the same helper run as the sign-in screen's button.
    pub(super) fn add_workspace(&mut self) {
        if self.can_add_workspace() {
            self.sign_in();
        }
    }

    /// Starts the workspaces of `teams`, whose sessions the helper just saved.
    fn start_saved(&mut self, teams: &[String]) {
        let store = match KeychainStore::new() {
            Ok(store) => store,
            Err(e) => {
                self.end_signin(&e);
                return;
            }
        };
        let dir = store.data_dir().to_path_buf();
        for team in teams.iter().rev() {
            self.add_session(team, dir.clone(), store.clone(), crate::system_tz());
        }
    }
}

/// Saves every session and returns the team ids, the first one the helper listed first. Errors
/// never contain a token or cookie.
fn save_sessions(sessions: Vec<StoredSession>) -> slack_auth::Result<Vec<String>> {
    let store = KeychainStore::new()?;
    for s in &sessions {
        store.save(s)?;
    }
    match sessions.is_empty() {
        true => Err(Error::Cancelled),
        false => Ok(sessions.into_iter().map(|s| s.team_id).collect()),
    }
}

pub(super) fn screen(s: &State, t: &Theme) -> El {
    let running = s.signin == Signin::Running;
    let (id, label) = if running {
        ("label-waiting", "Waiting for the sign-in window…")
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
        .clip_x()
        .child(fade_through(
            id,
            text(label)
                .font(TextStyle::new(z(13.0), 600.0))
                .color(t.on_accent),
        ));
    // While it waits it keeps the focus it was pressed with.
    button = match running {
        true => waiting(t.off_fill(button)).opacity(DISABLED_OPACITY),
        false => clickable(
            t.off_fill(button),
            t.hover_on_accent,
            Some(|s: &mut State| s.sign_in()),
        ),
    };
    let note = match &s.signin {
        Signin::Cancelled => Some((
            "note-cancelled",
            "Sign-in cancelled.".to_string(),
            t.text_secondary,
            "status",
        )),
        Signin::Failed(e) => Some(("note-failed", e.clone(), t.danger, "alert")),
        Signin::Idle | Signin::Running
            if s.view_state().status == (Status::SignedOut { by_user: false }) =>
        {
            Some((
                "note-ended",
                "Your Slack session has ended. Sign in again.".to_string(),
                t.text_secondary,
                "status",
            ))
        }
        Signin::Idle | Signin::Running => None,
    };
    // The note's slot fades it through and eases the column's size with it. The gap above the note
    // is the note's own padding, so an empty slot adds no space.
    let note = fade_through_slot(note.map(|(id, msg, color, role)| {
        (
            id.to_string(),
            text(msg)
                .role(role)
                .wrap()
                .min_w(0.0)
                .pt(z(12.0))
                .color(color),
        )
    }));
    col()
        .key("sign-in-screen")
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .center()
        .gap(z(12.0))
        .frame_motion(Motion::size(Motion::MEDIUM))
        .children(nav_bar::drag_band(s.os))
        .child(
            text("Rusty Slack")
                .frame_motion(Motion::size(Motion::MEDIUM))
                .font(TextStyle::new(z(22.0), 700.0))
                .color(t.text_strong),
        )
        .child(button)
        .child(
            col()
                .frame_motion(Motion::size(Motion::MEDIUM))
                .child(
                    text("A Slack sign-in window opens.")
                        .key("sign-in-hint")
                        .frame_motion(Motion::size(Motion::MEDIUM))
                        .font(TextStyle::new(z(11.0), 400.0))
                        .color(t.text_tertiary),
                )
                .child(note),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    use slack_auth::SIGNIN_FAILED_TEXT;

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
            new: rel("Waiting for the sign-in window…"),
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

    #[test]
    fn cancelled_signin_shows_no_banner() {
        let mut s = State::demo(None, false, chrono_tz::Tz::UTC, None);
        s.end_signin(&Error::Cancelled);
        assert!(!s.signin_failed, "a cancel over the main view is silent");
        assert_eq!(s.signin, Signin::Idle);
        s.end_signin(&Error::HelperFailed("x".into()));
        assert!(s.signin_failed, "a failure shows the banner");
        // On the sign-in screen a cancel keeps its own note.
        let mut s = State::new(None, None, chrono_tz::Tz::UTC);
        s.end_signin(&Error::Cancelled);
        assert_eq!(s.signin, Signin::Cancelled);
        assert!(!s.signin_failed);
    }

    /// A missing WebKitGTK names the package on the sign-in screen and in the banner.
    #[test]
    fn missing_library_shows_what_to_install() {
        let shown = |rt: &Runtime<State>| {
            rt.elements().iter().any(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|x| x.contains("libwebkit2gtk-4.1-0"))
            })
        };
        for state in [
            State::new(None, None, chrono_tz::Tz::UTC),
            State::demo(None, false, chrono_tz::Tz::UTC, None),
        ] {
            let mut state = state;
            state.end_signin(&Error::HelperLibrary);
            let mut rt = Runtime::new(
                state,
                super::super::view,
                (800.0, 600.0),
                Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.frame(0.5);
            assert!(shown(&rt));
        }
    }

    /// The long missing-library text wraps at the minimum window width: the text and Dismiss stay
    /// inside the window on the sign-in screen and in the banner.
    #[test]
    fn long_failure_text_fits_the_minimum_window() {
        const W: f32 = 732.0;
        for state in [
            State::new(None, None, chrono_tz::Tz::UTC),
            State::demo(None, false, chrono_tz::Tz::UTC, None),
        ] {
            let mut state = state;
            state.end_signin(&Error::HelperLibrary);
            let banner = state.signin_failed;
            let mut rt = Runtime::new(state, super::super::view, (W, 540.0), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.frame(0.5);
            let els = rt.elements();
            let inside = |r: [f32; 4], what: &str| {
                assert!(
                    r[0] >= -0.5 && r[0] + r[2] <= W + 0.5,
                    "{what} inside the window (banner={banner}): {r:?}"
                );
            };
            let msg = els
                .iter()
                .find(|e| {
                    e.text
                        .as_deref()
                        .is_some_and(|x| x.contains("libwebkit2gtk-4.1-0"))
                })
                .expect("text")
                .rect;
            inside(msg, "text");
            if banner {
                let b = els
                    .iter()
                    .find(|e| e.key.as_deref() == Some("banner-signin-retry"))
                    .expect("Dismiss")
                    .rect;
                inside(b, "Dismiss");
                assert!(b[2] > 40.0, "Dismiss keeps its width: {b:?}");
                assert!(msg[0] + msg[2] <= b[0] + 0.5, "text ends before Dismiss");
            }
        }
    }

    /// A failed sign-in says the plain text on screen, never the error's detail.
    #[test]
    fn signin_failure_shows_plain_text() {
        let detail = "secret-helper-detail";
        let shown = |rt: &Runtime<State>, t: &str| {
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref().is_some_and(|x| x.contains(t)))
        };
        let run = |mut state: State| {
            state.end_signin(&Error::HelperFailed(detail.into()));
            let mut rt = Runtime::new(
                state,
                super::super::view,
                (800.0, 600.0),
                Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.frame(0.5);
            rt
        };
        // The sign-in screen, and the banner over the main view.
        for state in [
            State::new(None, None, chrono_tz::Tz::UTC),
            State::demo(None, false, chrono_tz::Tz::UTC, None),
        ] {
            let rt = run(state);
            assert!(shown(&rt, SIGNIN_FAILED_TEXT), "the plain text shows");
            assert!(!shown(&rt, detail), "the detail never does");
        }
    }

    /// The note after a cancel fades in over the second half of 250 ms and the column eases with it.
    #[test]
    fn signin_note_fades_in_and_the_column_eases() {
        let state = State::new(None, None, chrono_tz::Tz::UTC);
        let mut rt = Runtime::new(
            state,
            super::super::view,
            (800.0, 600.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let button_y = |rt: &Runtime<State>| {
            rt.elements()
                .iter()
                .find(|e| e.key.as_deref() == Some("sign-in"))
                .map(|e| e.rect[1])
                .expect("button")
        };
        let note = |rt: &Runtime<State>| {
            rt.elements()
                .iter()
                .find(|e| e.text.as_deref() == Some("Sign-in cancelled."))
                .map_or(0.0, |e| e.opacity)
        };
        let title_y = |rt: &Runtime<State>| {
            rt.elements()
                .iter()
                .find(|e| e.text.as_deref() == Some("Rusty Slack"))
                .map(|e| (e.rect[1], e.target[1]))
                .expect("title")
        };
        let y0 = button_y(&rt);
        rt.update(|s, tx| {
            s.signin = Signin::Cancelled;
            tx.animated();
        });
        rt.frame(0.0);
        assert!(note(&rt) < 0.01, "note not shown at 0 ms");
        let y_start = button_y(&rt);
        rt.frame(0.125);
        let n125 = note(&rt);
        let y_mid = button_y(&rt);
        rt.frame(0.125);
        let n250 = note(&rt);
        let y_end = button_y(&rt);
        println!("note 125 ms {n125}, 250 ms {n250}; button y {y0} {y_start} {y_mid} {y_end}");
        let (ty, ty_target) = title_y(&rt);
        assert!(
            (ty - ty_target).abs() < 0.5,
            "title at its final position at 250 ms: {ty} vs {ty_target}"
        );
        assert!(n125 < 0.02, "note hidden at 125 ms: {n125}");
        assert!(n250 > 0.99, "note whole at 250 ms: {n250}");
        assert!(
            (y_start - y0).abs() < 1.0 && y_mid < y_start && y_end < y_mid,
            "column eases up: {y0} {y_start} {y_mid} {y_end}"
        );
    }
}
