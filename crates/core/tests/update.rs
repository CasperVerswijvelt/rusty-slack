//! The update check with an injected fetch. No network.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use slack_api::Release;
use slack_core::{Fetch, Timing, UpdateChecker, newer};

fn release(tag: &str, url: &str) -> Release {
    Release {
        tag: tag.into(),
        html_url: url.into(),
    }
}

const URL: &str = "https://github.com/CasperVerswijvelt/rusty-slack/releases/tag/v0.2.0";

/// A fetch that answers with whatever `slot` holds and counts its calls.
fn fetch(slot: Arc<Mutex<Option<Release>>>, calls: Arc<AtomicUsize>) -> Fetch {
    Box::new(move || {
        calls.fetch_add(1, Ordering::SeqCst);
        let r = slot.lock().unwrap().clone();
        Box::pin(async move { Ok(r) })
    })
}

fn wait_for(mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
fn newer_compares_numeric_semver() {
    assert!(newer("0.1.9", "0.1.10"));
    assert!(newer("0.1.0", "v0.2.0"));
    assert!(newer("v0.1.0", "1.0.0"));
    assert!(!newer("0.1.0", "0.1.0"));
    assert!(!newer("0.1.0", "v0.1.0"));
    assert!(!newer("0.2.0", "0.1.9"));
    assert!(!newer("0.1.0", "0.2.0-rc.1"));
    assert!(!newer("0.1.0", "0.2"));
    assert!(!newer("0.1.0", "latest"));
    assert!(!newer("0.1.0", ""));
    assert!(!newer("0.1.0", "0.2.0.1"));
    assert!(!newer("0.1.0", "0.2.x"));
    assert!(!newer("junk", "0.2.0"));
}

#[test]
fn checker_publishes_notice_for_newer_release() {
    let slot = Arc::new(Mutex::new(Some(release("v0.2.0", URL))));
    let c = UpdateChecker::start("0.1.0", fetch(slot, Arc::default()));
    assert!(wait_for(|| c.notice().is_some()));
    let n = c.notice().unwrap();
    assert_eq!((n.version.as_str(), n.url.as_str()), ("0.2.0", URL));
}

/// A checker whose every interval is 40 ms.
fn every_40ms(current: &str, fetch: Fetch) -> UpdateChecker {
    let every = Duration::from_millis(40);
    let timing = Timing {
        every,
        poll: every,
        retry: every,
    };
    UpdateChecker::start_timed(current, fetch, timing, Arc::new(std::time::SystemTime::now))
}

#[test]
fn checker_rechecks_after_a_day() {
    let slot = Arc::new(Mutex::new(None));
    let calls = Arc::new(AtomicUsize::new(0));
    // The interval stands in for the day: the checker's runtime is its own, so the test's
    // clock cannot be paused for it.
    let c = every_40ms("0.1.0", fetch(slot.clone(), calls.clone()));
    assert!(wait_for(|| calls.load(Ordering::SeqCst) >= 1));
    assert!(c.notice().is_none());
    *slot.lock().unwrap() = Some(release("v0.2.0", URL));
    assert!(wait_for(|| c.notice().is_some()));
    assert!(calls.load(Ordering::SeqCst) >= 2);
}

#[test]
fn checker_drops_non_github_url() {
    let slot = Arc::new(Mutex::new(Some(release(
        "v0.2.0",
        "https://evil.example/x",
    ))));
    let calls = Arc::new(AtomicUsize::new(0));
    let c = UpdateChecker::start("0.1.0", fetch(slot, calls.clone()));
    assert!(wait_for(|| calls.load(Ordering::SeqCst) >= 1));
    std::thread::sleep(Duration::from_millis(50));
    assert!(c.notice().is_none());
}

#[test]
fn dismiss_hides_that_version_only() {
    let slot = Arc::new(Mutex::new(Some(release("v0.2.0", URL))));
    let calls = Arc::new(AtomicUsize::new(0));
    let c = every_40ms("0.1.0", fetch(slot.clone(), calls.clone()));
    assert!(wait_for(|| c.notice().is_some()));
    c.dismiss("0.2.0");
    assert!(c.notice().is_none());
    // Still hidden after another check of the same version.
    let seen = calls.load(Ordering::SeqCst);
    assert!(wait_for(|| calls.load(Ordering::SeqCst) > seen + 1));
    assert!(c.notice().is_none());
    // A newer version shows again.
    *slot.lock().unwrap() = Some(release(
        "v0.3.0",
        "https://github.com/CasperVerswijvelt/rusty-slack/releases/tag/v0.3.0",
    ));
    assert!(wait_for(|| c.notice().is_some()));
    assert_eq!(c.notice().unwrap().version, "0.3.0");
}

#[test]
fn checker_checks_when_wall_clock_day_has_passed() {
    use std::time::SystemTime;
    let slot = Arc::new(Mutex::new(Some(release("v0.2.0", URL))));
    let calls = Arc::new(AtomicUsize::new(0));
    // The wall clock jumps (the Mac slept) while the checker's own timer barely moved.
    let skew = Arc::new(AtomicUsize::new(0));
    let clock = {
        let skew = skew.clone();
        Arc::new(move || {
            SystemTime::now() + Duration::from_secs(skew.load(Ordering::SeqCst) as u64)
        })
    };
    let _c = UpdateChecker::start_timed(
        "0.1.0",
        fetch(slot, calls.clone()),
        Timing {
            every: Duration::from_secs(24 * 3600),
            poll: Duration::from_millis(10),
            retry: Duration::from_secs(1800),
        },
        clock,
    );
    assert!(wait_for(|| calls.load(Ordering::SeqCst) == 1));
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    skew.store(25 * 3600, Ordering::SeqCst);
    assert!(wait_for(|| calls.load(Ordering::SeqCst) >= 2));
}

#[test]
fn failed_check_retries_within_the_hour() {
    use std::time::SystemTime;
    let calls = Arc::new(AtomicUsize::new(0));
    let c2 = calls.clone();
    let failing: Fetch = Box::new(move || {
        c2.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Err(slack_api::Error::Unsupported) })
    });
    let _c = UpdateChecker::start_timed(
        "0.1.0",
        failing,
        Timing {
            every: Duration::from_secs(24 * 3600),
            poll: Duration::from_millis(10),
            retry: Duration::from_millis(40),
        },
        Arc::new(SystemTime::now),
    );
    assert!(wait_for(|| calls.load(Ordering::SeqCst) >= 3));
}

#[test]
fn on_change_fires_when_the_notice_arrives() {
    let slot = Arc::new(Mutex::new(Some(release("v0.2.0", URL))));
    let c = UpdateChecker::start("0.1.0", fetch(slot, Arc::default()));
    let woke = Arc::new(AtomicUsize::new(0));
    let w = woke.clone();
    c.on_change(move || {
        w.fetch_add(1, Ordering::SeqCst);
    });
    assert!(wait_for(|| c.notice().is_some()));
    assert!(wait_for(|| woke.load(Ordering::SeqCst) >= 1));
}

#[test]
fn fixed_notice_is_shown_without_a_fetch() {
    let c = UpdateChecker::fixed(slack_core::UpdateNotice {
        version: "0.2.0".into(),
        url: URL.into(),
    });
    assert_eq!(c.notice().unwrap().version, "0.2.0");
    c.dismiss("0.2.0");
    assert!(c.notice().is_none());
}
