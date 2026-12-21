//! Typing: who is typing where (in), and our own throttled `typing` frames (out).

use crate::model::Model;
use crate::realtime_messages::fetch_authors;
use crate::source::SlackSource;
use crate::sync::{Ctx, ViewState};
use slack_api::OutFrame;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;

/// How long a `user_typing` shows after the last one (not documented; phase 3 default 11).
pub(crate) const TYPING_SHOWN: Duration = Duration::from_secs(6);
/// At most one `typing` frame per conversation or thread this often (Slack's documented rate).
pub(crate) const TYPING_EVERY: Duration = Duration::from_secs(3);

/// Someone typing, until `until`.
pub(crate) struct Typing {
    pub channel: String,
    pub thread_ts: Option<String>,
    pub user: String,
    pub until: Instant,
}

/// Someone typing, as the view shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypingEntry {
    pub channel: String,
    /// The thread typed in; `None` for the conversation itself.
    pub thread_ts: Option<String>,
    pub user: String,
    /// Display name, as message rows name the user.
    pub name: String,
}

impl ViewState {
    /// The line under the composer of `channel` (and thread `thread_ts`): "Ana is typing…",
    /// "Ana and Bo are typing…", "Several people are typing…"; `None` when nobody is.
    pub fn typing_line(&self, channel: &str, thread_ts: Option<&str>) -> Option<String> {
        self.typing_marked(channel, thread_ts).map(|(line, _)| line)
    }

    /// The typing line with the byte ranges of the names in it, which the UI draws bold.
    pub fn typing_marked(
        &self,
        channel: &str,
        thread_ts: Option<&str>,
    ) -> Option<(String, Vec<std::ops::Range<usize>>)> {
        let names: Vec<&str> = self
            .typing
            .iter()
            .filter(|t| t.channel == channel && t.thread_ts.as_deref() == thread_ts)
            .map(|t| t.name.as_str())
            .collect();
        let (mut line, mut marks) = (String::new(), Vec::new());
        let mut push = |s: &str, bold: bool| {
            if bold {
                marks.push(line.len()..line.len() + s.len());
            }
            line.push_str(s);
        };
        match names.as_slice() {
            [] => return None,
            [a] => {
                push(a, true);
                push(" is typing…", false);
            }
            [a, b] => {
                push(a, true);
                push(" and ", false);
                push(b, true);
                push(" are typing…", false);
            }
            _ => push("Several people are typing…", false),
        }
        Some((line, marks))
    }
}

/// A `user_typing` event: shown for [`TYPING_SHOWN`] after the last one. You never show.
/// Returns whether the view changed.
pub(crate) fn typing_in<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    user: String,
    thread_ts: Option<String>,
) -> bool {
    let until = Instant::now() + TYPING_SHOWN;
    let (added, unknown) = {
        let mut m = ctx.model.lock().unwrap();
        if m.self_id.as_deref() == Some(user.as_str()) {
            return false;
        }
        let known = m.users.contains_key(&user);
        let found = m
            .typing
            .iter_mut()
            .find(|t| t.channel == channel && t.thread_ts == thread_ts && t.user == user);
        match found {
            Some(t) => {
                t.until = until;
                (false, false)
            }
            None => {
                m.typing.push(Typing {
                    channel,
                    thread_ts,
                    user: user.clone(),
                    until,
                });
                (true, !known)
            }
        }
    };
    tokio::spawn(expire(ctx.clone(), until));
    if unknown {
        tokio::spawn(fetch_authors(ctx.clone(), vec![user]));
    }
    added
}

/// Drops the typing that ran out by `until`, then publishes if any did.
async fn expire<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, until: Instant) {
    tokio::time::sleep_until(until).await;
    let changed = {
        let mut m = ctx.model.lock().unwrap();
        let before = m.typing.len();
        let now = Instant::now();
        m.typing.retain(|t| t.until > now);
        m.typing.len() != before
    };
    if changed && !*ctx.stop.borrow() {
        ctx.publish();
    }
}

/// A message from `user` in `channel` ends their typing there, threads included.
pub(crate) fn message_from(m: &mut Model, channel: &str, user: Option<&str>) {
    if let Some(user) = user {
        m.typing.retain(|t| t.channel != channel || t.user != user);
    }
}

/// [`crate::Command::Typing`]: one `typing` frame per conversation or thread per
/// [`TYPING_EVERY`], only while connected.
pub(crate) fn typing_out<S>(ctx: &Ctx<S>, channel: String, thread_ts: Option<String>) {
    let now = Instant::now();
    let key = (channel, thread_ts);
    {
        let mut m = ctx.model.lock().unwrap();
        if !m.connected {
            return;
        }
        m.typing_sent
            .retain(|_, at| now.duration_since(*at) < TYPING_EVERY);
        if m.typing_sent.contains_key(&key) {
            return;
        }
    }
    let frame = OutFrame::Typing {
        channel: key.0.clone(),
        thread_ts: key.1.clone(),
    };
    if ctx.send_frame(frame) {
        ctx.model.lock().unwrap().typing_sent.insert(key, now);
    }
}
