//! Update check: is there a newer published release on GitHub. Notice only, no install.

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use slack_api::{Release, Releases};
use tokio::sync::Notify;
use url::Url;

const RELEASE_URL_PREFIX: &str = "https://github.com/";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// How often the checker looks at the wall clock. A sleeping Mac stops tokio's clock, so the
/// due time is judged by `SystemTime`.
const POLL: Duration = Duration::from_secs(10 * 60);
const RETRY: Duration = Duration::from_secs(30 * 60);

/// When the checker looks: a check is due `every` after the last good one, or `retry` after a
/// failed one; the wall clock is read every `poll`.
#[derive(Clone, Copy)]
pub struct Timing {
    pub every: Duration,
    pub poll: Duration,
    pub retry: Duration,
}

/// The wall clock, injectable.
pub type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;

/// A newer release the user can look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateNotice {
    /// Without the leading `v`.
    pub version: String,
    pub url: String,
}

impl UpdateNotice {
    /// The banner sentence.
    pub fn text(&self) -> String {
        format!(
            "A new version of Rusty Slack is available (v{}).",
            self.version
        )
    }
}

/// One release lookup. Errors are not looked at beyond "failed".
pub type Fetch = Box<
    dyn Fn() -> Pin<Box<dyn Future<Output = slack_api::Result<Option<Release>>> + Send>>
        + Send
        + Sync,
>;

fn parse(v: &str) -> Option<[u64; 3]> {
    let v = v.strip_prefix('v').unwrap_or(v);
    let mut parts = v.split('.');
    let mut out = [0; 3];
    for slot in &mut out {
        let p = parts.next()?;
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = p.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

/// Whether `tag` is a newer version than `current`. A pre-release or malformed tag never is.
pub fn newer(current: &str, tag: &str) -> bool {
    match (parse(current), parse(tag)) {
        (Some(c), Some(t)) => t > c,
        _ => false,
    }
}

#[derive(Default)]
struct Shared {
    latest: Option<UpdateNotice>,
    dismissed: HashSet<String>,
    on_change: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// Checks at launch and then daily on its own thread.
pub struct UpdateChecker {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<Notify>,
}

impl UpdateChecker {
    /// Checks GitHub's `releases/latest` (anonymous).
    pub fn github(current: &str) -> Self {
        let base = Url::parse("https://api.github.com").expect("GitHub URL");
        Self::daily(
            current,
            Box::new(move || {
                // Built here, on the checker's thread: the first client reads the certificates.
                let base = base.clone();
                Box::pin(async move { Releases::new(base).latest().await })
            }),
        )
    }

    /// Checks now and then every 24 h of wall-clock time.
    fn daily(current: &str, fetch: Fetch) -> Self {
        let timing = Timing {
            every: DAY,
            poll: POLL,
            retry: RETRY,
        };
        Self::spawn(current, fetch, timing, Arc::new(SystemTime::now))
    }

    /// [`Self::github`] with an injected fetch (tests).
    #[cfg(feature = "test-support")]
    pub fn start(current: &str, fetch: Fetch) -> Self {
        Self::daily(current, fetch)
    }

    /// [`Self::start`] with injected timing and clock (tests).
    #[cfg(feature = "test-support")]
    pub fn start_timed(current: &str, fetch: Fetch, timing: Timing, now: Clock) -> Self {
        Self::spawn(current, fetch, timing, now)
    }

    /// A notice that never changes and needs no network (the demo).
    pub fn fixed(notice: UpdateNotice) -> Self {
        let shared = Shared {
            latest: Some(notice),
            ..Shared::default()
        };
        Self {
            shared: Arc::new(Mutex::new(shared)),
            stop: Arc::new(Notify::new()),
        }
    }

    /// Calls `f` whenever a check changed the notice (from the checker's thread), and once now
    /// when there is one already.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        let f: Arc<dyn Fn() + Send + Sync> = Arc::new(f);
        let has = {
            let mut g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            g.on_change = Some(f.clone());
            g.latest.is_some()
        };
        if has {
            f();
        }
    }

    fn spawn(current: &str, fetch: Fetch, timing: Timing, now: Clock) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let stop = Arc::new(Notify::new());
        let (s, n, current) = (shared.clone(), stop.clone(), current.to_owned());
        let spawned = std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(async move {
                    let mut due = now();
                    loop {
                        if now() >= due {
                            // A failed fetch keeps the last notice and retries sooner.
                            let wait = match fetch().await {
                                Ok(release) => {
                                    let notice = release.and_then(|r| notice_for(&current, &r));
                                    let wake = {
                                        let mut g = s.lock().unwrap_or_else(|e| e.into_inner());
                                        let changed = g.latest != notice;
                                        g.latest = notice;
                                        g.on_change.clone().filter(|_| changed)
                                    };
                                    if let Some(f) = wake {
                                        f();
                                    }
                                    timing.every
                                }
                                Err(_) => timing.retry,
                            };
                            due = now() + wait;
                        }
                        tokio::select! {
                            () = tokio::time::sleep(timing.poll) => {}
                            () = n.notified() => return,
                        }
                    }
                });
            });
        drop(spawned);
        Self { shared, stop }
    }

    /// The newer release to tell the user about, unless dismissed.
    pub fn notice(&self) -> Option<UpdateNotice> {
        let g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        g.latest
            .clone()
            .filter(|n| !g.dismissed.contains(&n.version))
    }

    /// Hides `version` for this run. A newer version shows again.
    pub fn dismiss(&self, version: &str) {
        let v = version.strip_prefix('v').unwrap_or(version).to_owned();
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dismissed
            .insert(v);
    }
}

impl Drop for UpdateChecker {
    fn drop(&mut self) {
        self.stop.notify_one();
    }
}

fn notice_for(current: &str, r: &Release) -> Option<UpdateNotice> {
    (newer(current, &r.tag) && r.html_url.starts_with(RELEASE_URL_PREFIX)).then(|| UpdateNotice {
        version: r.tag.strip_prefix('v').unwrap_or(&r.tag).to_owned(),
        url: r.html_url.clone(),
    })
}
