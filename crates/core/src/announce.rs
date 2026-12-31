//! Which live messages are said aloud to a screen reader, and as what. Only one that needs no
//! notification: it lands where the user is looking.

use crate::model::{Model, Names, Thread, written};
use crate::notify::{author, plain, truncate};
use crate::said::attributed;
use crate::stand_in::{StandIn, stand_in};
use crate::view_sidebar::draws_unread;
use crate::{Status, ViewState};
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

/// What the unread summary key says: unread conversations and mentions, by workspace when more
/// than one is signed in. A muted conversation counts only when it mentions you, as on badges.
pub fn unread_summary<'a>(views: impl IntoIterator<Item = &'a ViewState>) -> String {
    let signed_in: Vec<(&str, String)> = views
        .into_iter()
        .filter(|v| !matches!(v.status, Status::SignedOut { .. } | Status::NoSession))
        .map(|v| (v.workspace_name.as_str(), unread_counts(v)))
        .collect();
    if signed_in.iter().all(|(_, counts)| counts.is_empty()) {
        return "No unread messages".into();
    }
    if let [(_, counts)] = &signed_in[..] {
        return counts.clone();
    }
    let each = |(name, counts): &(&str, String)| match counts.is_empty() {
        true => format!("{name}: no unread messages"),
        false => format!("{name}: {counts}"),
    };
    signed_in.iter().map(each).collect::<Vec<_>>().join(". ")
}

/// "2 unread conversations, 1 mention", or nothing.
fn unread_counts(view: &ViewState) -> String {
    let rows = view.sections.iter().flat_map(|s| &s.rows);
    let unread = rows
        .clone()
        .filter(|r| draws_unread(r.unread, r.muted, r.mentions))
        .count();
    let mentions: u32 = rows.map(|r| r.mentions).sum();
    let s = |n: usize| if n == 1 { "" } else { "s" };
    let mut said = Vec::new();
    if unread > 0 {
        said.push(format!("{unread} unread conversation{}", s(unread)));
    }
    if mentions > 0 {
        said.push(format!("{mentions} mention{}", s(mentions as usize)));
    }
    said.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::tests::row;
    use crate::vip_section::section;
    use crate::{ChannelKind, ChannelRow};

    fn view(name: &str, status: Status, rows: &[(bool, bool, u32)]) -> ViewState {
        let rows = rows.iter().map(|&(unread, muted, mentions)| ChannelRow {
            unread,
            muted,
            mentions,
            ..row("C1", "general", ChannelKind::Channel)
        });
        ViewState {
            workspace_name: name.into(),
            status,
            sections: vec![section(rows.collect())],
            ..ViewState::default()
        }
    }

    #[test]
    fn the_unread_summary_counts_as_the_badges_do_and_names_each_of_several_workspaces() {
        // Unread, muted and unread, muted with mentions.
        let acme = view(
            "Acme",
            Status::Ready,
            &[(true, false, 0), (true, true, 0), (false, true, 2)],
        );
        let quiet = view("Globex", Status::Ready, &[(true, true, 0)]);
        let gone = view("Initech", Status::NoSession, &[(true, false, 1)]);
        assert_eq!(
            unread_summary([&acme, &gone]),
            "2 unread conversations, 2 mentions"
        );
        assert_eq!(
            unread_summary([&acme, &quiet]),
            "Acme: 2 unread conversations, 2 mentions. Globex: no unread messages"
        );
        assert_eq!(unread_summary([&quiet, &gone]), "No unread messages");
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
