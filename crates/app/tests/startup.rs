//! Startup never waits on the session load: the window draws before the Keychain answers.

use rune::{Env, Runtime};
use rusty_slack::ui::{self, State};
use slack_auth::{SessionStore, StoredSession};
use slack_core::Status;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A session store whose Keychain read waits until the test lets it go (5 s at most).
#[derive(Clone)]
struct SlowSessions(Arc<Mutex<Receiver<()>>>);

impl SessionStore for SlowSessions {
    fn save(&self, _: &StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(vec!["T1".into()])
    }
    fn load_all(&self) -> slack_auth::Result<Vec<StoredSession>> {
        let _ = self.0.lock().unwrap().recv_timeout(Duration::from_secs(5));
        Ok(Vec::new())
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        Ok(())
    }
}

fn has_key(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

/// The first frame draws the loading window while the Keychain read still waits.
#[test]
fn startup_does_not_block_on_session_load() {
    let (release, wait) = channel();
    let dir = std::env::temp_dir().join(format!("rusty-slack-startup-{}", std::process::id()));
    let started = Instant::now();
    let state = State::launch(
        None,
        dir.clone(),
        SlowSessions(Arc::new(Mutex::new(wait))),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(state, ui::view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let first_frame = started.elapsed();
    assert!(
        first_frame < Duration::from_secs(1),
        "first frame after {first_frame:?}"
    );
    assert!(has_key(&rt, "sidebar-rows"), "loading window");
    assert!(!has_key(&rt, "sign-in-screen"));

    // No session: the sign-in screen follows.
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let mut no_session = false;
        rt.update(|s, _| {
            s.refresh();
            no_session = s.view_state().status == Status::NoSession;
        });
        if no_session {
            break;
        }
        assert!(Instant::now() < deadline, "no NoSession status");
        std::thread::sleep(Duration::from_millis(10));
    }
    rt.frame(0.0);
    assert!(has_key(&rt, "sign-in-screen"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_instance_lock_keeps_the_name_earlier_releases_claim() {
    assert_eq!(rusty_slack::INSTANCE_LOCK, "be.verswijvelt.rusty-slack");
}

#[test]
fn only_a_real_bundled_start_gives_way_to_a_running_old_copy() {
    use rusty_slack::old_copy::gives_way;
    assert!(gives_way(true, true, || true));
    assert!(!gives_way(true, true, || false));
    // A demo or headless start, and a build outside a bundle, do not even look.
    assert!(!gives_way(false, true, || unreachable!()));
    assert!(!gives_way(true, false, || unreachable!()));
}
