//! Startup never waits on the session load: the window draws before the Keychain answers.

use rune::{Env, Runtime};
use rusty_slack::ui::{self, State};
use slack_auth::{SessionStore, StoredSession};
use slack_core::Status;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A session store whose Keychain read waits until the test lets it go (60 s at most), and says
/// when it is over.
#[derive(Clone)]
struct SlowSessions(Arc<Mutex<Receiver<()>>>, Arc<AtomicBool>);

impl SessionStore for SlowSessions {
    fn save(&self, _: &StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(vec!["T1".into()])
    }
    fn load_all(&self) -> slack_auth::Result<Vec<StoredSession>> {
        let _ = self.0.lock().unwrap().recv_timeout(Duration::from_secs(60));
        self.1.store(true, Ordering::SeqCst);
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
    let dir = std::env::temp_dir().join(format!("rusty-slack-startup-{}", std::process::id()));
    // A start to its first frame, with the Keychain read still waiting.
    let start = || {
        let (release, wait) = channel();
        let loaded = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let state = State::launch(
            None,
            dir.clone(),
            SlowSessions(Arc::new(Mutex::new(wait)), loaded.clone()),
            chrono_tz::Tz::UTC,
        );
        let mut rt = Runtime::new(state, ui::view, (800.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let took = started.elapsed();
        // Only this test ends the read, so a frame that waited on it would find it over.
        assert!(
            !loaded.load(Ordering::SeqCst),
            "the first frame waited on the Keychain"
        );
        (took, release, rt)
    };
    // A wait that gives up by itself leaves the read going, so only the clock shows it. The
    // fastest of three: load slows one start, a wait slows them all.
    let (first, ..) = start();
    let (second, ..) = start();
    let (third, release, mut rt) = start();
    let fastest = first.min(second).min(third);
    assert!(
        fastest < Duration::from_millis(1500),
        "every first frame took {fastest:?} or more"
    );
    assert!(has_key(&rt, "sidebar-rows"), "loading window");
    assert!(!has_key(&rt, "sign-in-screen"));

    // No session: the sign-in screen follows.
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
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

/// A file of the repo, by its path from the root.
fn repo_file(path: &str) -> String {
    let path = format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Without the text macOS ends the app when it asks for the microphone.
#[test]
fn the_plist_has_the_microphone_usage_string() {
    let plist = repo_file("packaging/macos/Info.plist.in");
    let (_, rest) = plist
        .split_once("<key>NSMicrophoneUsageDescription</key><string>")
        .expect("the usage string");
    let (text, _) = rest.split_once("</string>").unwrap();
    assert!(!text.trim().is_empty());
    // Both bundles are made from this plist.
    for script in ["scripts/run", "scripts/package"] {
        assert!(repo_file(script).contains("packaging/macos/Info.plist.in >"));
    }
}

#[test]
fn only_the_app_signature_gets_the_microphone_entitlement() {
    let entitlements = repo_file("packaging/macos/entitlements.plist");
    let keys: Vec<&str> = entitlements
        .lines()
        .filter(|l| l.contains("<key>"))
        .map(str::trim)
        .collect();
    assert_eq!(
        keys,
        [
            "<key>com.apple.security.device.audio-input</key><true/>",
            "<key>com.apple.security.device.camera</key><true/>",
        ]
    );
    let package = repo_file("scripts/package");
    let passes: Vec<&str> = package
        .lines()
        .filter(|l| l.contains("--entitlements"))
        .map(str::trim)
        .collect();
    assert_eq!(
        passes,
        [r#""${sign[@]}" --entitlements packaging/macos/entitlements.plist "$app""#]
    );
    let helper = r#""${sign[@]}" "$app/Contents/MacOS/rusty-slack-signin""#;
    assert!(package.lines().any(|l| l.trim() == helper));
}

/// Without it macOS ends the app when it asks for the camera.
#[test]
fn the_plist_has_the_camera_usage_string() {
    let plist = repo_file("packaging/macos/Info.plist.in");
    let line = "<key>NSCameraUsageDescription</key>\
                <string>Rusty Slack records video clips you choose to send.</string>";
    assert!(plist.contains(line));
}
