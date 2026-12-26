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
/// direct mention. Never your own, never the open conversation while the window has
/// focus, nor a reply in the thread open beside it, never a muted or temporarily muted
/// conversation. Do Not Disturb holds all but a
/// VIP's direct or group message or mention of you, and at the global Nothing those too.
pub(crate) fn should_notify(msg: &MessageRecord, ctx: &NotifyCtx) -> Option<Notification> {
    if ctx.muted || msg.user.as_deref() == Some(ctx.me) {
        return None;
    }
    if ctx.prefs.temp_muted(&msg.channel, ctx.now) {
        return None;
    }
    if ctx.focused && ctx.open == Some(msg.channel.as_str()) {
        return None;
    }
    let root = msg.thread_ts.as_deref().filter(|t| *t != msg.ts);
    if ctx.focused && root.is_some_and(|r| ctx.open_thread == Some((msg.channel.as_str(), r))) {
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
        sound: if ctx.prefs.sound() {
            ctx.local.sounds.of(why)
        } else {
            Sound::None
        },
        reminder: None,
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
mod tests {
    use super::*;
    use crate::custom_emoji::CustomEmoji;
    use crate::display::{Display, NameForm};
    use crate::model::Users;
    use slack_store::UserRecord;

    fn user(id: &str, name: &str) -> UserRecord {
        UserRecord {
            id: id.into(),
            name: name.into(),
            real_name: name.into(),
            display_name: name.into(),
            avatar_url: None,
            is_bot: false,
            deleted: false,
            ..Default::default()
        }
    }

    fn conv(id: &str, name: &str, kind: ConversationKind) -> ConversationRecord {
        ConversationRecord {
            id: id.into(),
            name: name.into(),
            kind,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: (kind == ConversationKind::Im).then(|| "U1".into()),
            mpim_members: Vec::new(),
            last_read: None,
        }
    }

    fn msg(channel: &str, user: &str, text: &str) -> MessageRecord {
        MessageRecord {
            root: None,
            channel: channel.into(),
            ts: "10.000100".into(),
            user: Some(user.into()),
            text: text.into(),
            edited: false,
            reply_count: 0,
            subtype: None,
            author_name: None,
            bot_id: None,
            app_id: None,
            bot: None,
            thread_ts: None,
            latest_reply: None,
            reply_users: Vec::new(),
            reactions: Vec::new(),
            files: Vec::new(),
            files_deleted: false,
            attachments: Vec::new(),
            blocks: Vec::new(),
            pinned_to: Vec::new(),
            rich_text: Vec::new(),
        }
    }

    /// Runs `should_notify` for `msg` in `conv`, you being U0.
    fn run(
        conv: &ConversationRecord,
        msg: &MessageRecord,
        focused: bool,
        open: Option<&str>,
    ) -> Option<Notification> {
        run_with(conv, msg, focused, open, &NotifyPrefs::default())
    }

    fn run_with(
        conv: &ConversationRecord,
        msg: &MessageRecord,
        focused: bool,
        open: Option<&str>,
        prefs: &NotifyPrefs,
    ) -> Option<Notification> {
        run_held(conv, msg, focused, open, prefs, (false, false))
    }

    /// As [`run_with`] with Do Not Disturb and whether the author is a VIP to break it.
    fn run_held(
        conv: &ConversationRecord,
        msg: &MessageRecord,
        focused: bool,
        open: Option<&str>,
        prefs: &NotifyPrefs,
        (dnd, vip): (bool, bool),
    ) -> Option<Notification> {
        let mut users = Users::default();
        users.insert("U1".into(), user("U1", "Ann"));
        users.insert("U2".into(), user("U2", "Bob"));
        let emoji = CustomEmoji::default();
        let convs = [conv.clone()];
        let names = Names::new(&users, &convs, &[], &emoji, None, Default::default());
        should_notify(
            msg,
            &NotifyCtx {
                me: "U0",
                team_id: "T1",
                focused,
                open,
                open_thread: None,
                local: &NotifyChoices::default(),
                conv,
                muted: false,
                names: &names,
                prefs,
                groups: &[],
                now: 0,
                dnd,
                vip,
                followed: None,
            },
        )
    }

    #[test]
    fn notify_dm_yes_own_no() {
        let dm = conv("D1", "", ConversationKind::Im);
        let n = run(&dm, &msg("D1", "U1", "hi"), true, None).unwrap();
        assert_eq!((n.title.as_str(), n.body.as_str()), ("Ann", "Ann: hi"));
        assert_eq!(n.sound, Sound::System, "the system's sound by default");
        assert_eq!((n.channel.as_str(), n.thread_ts), ("D1", None));
        assert!(run(&dm, &msg("D1", "U0", "mine"), true, None).is_none());
        let mut group = conv("G1", "x", ConversationKind::Mpim);
        group.mpim_members = vec!["U1".into(), "U2".into()];
        let n = run(&group, &msg("G1", "U2", "yo"), true, None).unwrap();
        assert_eq!(n.title, "Ann, Bob");
        // A thread reply carries its root.
        let mut r = msg("D1", "U1", "re");
        r.thread_ts = Some("5.000100".into());
        assert_eq!(
            run(&dm, &r, true, None).unwrap().thread_ts.as_deref(),
            Some("5.000100")
        );
    }

    #[test]
    fn a_notification_calls_people_by_the_picked_name() {
        let mut users = Users::default();
        let mut ann = user("U1", "ann");
        ann.real_name = "Ann Archer".into();
        users.insert("U1".into(), ann);
        let emoji = CustomEmoji::default();
        let convs = [conv("D1", "", ConversationKind::Im)];
        let full = Display {
            names: NameForm::Full,
            ..Display::default()
        };
        for (display, title) in [(Display::default(), "ann"), (full, "Ann Archer")] {
            let names = Names::new(&users, &convs, &[], &emoji, None, display);
            let n = should_notify(
                &msg("D1", "U1", "hi"),
                &NotifyCtx {
                    me: "U0",
                    team_id: "T1",
                    focused: false,
                    open: None,
                    open_thread: None,
                    local: &NotifyChoices::default(),
                    conv: &convs[0],
                    muted: false,
                    names: &names,
                    prefs: &NotifyPrefs::default(),
                    groups: &[],
                    now: 0,
                    dnd: false,
                    vip: false,
                    followed: None,
                },
            )
            .unwrap();
            assert_eq!((n.title.as_str(), n.body), (title, format!("{title}: hi")));
        }
    }

    #[test]
    fn notify_channel_mention_only() {
        let c = conv("C1", "general", ConversationKind::Channel);
        assert!(run(&c, &msg("C1", "U1", "plain"), true, None).is_none());
        assert!(run(&c, &msg("C1", "U1", "hey <@U2>"), true, None).is_none());
        for t in [
            "hey <@U0>",
            "<!channel> all",
            "<!here>",
            "<!everyone|everyone> x",
        ] {
            let n = run(&c, &msg("C1", "U1", t), true, None).unwrap();
            assert_eq!(n.title, "#general", "{t}");
        }
    }

    #[test]
    fn channel_nothing_level_notifies_mentions() {
        let c = conv("C1", "general", ConversationKind::Channel);
        let mut prefs = NotifyPrefs::default();
        prefs.channels.insert(
            "C1".into(),
            crate::notify_prefs::ChannelPrefs {
                desktop: Some(Level::Nothing),
                ..Default::default()
            },
        );
        assert!(run_with(&c, &msg("C1", "U1", "plain"), true, None, &prefs).is_none());
        assert!(run_with(&c, &msg("C1", "U1", "hey <@U0>"), true, None, &prefs).is_some());
        // The global Nothing stays silent.
        let mut global = NotifyPrefs::default();
        global.global = Level::Nothing;
        assert!(run_with(&c, &msg("C1", "U1", "hey <@U0>"), true, None, &global).is_none());
    }

    #[test]
    fn notification_subtitle_names_workspace_when_several() {
        let dm = conv("D1", "", ConversationKind::Im);
        let n = run(&dm, &msg("D1", "U1", "hi"), true, None).unwrap();
        assert_eq!(n.subtitle, None);
        assert_eq!(n.clone().named_for("Acme", 1).subtitle, None);
        assert_eq!(
            n.clone().named_for("Acme", 2).subtitle.as_deref(),
            Some("Acme")
        );
        assert_eq!(n.clone().named_for("", 2).subtitle, None);
        assert_eq!(n.shown_body(), n.body);
        assert_eq!(
            n.clone().named_for("Acme", 2).shown_body(),
            format!("Acme: {}", n.body)
        );
    }

    #[test]
    fn notify_open_focused_conversation_no() {
        let dm = conv("D1", "", ConversationKind::Im);
        let m = msg("D1", "U1", "hi");
        assert!(run(&dm, &m, true, Some("D1")).is_none());
        assert!(run(&dm, &m, false, Some("D1")).is_some());
        assert!(run(&dm, &m, true, Some("C1")).is_some());
    }

    #[test]
    fn a_vip_lifts_only_the_pause() {
        let dm = conv("D1", "", ConversationKind::Im);
        let mut group = conv("G1", "x", ConversationKind::Mpim);
        group.mpim_members = vec!["U1".into(), "U2".into()];
        let c = conv("C1", "general", ConversationKind::Channel);
        let mut prefs = NotifyPrefs::default();
        prefs.set_keywords(vec!["release".into()]);
        let held = |conv: &ConversationRecord, text: &str, vip, prefs: &NotifyPrefs| {
            let m = msg(&conv.id, "U1", text);
            run_held(conv, &m, false, None, prefs, (true, vip)).is_some()
        };
        for (conv, text) in [(&dm, "hi"), (&group, "hi"), (&c, "<@U0>"), (&c, "<!here>")] {
            assert!(held(conv, text, true, &prefs), "{text}");
            assert!(!held(conv, text, false, &prefs), "{text}");
        }
        // A keyword or the Everything level alone does not break through.
        assert!(!held(&c, "the release", true, &prefs));
        let mut all = NotifyPrefs::default();
        all.global = Level::Everything;
        assert!(!held(&c, "plain", true, &all));
        assert!(held(&c, "<@U0>", true, &all));
        let mut silent = NotifyPrefs::default();
        silent.global = Level::Nothing;
        assert!(!held(&dm, "hi", true, &silent));
        assert!(!held(&group, "hi", true, &silent));
    }

    /// What [`should_ask`] changes from a plain unfocused window.
    #[derive(Default)]
    struct Ask<'a> {
        local: NotifyChoices,
        prefs: NotifyPrefs,
        followed: Option<bool>,
        open_thread: Option<(&'a str, &'a str)>,
        focused: bool,
    }

    fn should_ask(conv: &ConversationRecord, msg: &MessageRecord, a: &Ask) -> Option<Notification> {
        let mut users = Users::default();
        users.insert("U1".into(), user("U1", "Ann"));
        let emoji = CustomEmoji::default();
        let convs = [conv.clone()];
        let names = Names::new(&users, &convs, &[], &emoji, None, Default::default());
        let ctx = NotifyCtx {
            me: "U0",
            team_id: "T1",
            focused: a.focused,
            open: None,
            open_thread: a.open_thread,
            local: &a.local,
            conv,
            muted: false,
            names: &names,
            prefs: &a.prefs,
            groups: &[],
            now: 0,
            dnd: false,
            vip: false,
            followed: a.followed,
        };
        should_notify(msg, &ctx)
    }

    fn reply(channel: &str, text: &str) -> MessageRecord {
        let mut r = msg(channel, "U1", text);
        r.thread_ts = Some("5.000100".into());
        r
    }

    #[test]
    fn a_follow_notifies_only_with_both_thread_switches_on() {
        let c = conv("C1", "general", ConversationKind::Channel);
        let dm = conv("D1", "", ConversationKind::Im);
        for (local, slack) in [(true, true), (true, false), (false, true), (false, false)] {
            let mut a = Ask {
                followed: Some(true),
                ..Ask::default()
            };
            a.local.thread_replies = local;
            a.prefs.followed_threads = slack;
            let plain = should_ask(&c, &reply("C1", "plain"), &a);
            assert_eq!(plain.is_some(), local && slack, "{local} {slack}");
            let named = should_ask(&c, &reply("C1", "<@U0>"), &a);
            assert!(named.is_some(), "named: {local} {slack}");
            assert!(should_ask(&dm, &reply("D1", "plain"), &a).is_some());
        }
    }

    #[test]
    fn hidden_text_says_only_who_wrote_and_where() {
        let c = conv("C1", "general", ConversationKind::Channel);
        let dm = conv("D1", "", ConversationKind::Im);
        let mut group = conv("G1", "x", ConversationKind::Mpim);
        group.mpim_members = vec!["U1".into()];
        let mut a = Ask {
            followed: Some(true),
            ..Ask::default()
        };
        a.local.show_text = false;
        let cases = [
            (&c, msg("C1", "U1", "<@U0> secret"), "New message from Ann"),
            (&c, reply("C1", "secret"), "New reply from Ann"),
            (&dm, msg("D1", "U1", "secret"), "New message"),
            (&dm, reply("D1", "secret"), "New reply"),
            (&group, msg("G1", "U1", "secret"), "New message from Ann"),
            (&group, reply("G1", "secret"), "New reply from Ann"),
        ];
        for (conv, m, body) in cases {
            let n = should_ask(conv, &m, &a).unwrap().named_for("Acme", 2);
            assert_eq!(n.body, body);
            assert_eq!(n.shown_body(), format!("Acme: {body}"));
            assert!(!format!("{n:?}").contains("secret"), "{n:?}");
        }
    }

    #[test]
    fn each_kind_takes_its_own_sound_and_mute_takes_all() {
        let c = conv("C1", "general", ConversationKind::Channel);
        let dm = conv("D1", "", ConversationKind::Im);
        let mut group = conv("G1", "x", ConversationKind::Mpim);
        group.mpim_members = vec!["U1".into()];
        let mut a = Ask {
            followed: Some(true),
            ..Ask::default()
        };
        a.local.sounds = crate::notify_sound::SoundChoices {
            direct: Sound::Ping,
            mention: Sound::Chime,
            other: Sound::Knock,
        };
        a.prefs.set_keywords(vec!["release".into()]);
        let direct = (NotifyKind::Direct, Sound::Ping);
        let mention = (NotifyKind::Mention, Sound::Chime);
        let other = (NotifyKind::Other, Sound::Knock);
        let cases = [
            (&dm, msg("D1", "U1", "hi"), direct),
            (&dm, msg("D1", "U1", "<@U0>"), direct),
            (&group, msg("G1", "U1", "<!here>"), direct),
            (&c, msg("C1", "U1", "<@U0>"), mention),
            (&c, msg("C1", "U1", "<!channel>"), mention),
            (&c, msg("C1", "U1", "the release"), mention),
            (&c, reply("C1", "plain"), other),
        ];
        let mut all = Vec::new();
        for (conv, m, want) in &cases {
            let n = should_ask(conv, m, &a).unwrap();
            assert_eq!((n.kind, n.sound), *want, "{}", m.text);
            all.push(n);
        }
        // Posted together: one sound, that of the direct message.
        all.reverse();
        assert_eq!(batch_sounds(&mut all.clone()), Some(Sound::Ping));
        assert_eq!(batch_sounds(&mut all[..1].to_vec()), Some(Sound::Knock));
        a.prefs.mute_sounds = true;
        for (conv, m, _) in &cases {
            let n = should_ask(conv, m, &a).unwrap();
            assert_eq!(n.sound, Sound::None);
            assert_eq!(batch_sounds(&mut [n]), None);
        }
    }

    #[test]
    fn a_reply_in_the_thread_on_screen_is_quiet() {
        let dm = conv("D1", "", ConversationKind::Im);
        let mut a = Ask {
            focused: true,
            open_thread: Some(("D1", "5.000100")),
            ..Ask::default()
        };
        assert!(should_ask(&dm, &reply("D1", "re"), &a).is_none());
        // Its conversation's other messages and other threads still notify.
        assert!(should_ask(&dm, &msg("D1", "U1", "hi"), &a).is_some());
        for other in [("D1", "6.000100"), ("D2", "5.000100")] {
            a.open_thread = Some(other);
            assert!(
                should_ask(&dm, &reply("D1", "re"), &a).is_some(),
                "{other:?}"
            );
        }
        a.open_thread = Some(("D1", "5.000100"));
        a.focused = false;
        assert!(should_ask(&dm, &reply("D1", "re"), &a).is_some());
    }

    #[test]
    fn notify_body_plain_text_truncated() {
        let dm = conv("D1", "", ConversationKind::Im);
        let m = msg(
            "D1",
            "U1",
            "*bold* _it_ `code` <@U2> in <https://x.io|the site> :wave:\nnext",
        );
        let n = run(&dm, &m, true, None).unwrap();
        assert_eq!(n.body, "Ann: bold it code @Bob in the site 👋 next");
        let long = msg("D1", "U1", &"word ".repeat(60));
        let n = run(&dm, &long, true, None).unwrap();
        assert_eq!(n.body.chars().count(), 150);
        assert!(n.body.ends_with('…'));
    }
}
