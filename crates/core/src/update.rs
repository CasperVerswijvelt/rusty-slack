//! Update check: is there a newer published release on GitHub. Notice only, no install.

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use slack_api::{Release, Releases};
use tokio::sync::Notify;
use url::Url;

const RELEASE_URL_PREFIX: &str = "https://github.com/";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A newer release the user can look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateNotice {
    /// Without the leading `v`.
    pub version: String,
    pub url: String,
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
        let releases = Releases::new(base);
        Self::start(
            current,
            Box::new(move || {
                let r = releases.clone();
                Box::pin(async move { r.latest().await })
            }),
        )
    }

    /// Checks now and then every 24 h.
    pub fn start(current: &str, fetch: Fetch) -> Self {
        Self::start_every(current, fetch, DAY)
    }

    #[doc(hidden)]
    pub fn start_every(current: &str, fetch: Fetch, every: Duration) -> Self {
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
                    loop {
                        // A failed fetch keeps the last notice.
                        if let Ok(release) = fetch().await {
                            let notice = release.and_then(|r| notice_for(&current, &r));
                            s.lock().unwrap_or_else(|e| e.into_inner()).latest = notice;
                        }
                        tokio::select! {
                            () = tokio::time::sleep(every) => {}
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
