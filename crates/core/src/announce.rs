//! Which live messages are said aloud to a screen reader, and as what. Only one that needs no
//! notification: it lands where the user is looking.

use crate::model::{Names, Thread};
use crate::mrkdwn::NameLookup;
use crate::notify::{plain, truncate};
use slack_store::MessageRecord;

/// What [`announcement`] needs to know besides the message.
pub(crate) struct AnnounceCtx<'a> {
    pub me: &'a str,
    /// The window has focus.
    pub focused: bool,
    /// The conversation in the user's sight.
    pub seen: Option<&'a str>,
    /// The open thread.
    pub thread: Option<&'a Thread>,
    pub names: &'a Names<'a>,
}

/// "Name: message" for someone else's `msg` in the conversation or thread on screen.
pub(crate) fn announcement(msg: &MessageRecord, ctx: &AnnounceCtx) -> Option<String> {
    if !ctx.focused || msg.user.as_deref() == Some(ctx.me) {
        return None;
    }
    let root = msg.thread_ts.as_deref().filter(|t| *t != msg.ts);
    let in_channel = root.is_none() || msg.subtype.as_deref() == Some("thread_broadcast");
    let shown = in_channel && ctx.seen == Some(msg.channel.as_str())
        || root.is_some_and(|r| ctx.thread.is_some_and(|t| t.is(&msg.channel, r)));
    if !shown {
        return None;
    }
    let author = msg
        .user
        .as_deref()
        .and_then(|u| ctx.names.user(u))
        .or_else(|| msg.author_name.clone())
        .unwrap_or_else(|| "Someone".into());
    let text = plain(&msg.text, ctx.names);
    if !text.is_empty() {
        return Some(truncate(&format!("{author}: {text}")));
    }
    (!msg.files.is_empty()).then(|| format!("{author} sent a file"))
}

/// What waits to be said: the last message and how many came, however many do.
#[derive(Default)]
pub(crate) struct Announcements {
    count: u32,
    last: String,
}

impl Announcements {
    pub fn push(&mut self, text: String) {
        self.count = self.count.saturating_add(1);
        self.last = text;
    }

    /// The one message, or how many there are; nothing is left.
    pub fn take(&mut self) -> Option<String> {
        let taken = std::mem::take(self);
        match taken.count {
            0 => None,
            1 => Some(taken.last),
            n => Some(format!("{n} new messages")),
        }
    }
}
