//! Which live messages are said aloud to a screen reader, and as what. Only one that needs no
//! notification: it lands where the user is looking.

use crate::model::{Model, Names, Thread, written};
use crate::notify::{author, plain, truncate};
use crate::said::attributed;
use crate::stand_in::{StandIn, stand_in};
use slack_store::MessageRecord;
use std::collections::HashSet;

/// What [`announcement`] needs to know besides the message.
pub(crate) struct AnnounceCtx<'a> {
    pub me: &'a str,
    /// The conversation in the user's sight, in the window in front, when a new message joins
    /// its rows.
    pub seen: Option<&'a str>,
    /// The open thread of that window.
    pub thread: Option<&'a Thread>,
    pub names: &'a Names<'a>,
}

/// "Name: message" for someone else's `msg` in the conversation or thread on screen.
pub(crate) fn announcement(msg: &MessageRecord, ctx: &AnnounceCtx) -> Option<String> {
    // An app's post is chat too.
    let subtype = msg.subtype.as_deref();
    let chat = written(subtype) || subtype == Some("bot_message");
    if !chat || msg.user.as_deref() == Some(ctx.me) {
        return None;
    }
    let root = msg.thread_ts.as_deref().filter(|t| *t != msg.ts);
    let in_channel = root.is_none() || msg.subtype.as_deref() == Some("thread_broadcast");
    let shown = in_channel && ctx.seen == Some(msg.channel.as_str())
        || root.is_some_and(|r| ctx.thread.is_some_and(|t| t.is(&msg.channel, r)));
    if !shown {
        return None;
    }
    let author = author(msg, ctx.names);
    let text = plain(&msg.text, ctx.names);
    if !text.is_empty() {
        return Some(truncate(&attributed(&author, &text, subtype)));
    }
    let said = match stand_in(msg, ctx.names, &HashSet::new())? {
        StandIn::Did(did) => format!("{author} {did}"),
        StandIn::Title(title) => format!("{author}: {title}"),
    };
    Some(truncate(&said))
}

impl Model {
    /// [`crate::slash::State::add`], and what to say of it: a new one in the conversation or
    /// thread on screen, as its row reads.
    pub(crate) fn add_ephemeral(
        &mut self,
        conversation: &str,
        message: slack_api::Message,
        feedback: bool,
        tz: chrono_tz::Tz,
    ) -> Option<String> {
        if !self.slash.add(conversation, message, feedback) {
            return None;
        }
        let added = self.slash.rows.last()?;
        let front = self.front_conv()?;
        let root = added.rec.thread_ts.as_deref();
        let shown = match root.filter(|t| *t != added.rec.ts) {
            Some(r) => front.thread.as_ref().is_some_and(|t| t.is(conversation, r)),
            None => front.seen.as_deref() == Some(conversation) && front.shows_latest(conversation),
        };
        let today = chrono::Utc::now().with_timezone(&tz).date_naive();
        let row = || added.row(&self.slash.bots, &self.names(), tz);
        shown.then(|| row().a11y_label(today))
    }
}

/// What waits to be said: the last message and how many came, however many do.
#[derive(Default)]
pub(crate) struct Announcements {
    count: u32,
    last: String,
    /// A send failed since the last take.
    send_failed: bool,
    /// How many files a send that went since the last take held.
    files_sent: Option<usize>,
}

impl Announcements {
    pub fn push(&mut self, text: String) {
        self.count = self.count.saturating_add(1);
        self.last = text;
    }

    pub fn push_send_failure(&mut self) {
        self.send_failed = true;
    }

    /// Whether a send failed; it is said once.
    pub fn take_send_failure(&mut self) -> bool {
        std::mem::take(&mut self.send_failed)
    }

    pub fn push_files_sent(&mut self, count: usize) {
        self.files_sent = Some(count);
    }

    /// How many files the send that went held; it is said once.
    pub fn take_files_sent(&mut self) -> Option<usize> {
        self.files_sent.take()
    }

    /// The one message, or how many there are; no message is left.
    pub fn take(&mut self) -> Option<String> {
        let count = std::mem::take(&mut self.count);
        let last = std::mem::take(&mut self.last);
        match count {
            0 => None,
            1 => Some(last),
            n => Some(format!("{n} new messages")),
        }
    }
}
