//! Which new messages raise a desktop notification, and what it says.

use crate::model::{Names, mentions, mentions_user};
use crate::mrkdwn::{EmojiRef, NameLookup, Span, parse_mrkdwn};
use crate::notify_prefs::{Level, NotifyPrefs, keyword_ranges};
use crate::notify_sound::{NotifyChoices, Sound};
use crate::stand_in::line;
use crate::view::conversation_name;
use slack_store::{ConversationKind, ConversationRecord, MessageRecord};
use std::collections::HashSet;

/// The longest body, in chars, ellipsis included.
const BODY_MAX: usize = 150;

/// Why a message notifies, which picks its sound. The order is the one that matters most first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NotifyKind {
    /// A direct or group message, whatever it says, or a due reminder.
    Direct,
    /// A channel message naming you, your group, a broadcast or a keyword.
    Mention,
    /// A followed thread, or every message.
    Other,
}

/// Notifications posted together make one sound, chosen by the one that matters most. Silences
/// what must not ask the system for its sound, and returns the sound of ours to play.
pub fn batch_sounds(notes: &mut [Notification]) -> Option<Sound> {
    let first = (0..notes.len()).min_by_key(|&i| notes[i].kind)?;
    let sound = notes[first].sound;
    for (i, n) in notes.iter_mut().enumerate() {
        if i != first || sound.is_own() {
            n.sound = Sound::None;
        }
    }
    sound.is_own().then_some(sound)
}

/// Whether to flash the taskbar button: `choice` is wanted, a notification was posted and the
/// window is away.
pub fn flash(choice: bool, posted_any: bool, window_focused: bool) -> bool {
    choice && posted_any && !window_focused
}

/// The label of the switch for [`flash`], which only Windows lists.
pub fn flash_switch(windows: bool) -> Option<&'static str> {
    windows.then_some("Flash the taskbar button until you open the app")
}

/// A notification for the app to post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// The person, the group's people, or `#channel`.
    pub title: String,
    /// `Author: text` in plain text, or only who wrote when the text is hidden.
    pub body: String,
    pub channel: String,
    pub ts: String,
    /// It shows in the channel: not a reply only in its thread.
    pub in_channel: bool,
    /// The thread's root when the message is a reply: a click opens it.
    pub thread_ts: Option<String>,
    /// The workspace: a click switches to it first.
    pub team_id: String,
    /// The workspace name, set only when several workspaces are signed in
    /// ([`Notification::named_for`]).
    pub subtitle: Option<String>,
    pub kind: NotifyKind,
    /// [`Sound::None`] with "Mute all sounds from Slack" (D12).
    pub sound: Sound,
    /// It is a reminder of the saved message falling due, not a new message.
    pub reminder: Option<crate::Reminder>,
    /// Only its sound: the message is on screen, so nothing is posted.
    pub quiet: bool,
}

/// What a click on a notification opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeTarget {
    /// The conversation at its newest, and the thread of a reply.
    Conversation {
        channel: String,
        thread_ts: Option<String>,
    },
    /// This message, wherever it is.
    Message {
        channel: String,
        ts: String,
        thread_ts: Option<String>,
    },
    /// The Later list.
    Later,
}

impl Notification {
    /// Names the workspace in the subtitle when more than one is signed in.
    pub fn named_for(mut self, workspace: &str, workspaces: usize) -> Self {
        self.subtitle = (workspaces > 1 && !workspace.is_empty()).then(|| workspace.to_string());
        self
    }

    /// The system's id of it: the same for one message in every run, and no text of it.
    pub fn id(&self) -> String {
        crate::notices::id(&self.team_id, &self.notice())
    }

    pub fn target(&self) -> NoticeTarget {
        let (channel, thread_ts) = (self.channel.clone(), self.thread_ts.clone());
        match self.reminder {
            None => NoticeTarget::Conversation { channel, thread_ts },
            Some(r) if r.gone => NoticeTarget::Later,
            Some(_) => NoticeTarget::Message {
                channel,
                ts: self.ts.clone(),
                thread_ts,
            },
        }
    }

    pub(crate) fn notice(&self) -> crate::notices::Notice {
        crate::notices::Notice {
            channel: self.channel.clone(),
            ts: self.ts.clone(),
            root: self.thread_ts.clone().filter(|_| self.reminder.is_none()),
            in_channel: self.in_channel,
            due: self.reminder.map(|r| r.due),
        }
    }

    /// Whether the system plays its own sound with it.
    pub fn system_sound(&self) -> bool {
        self.sound == Sound::System
    }

    /// The body as shown: `rune-notify` has no subtitle, so the workspace name leads the body.
    pub fn shown_body(&self) -> String {
        match &self.subtitle {
            Some(w) => format!("{w}: {}", self.body),
            None => self.body.clone(),
        }
    }
}

/// What [`should_notify`] needs to know besides the message.
pub(crate) struct NotifyCtx<'a> {
    pub me: &'a str,
    /// The core's team.
    pub team_id: &'a str,
    /// The window has focus.
    pub focused: bool,
    /// The open conversation.
    pub open: Option<&'a str>,
    /// The channel and root of the thread in the pane.
    pub open_thread: Option<(&'a str, &'a str)>,
    /// This computer's own choices.
    pub local: &'a NotifyChoices,
    pub conv: &'a ConversationRecord,
    /// The conversation is muted (#14).
    pub muted: bool,
    pub names: &'a Names<'a>,
    pub prefs: &'a NotifyPrefs,
    /// The team's user groups with their members.
    pub groups: &'a [slack_api::UserGroup],
    /// Unix seconds, for temporary mutes.
    pub now: i64,
    /// Do Not Disturb holds notifications.
    pub dnd: bool,
    /// The author is a VIP who comes through it.
    pub vip: bool,
    /// Whether you follow the message's thread; `None`: not known, or no reply.
    pub followed: Option<bool>,
}

/// Whether `text` names you, a group you are in, or (with `everyone`) `@channel`, `@here` or
/// `@everyone`.
fn mentions_you(text: &str, everyone: bool, ctx: &NotifyCtx) -> bool {
    let me = if everyone { mentions } else { mentions_user };
    me(text, ctx.me)
        || text.split('<').skip(1).any(|t| {
            let token = t.split(['>', '|']).next().unwrap_or("");
            token.strip_prefix("!subteam^").is_some_and(|id| {
                ctx.groups
                    .iter()
                    .any(|g| g.id == id && g.users.iter().any(|u| u == ctx.me))
            })
        })
}

/// A notification for `msg` of `ctx.conv` by its level (the conversation's, else the group DM
/// or global one): Everything notifies every message (in a channel, thread replies only as
/// Mentions does); Mentions notifies direct messages and messages naming you, your groups or a
/// broadcast, or holding a keyword (whole word, any case); Nothing never notifies, direct
/// messages included (D10). A reply only in its thread also notifies when you follow the thread
/// (not at the Nothing level), and `@channel`, `@here` and `@everyone` in one count only then
/// (https://slack.com/help/articles/202009646). With `threads_everything` or the local thread
/// switch off, following is
/// no reason. An explicit unfollow also silences replies in direct and group messages, except a
/// direct mention. Never your own. The open conversation while the window has focus, and a reply
/// in the thread open beside it, give nothing, or with that choice on a [`Notification::quiet`]
/// one for its sound. Never a muted or temporarily muted
/// conversation. Do Not Disturb holds all but a
/// VIP's direct or group message or mention of you, and at the global Nothing those too.
pub(crate) fn should_notify(msg: &MessageRecord, ctx: &NotifyCtx) -> Option<Notification> {
    if ctx.muted || msg.user.as_deref() == Some(ctx.me) {
        return None;
    }
    if ctx.prefs.temp_muted(&msg.channel, ctx.now) {
        return None;
    }
    // Slack announces no one coming or going, at any level.
    let joined_or_left = ["channel_join", "group_join", "channel_leave", "group_leave"];
    if msg
        .subtype
        .as_deref()
        .is_some_and(|s| joined_or_left.contains(&s))
    {
        return None;
    }
    let root = msg.thread_ts.as_deref().filter(|t| *t != msg.ts);
    let quiet = ctx.focused
        && (ctx.open == Some(msg.channel.as_str())
            || root.is_some_and(|r| ctx.open_thread == Some((msg.channel.as_str(), r))));
    if quiet && !ctx.local.focused_sound {
        return None;
    }
    let kind = ctx.conv.kind;
    let text = plain(&msg.text, ctx.names);
    let reply = msg.thread_ts.as_ref().is_some_and(|t| *t != msg.ts)
        && msg.subtype.as_deref() != Some("thread_broadcast");
    // Left the thread: in a direct or group message only a direct mention still notifies.
    if reply
        && ctx.followed == Some(false)
        && kind != ConversationKind::Channel
        && !mentions_user(&msg.text, ctx.me)
    {
        return None;
    }
    // `threads_everything` or the local switch off takes following as a reason.
    let follows = reply
        && ctx.followed == Some(true)
        && ctx.prefs.followed_threads
        && ctx.local.thread_replies;
    let named = || {
        mentions_you(&msg.text, !reply || follows, ctx)
            || !keyword_ranges(&text, &ctx.prefs.keywords).is_empty()
    };
    let own = ctx.prefs.channels.get(&msg.channel).and_then(|c| c.desktop);
    let chosen = ctx.prefs.level(&msg.channel, kind);
    // Quiet for a conversation set to Nothing, though Slack still sends its mentions.
    let follows = follows && chosen != Level::Nothing;
    let level = match chosen {
        // Slack reads a conversation's own `nothing` as mentions; only the global one is silent.
        Level::Nothing if own.is_some() => Level::Mentions,
        l => l,
    };
    let wanted = match level {
        Level::Nothing => false,
        Level::Everything => kind != ConversationKind::Channel || !reply || follows || named(),
        Level::Mentions => kind == ConversationKind::Im || follows || named(),
    };
    if !wanted {
        return None;
    }
    // A VIP lifts the pause only, and only for what is addressed to you.
    let breaks_through = ctx.vip
        && ctx.prefs.global != Level::Nothing
        && (kind != ConversationKind::Channel || mentions_you(&msg.text, !reply || follows, ctx));
    if ctx.dnd && !breaks_through {
        return None;
    }
    let why = if kind != ConversationKind::Channel {
        NotifyKind::Direct
    } else if named() {
        NotifyKind::Mention
    } else {
        NotifyKind::Other
    };
    let mut sound = if ctx.prefs.sound() {
        ctx.local.sounds.of(why)
    } else {
        Sound::None
    };
    if quiet {
        match sound {
            // No notification carries the system's sound, so ours stands in.
            Sound::System => sound = Sound::Ping,
            Sound::None => return None,
            _ => {}
        }
    }
    let author = author(msg, ctx.names);
    let body = if ctx.local.show_text {
        let shown = line(msg, ctx.names, &HashSet::new());
        truncate(&format!("{author}: {shown}"))
    } else {
        let new = if root.is_some() {
            "New reply"
        } else {
            "New message"
        };
        match kind {
            // The title is the person.
            ConversationKind::Im => new.to_string(),
            _ => format!("{new} from {author}"),
        }
    };
    Some(Notification {
        title: title(ctx.conv, ctx.names),
        body,
        channel: msg.channel.clone(),
        ts: msg.ts.clone(),
        in_channel: !reply,
        thread_ts: root.map(str::to_string),
        team_id: ctx.team_id.to_string(),
        subtitle: None,
        kind: why,
        sound,
        reminder: None,
        quiet,
    })
}

/// Who wrote `msg`, as named to the user.
pub(crate) fn author(msg: &MessageRecord, names: &Names) -> String {
    msg.user
        .as_deref()
        .and_then(|u| names.user(u))
        .or_else(|| msg.author_name.clone())
        .unwrap_or_else(|| "Someone".into())
}

pub(crate) fn title(conv: &ConversationRecord, names: &Names) -> String {
    let name = conversation_name(conv, names);
    match conv.kind {
        ConversationKind::Channel => format!("#{name}"),
        _ => name,
    }
}

/// A standard emoji as its character; a custom one, which is an image, as `:name:`.
pub(crate) fn emoji_text(e: EmojiRef) -> String {
    e.unicode.unwrap_or_else(|| format!(":{}:", e.name))
}

/// `text` without mrkdwn: names for mentions, labels for links, one line.
pub(crate) fn plain(text: &str, names: &impl NameLookup) -> String {
    let out = plain_lines(text, names);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// [`plain`] with its line breaks and spaces kept.
pub(crate) fn plain_lines(text: &str, names: &impl NameLookup) -> String {
    let mut out = String::new();
    // A quote's edges are line breaks between what surrounds them.
    let mut edge = false;
    for s in parse_mrkdwn(text, names) {
        if matches!(s, Span::QuoteStart | Span::QuoteEnd) {
            edge = true;
            continue;
        }
        if std::mem::take(&mut edge) && !out.is_empty() {
            out.push('\n');
        }
        match s {
            Span::QuoteStart | Span::QuoteEnd => {}
            Span::Text { text, .. } | Span::CodeBlock(text) | Span::Link { text, .. } => {
                out.push_str(&text)
            }
            Span::UserMention { name, .. } => out.push_str(&format!("@{name}")),
            Span::ChannelMention { name, .. } => out.push_str(&format!("#{name}")),
            Span::Broadcast { name, .. } | Span::GroupMention { name, .. } => {
                out.push_str(&format!("@{name}"))
            }
            Span::Emoji(e) => out.push_str(&emoji_text(e)),
        }
    }
    out
}

pub(crate) fn truncate(s: &str) -> String {
    if s.chars().count() <= BODY_MAX {
        return s.to_string();
    }
    let head: String = s.chars().take(BODY_MAX - 1).collect();
    format!("{head}…")
}

#[cfg(test)]
mod tests;
