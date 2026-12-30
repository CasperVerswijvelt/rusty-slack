//! System notifications. The real sink (`rune-notify`) exists only in a run a person started:
//! under Claude Code, in a snap, in tests and in a headless run the sink is a no-op (the first
//! real post raises the macOS permission prompt).

use crate::startup::RunMode;
use crate::ui::State;
use rune::AppHandle;
use slack_core::{NoticeTarget, Notification};
use std::ffi::OsString;
use std::sync::Arc;
#[cfg(feature = "test-support")]
use std::sync::Mutex;

/// Where notifications go. A click comes back through [`State::notice_clicked`].
pub trait Notifier: Send + Sync {
    fn post(&self, n: &Notification);
    /// Takes the posted ones with these ids ([`Notification::id`]) out of the system's list.
    /// Never blocks.
    fn remove(&self, ids: &[String]);
    /// Reads what the system still lists and hands it to [`State::adopt_notifications`].
    fn adopt_delivered(&self) {}
    /// Whether this posts to the system.
    fn is_real(&self) -> bool {
        false
    }
}

/// Drops every notification.
pub struct NoopNotifier;

impl Notifier for NoopNotifier {
    fn post(&self, _: &Notification) {}
    fn remove(&self, _: &[String]) {}
}

/// Keeps what was posted, for tests. Clones share the record.
#[cfg(feature = "test-support")]
#[derive(Clone, Default)]
pub struct RecordingNotifier {
    posted: Arc<Mutex<Vec<Notification>>>,
    removed: Arc<Mutex<Vec<String>>>,
    listed: Arc<Mutex<usize>>,
}

#[cfg(feature = "test-support")]
impl RecordingNotifier {
    pub fn posted(&self) -> Vec<Notification> {
        self.posted.lock().unwrap().clone()
    }

    /// How often the delivered list was asked for.
    pub fn listed(&self) -> usize {
        *self.listed.lock().unwrap()
    }

    /// The ids taken back, oldest first.
    pub fn removed(&self) -> Vec<String> {
        self.removed.lock().unwrap().clone()
    }
}

#[cfg(feature = "test-support")]
impl Notifier for RecordingNotifier {
    fn post(&self, n: &Notification) {
        self.posted.lock().unwrap().push(n.clone());
    }

    fn remove(&self, ids: &[String]) {
        self.removed.lock().unwrap().extend_from_slice(ids);
    }

    fn adopt_delivered(&self) {
        *self.listed.lock().unwrap() += 1;
    }
}

/// Posts through `rune-notify`. Only [`notifier_for`] builds one.
struct RealNotifier(AppHandle<State>);

impl RealNotifier {
    /// Routes clicks to the UI thread: bring the window forward, open the conversation.
    fn new(app: AppHandle<State>) -> Self {
        // Windows posts no toast for a process without an AppUserModelID.
        #[cfg(windows)]
        if let Err(e) =
            rune_notify::register(&rune_notify::Identity::new(crate::APP_ID, "Rusty Slack"))
        {
            eprintln!("rusty-slack: notification registration failed: {e}");
        }
        #[cfg(target_os = "linux")]
        crate::linux::name_notifications();
        let notifier = RealNotifier(app.clone());
        notifier.adopt_delivered();
        rune_notify::on_click(move |click| {
            let info = |key: &str| click.get(key).map(str::to_string);
            let Some(target) = click_target(info) else {
                return;
            };
            let team = info("team_id");
            let token = click.activation_token().unwrap_or_default().to_string();
            let main = app.clone();
            app.update(move |s, tx| {
                let team = team.unwrap_or_else(|| s.view_state().team_id.clone());
                if s.notice_in_window(&team, &target, tx) {
                    return;
                }
                // Brings the window back when it is closed (the app keeps running), or forward.
                // The token is Linux's leave to take the focus; an empty one opens without.
                main.activate(token);
                main.update(move |s, tx| {
                    s.window_reopened();
                    s.notice_clicked(&team, target);
                    s.dialog_focus(tx);
                });
            });
        });
        notifier
    }
}

impl Notifier for RealNotifier {
    fn post(&self, n: &Notification) {
        let body = n.shown_body();
        let mut note = rune_notify::Notification::new(n.id(), &n.title)
            .body(&body)
            .info("team_id", &n.team_id)
            .sound(n.system_sound());
        for (key, value) in target_info(&n.target()) {
            note = note.info(key, &value);
        }
        rune_notify::post(&note);
    }

    fn remove(&self, ids: &[String]) {
        // Queued by the library on every platform, and a no-op without a notification centre.
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        rune_notify::remove(&ids);
    }

    // What an earlier run or session left there is taken back too, once read. Linux lists
    // only this run's own.
    fn adopt_delivered(&self) {
        let listing = self.0.clone();
        rune_notify::delivered(move |list| {
            let ids: Vec<String> = list.into_iter().map(|d| d.id).collect();
            if !ids.is_empty() {
                listing.update(move |s, _| s.adopt_notifications(&ids));
            }
        });
    }

    fn is_real(&self) -> bool {
        true
    }
}

/// `target` as the system keeps it with a notification, for [`click_target`].
fn target_info(target: &NoticeTarget) -> Vec<(&'static str, String)> {
    let (channel, ts, thread) = match target {
        NoticeTarget::Conversation { channel, thread_ts } => (channel, None, thread_ts),
        NoticeTarget::Message {
            channel,
            ts,
            thread_ts,
        } => (channel, Some(ts), thread_ts),
        NoticeTarget::Later => return vec![("view", "later".into())],
    };
    let rest = [("message_ts", ts), ("thread_ts", thread.as_ref())];
    let rest = rest.into_iter().filter_map(|(k, v)| Some((k, v?.clone())));
    std::iter::once(("channel", channel.clone()))
        .chain(rest)
        .collect()
}

/// What a clicked notification opens, from what was kept with it (by an earlier version too).
fn click_target(info: impl Fn(&str) -> Option<String>) -> Option<NoticeTarget> {
    if info("view").as_deref() == Some("later") {
        return Some(NoticeTarget::Later);
    }
    let (channel, thread_ts) = (info("channel")?, info("thread_ts"));
    Some(match info("message_ts") {
        Some(ts) => NoticeTarget::Message {
            channel,
            ts,
            thread_ts,
        },
        None => NoticeTarget::Conversation { channel, thread_ts },
    })
}

/// Whether this run may post to the system: `CLAUDECODE` unset, not a headless run, `RUNE_NOTIFY`
/// not `memory`, and Rune not headless.
pub fn real_allowed(env: impl Fn(&str) -> Option<OsString>, mode: RunMode) -> bool {
    env("CLAUDECODE").is_none()
        && !env("RUNE_NOTIFY").is_some_and(|v| v == "memory")
        && !mode.headless
        && !rune_notify::is_headless()
}

/// The notifier for this run: real only when [`real_allowed`] and there is a window handle to
/// deliver clicks to; otherwise a no-op.
pub fn notifier_for(
    env: impl Fn(&str) -> Option<OsString>,
    mode: RunMode,
    app: Option<AppHandle<State>>,
) -> Arc<dyn Notifier> {
    match app {
        Some(app) if real_allowed(env, mode) => Arc::new(RealNotifier::new(app)),
        _ => Arc::new(NoopNotifier),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(set: &'a [&'a str]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |k| {
            set.contains(&k)
                .then(|| OsString::from(if k == "RUNE_NOTIFY" { "memory" } else { "1" }))
        }
    }

    #[test]
    fn a_click_finds_the_target_again() {
        let thread = Some("1.0".to_string());
        for target in [
            NoticeTarget::Conversation {
                channel: "C1".into(),
                thread_ts: thread.clone(),
            },
            NoticeTarget::Message {
                channel: "C1".into(),
                ts: "2.0".into(),
                thread_ts: None,
            },
            NoticeTarget::Message {
                channel: "C1".into(),
                ts: "2.0".into(),
                thread_ts: thread,
            },
            NoticeTarget::Later,
        ] {
            let kept = target_info(&target);
            let get = |key: &str| kept.iter().find(|(k, _)| *k == key).map(|k| k.1.clone());
            assert_eq!(click_target(get), Some(target));
        }
        assert_eq!(click_target(|_| None), None);
    }

    #[test]
    fn notifier_is_noop_under_claude_code() {
        let none = RunMode {
            demo: false,
            headless: false,
        };
        let snap = RunMode {
            headless: true,
            ..none
        };
        assert!(real_allowed(env(&[]), none));
        assert!(!real_allowed(env(&["CLAUDECODE"]), none));
        assert!(!real_allowed(env(&["RUNE_NOTIFY"]), none));
        assert!(!real_allowed(env(&[]), snap));
        // Without a window handle, or when not allowed, nothing real is built.
        assert!(!notifier_for(env(&[]), none, None).is_real());
        assert!(!notifier_for(env(&["CLAUDECODE"]), none, None).is_real());
    }
}
