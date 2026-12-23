//! Rows ready to draw.

use crate::clip::ClipRow;
use crate::compose::{edit_doc, edit_text};
use crate::interact::uses::Controls;
use crate::media::MediaKey;
use crate::mrkdwn::{EmojiRef, NameLookup, Span, emoji_ref_with};
use crate::reactors::reactors;
use crate::rows::content::{AttachmentRow, BlockRow, attachment_rows, block_rows, body_spans};
use crate::viewer::FullImage;
use chrono::{DateTime, Datelike, TimeZone};
use slack_api::Presence;
use slack_store::{ConversationKind, ConversationRecord, FileRecord, MessageRecord};
use std::borrow::Borrow;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelKind {
    Channel,
    PrivateChannel,
    Im,
    Mpim,
}

impl ChannelKind {
    /// A channel, public or private: not a direct message.
    pub fn is_channel(self) -> bool {
        matches!(self, Self::Channel | Self::PrivateChannel)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChannelRow {
    pub id: String,
    pub name: String,
    pub kind: ChannelKind,
    /// Drawn as unread (bold). Never for a muted conversation: only its mentions show.
    pub unread: bool,
    pub mentions: u32,
    /// A direct message's person.
    pub avatar: Option<MediaKey>,
    /// The conversation's composer holds a draft (thread drafts do not count).
    pub has_draft: bool,
    /// A group DM's people, you included; 0 for any other row.
    pub member_count: u32,
    /// Muted: drawn dimmed, never bold; its mentions still count.
    pub muted: bool,
    /// A direct message's person is active or away; `None` when unknown or not a DM.
    pub presence: Option<Presence>,
    /// Its section is collapsed and the row is not unread, mentioned or open (D6): not drawn,
    /// but kept for Cmd+K, the rail badge and the collapse animation.
    pub collapsed_hidden: bool,
    /// In the Starred section.
    pub starred: bool,
    /// A direct message's person has a status with an emoji that has not ended (D10, D11).
    pub status: Option<EmojiRef>,
    /// What a screen reader says for the row (filled when the sidebar rows are built).
    pub a11y_label: String,
    /// The workspace's #general ([`is_general`]).
    pub general: bool,
    /// A direct message's person by their real name; empty when unknown or not a DM.
    pub real_name: String,
    /// A group DM's last message day, short ("17 Apr"); empty for the rest or without one.
    pub last_message: String,
}

/// Whether channel `id` named `name` is #general: the channel Slack's `is_general` flag marks
/// (`flagged`), or by name when no channel carried the flag.
pub(crate) fn is_general(flagged: Option<&str>, id: &str, name: &str) -> bool {
    flagged.map_or(name == "general", |g| g == id)
}

impl ChannelRow {
    /// The text on a direct message's avatar tile when it has no picture: a group DM counts its
    /// people (you included), a person shows their initial.
    pub fn tile_label(&self) -> String {
        match self.kind {
            ChannelKind::Mpim => self.member_count.to_string(),
            _ => initial(&self.name),
        }
    }

    /// The built-in section the conversation belongs in when it is in none of the user's own.
    pub fn default_section(&self) -> crate::view_sidebar::SectionKind {
        use crate::view_sidebar::SectionKind;
        match self.kind {
            ChannelKind::Channel | ChannelKind::PrivateChannel => SectionKind::Channels,
            ChannelKind::Im | ChannelKind::Mpim => SectionKind::DirectMessages,
        }
    }

    /// Leave channel is offered: a channel (not a DM) other than #general, which Slack refuses.
    pub fn can_leave(&self) -> bool {
        self.kind.is_channel() && !self.general
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SidebarSection {
    pub title: String,
    pub rows: Vec<ChannelRow>,
    /// Slack's `channel_section_id`; `channels` and `direct_messages` in fallback mode.
    pub id: String,
    pub kind: crate::view_sidebar::SectionKind,
    pub collapsed: bool,
    /// Custom sections only.
    pub can_rename: bool,
    pub can_delete: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageRow {
    pub ts: String,
    pub author: String,
    pub time_label: String,
    /// "Nov 14th, 2023": the forward modal's "Posted in #channel | date" line.
    pub date_label: String,
    /// The local day this message opens: the first of its day in the list, else `None`.
    pub day: Option<chrono::NaiveDate>,
    pub show_header: bool,
    pub spans: Vec<Span>,
    pub edited: bool,
    pub reply_count: u32,
    pub reactions: Vec<ReactionRow>,
    /// The author's profile image.
    pub avatar: Option<MediaKey>,
    /// The emoji a bot message has for an avatar, drawn in place of `avatar`.
    pub avatar_emoji: Option<EmojiRef>,
    /// Sent by an app or bot: the "APP" badge.
    pub app: bool,
    pub files: Vec<FileRow>,
    /// Written by the signed-in user.
    pub is_own: bool,
    /// Your own message only: what the edit field starts with ([`crate::edit_text`] of the raw text).
    pub edit_text: Option<String>,
    /// Your own message only: what the rich edit starts with ([`crate::edit_doc`]: its
    /// `rich_text` blocks, else its text).
    pub edit_doc: Option<crate::Doc>,
    /// A thread reply also sent to the channel.
    pub broadcast: bool,
    /// The ts of the thread's root when the message starts a thread or is in one (for a
    /// broadcast, its parent's); `None` otherwise.
    pub thread_ts: Option<String>,
    /// The "New" divider sits above this row.
    pub new_divider: bool,
    pub send_state: SendState,
    /// Set on a pending or failed row: the id for [`crate::Command::RetrySend`] and
    /// [`crate::Command::DiscardFailed`].
    pub local_id: Option<u64>,
    /// Saved for later and not completed (D7): the toolbar shows Saved.
    pub saved: bool,
    /// Saved with a reminder set (D7): the menus offer Remove reminder.
    pub reminder: bool,
    /// Link previews, bot attachments and forwarded cards, in order.
    pub attachments: Vec<AttachmentRow>,
    /// Block Kit content (bot messages). `spans` is empty when a block has text; controls,
    /// dividers and untitled images leave the message's text in place.
    pub blocks: Vec<BlockRow>,
    /// Who pinned the message, as the "Pinned by" line says it (filled by pins).
    pub pinned_by: Option<String>,
    /// The author's status emoji while the status has not ended (D10, D11).
    pub author_status: Option<EmojiRef>,
    /// The author's user id (for their profile); `None` for a bot or a system message.
    pub author_id: Option<String>,
    /// Your keywords in the text, highlighted: (index into `spans`, byte range of that text
    /// span), in order. Only plain text spans carry them.
    pub keyword_hits: Vec<(usize, std::ops::Range<usize>)>,
    /// What a screen reader says for the row: author, time, text, reactions, replies.
    pub a11y_label: String,
}

impl MessageRow {
    /// The ts of the thread this message opens: its parent's for a reply (also a broadcast),
    /// its own otherwise.
    pub fn thread_root(&self) -> &str {
        self.thread_ts.as_deref().unwrap_or(&self.ts)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReactionRow {
    pub emoji: EmojiRef,
    pub count: u32,
    /// The signed-in user reacted with it.
    pub mine: bool,
    /// Who reacted, for the tooltip: "Ana, Ben, and you".
    pub who: String,
    /// `who` lacks names that [`crate::Command::NameReactors`] can load.
    pub unnamed: bool,
}

/// A file attached to a message: an image preview, or a card with name, size and type.
#[derive(Debug, Clone, PartialEq)]
pub struct FileRow {
    pub id: String,
    pub name: String,
    /// "1.2 MB"; empty when the size is not known.
    pub size_label: String,
    /// "PDF", "PNG", "Zip".
    pub kind_label: String,
    /// The card's second line: "1.2 MB \u{b7} PDF", or whichever of the two is known.
    pub info: String,
    /// Set for an image that can be shown inline.
    pub preview: Option<ImagePreview>,
    /// The image the viewer shows: the largest thumbnail Slack gave, else a small original.
    pub full: Option<FullImage>,
    /// The file's page in the workspace (Copy link to file).
    pub permalink: Option<String>,
    /// Set for video and audio, which play in place.
    pub clip: Option<ClipRow>,
}

/// An inline image: what to load and the box it is drawn in, in logical px at 100% zoom.
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePreview {
    pub key: MediaKey,
    pub display_w: u32,
    pub display_h: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SendState {
    #[default]
    Sent,
    Pending,
    Failed,
}

/// The open thread: its parent first, then the replies, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct ThreadView {
    pub channel: String,
    pub root_ts: String,
    /// The conversation as the header names it after "Thread": "#name" or the person's name.
    pub title: String,
    /// Shared with earlier views while unchanged.
    pub rows: Vec<Arc<MessageRow>>,
    /// The label of the composer's "Also send" checkbox, then `broadcast_target` in bold.
    pub broadcast_label: String,
    /// The channel the reply also goes to ("#name"), drawn bold; `None` in a DM or group DM.
    pub broadcast_target: Option<String>,
    /// The newest reply (or parent) of the signed-in user.
    pub last_own_ts: Option<String>,
}

/// The conversation's title: "#name" for channels, the sidebar name otherwise.
pub(crate) fn title(row: &ChannelRow) -> String {
    match row.kind {
        ChannelKind::Channel | ChannelKind::PrivateChannel => format!("#{}", row.name),
        ChannelKind::Im | ChannelKind::Mpim => row.name.clone(),
    }
}

/// Slack's label for the thread reply checkbox that also posts to the conversation, and the
/// channel name it bolds.
pub(crate) fn broadcast_label(row: &ChannelRow) -> (String, Option<String>) {
    match row.kind {
        ChannelKind::Channel | ChannelKind::PrivateChannel => {
            ("Also send to ".into(), Some(format!("#{}", row.name)))
        }
        ChannelKind::Im => ("Also send as direct message".into(), None),
        ChannelKind::Mpim => ("Also send to the group".into(), None),
    }
}

/// Who reads the rows, and their read cursor for the "New" divider.
#[derive(Debug, Clone, Copy, Default)]
pub struct RowContext<'a> {
    pub self_id: Option<&'a str>,
    /// The cursor as it was when the conversation opened. `None`: no divider.
    pub read_cursor: Option<&'a str>,
    /// Saved messages (not completed), by channel then ts; `None`: none shows saved.
    pub saved: Option<&'a crate::saved::OpenSet>,
    /// `None`: the controls of app messages cannot be used here.
    pub uses: Option<&'a crate::interact::Uses>,
}

/// Mention badge text: the count, "99+" above 99.
pub fn badge_text(mentions: u32) -> String {
    if mentions > 99 {
        "99+".into()
    } else {
        mentions.to_string()
    }
}

/// "1 reply" or "N replies".
pub fn reply_label(count: u32) -> String {
    if count == 1 {
        "1 reply".into()
    } else {
        format!("{count} replies")
    }
}

/// The avatar placeholder letter: the first letter or digit of `name`, upper case ("?" if none).
pub fn initial(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".into(), |c| c.to_uppercase().collect())
}

const GROUP_SECS: i64 = 5 * 60;

fn ts_secs(ts: &str) -> i64 {
    ts.split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Numeric order of a Slack ts: seconds, then microseconds ("1.5" is "1.500000").
pub(crate) fn ts_num(ts: &str) -> (i64, u32) {
    let (secs, frac) = ts.split_once('.').unwrap_or((ts, ""));
    let mut micros = 0u32;
    for i in 0..6 {
        let d = frac.as_bytes().get(i).map_or(0, |b| b.wrapping_sub(b'0'));
        micros = micros * 10 + u32::from(d.min(9));
    }
    (secs.parse().unwrap_or(0), micros)
}

/// The sent message before and after `ts` in `rows`, for moving keyboard focus between
/// messages. Rows not sent yet or failed are skipped (day lines and the "New" divider are fields
/// of a row, not rows). `(None, None)` when `ts` is not a sent row.
pub fn message_neighbours<'a, R: Borrow<MessageRow>>(
    rows: &'a [R],
    ts: &str,
) -> (Option<&'a str>, Option<&'a str>) {
    let sent = |r: &&'a R| (**r).borrow().send_state == SendState::Sent;
    let Some(at) = rows
        .iter()
        .position(|r| r.borrow().ts == ts && r.borrow().send_state == SendState::Sent)
    else {
        return (None, None);
    };
    let ts_of = |r: &'a R| r.borrow().ts.as_str();
    let prev = rows[..at].iter().rev().find(sent).map(ts_of);
    let next = rows[at + 1..].iter().find(sent).map(ts_of);
    (prev, next)
}

/// The newest sent message of `rows`.
pub fn newest_message<R: Borrow<MessageRow>>(rows: &[R]) -> Option<&str> {
    rows.iter()
        .rev()
        .map(|r| r.borrow())
        .find(|r| r.send_state == SendState::Sent)
        .map(|r| r.ts.as_str())
}

/// Rows for messages in chronological order.
pub fn message_rows(
    msgs: &[MessageRecord],
    names: &impl NameLookup,
    tz: chrono_tz::Tz,
    ctx: RowContext,
) -> Vec<MessageRow> {
    rows_with_local(msgs, &[], names, tz, ctx)
}

/// Rows for `msgs` (chronological), then for `local`: messages not sent yet, each with its
/// local id and state. Local rows never carry the "New" divider.
pub(crate) fn rows_with_local(
    msgs: &[MessageRecord],
    local: &[(&MessageRecord, u64, SendState)],
    names: &impl NameLookup,
    tz: chrono_tz::Tz,
    ctx: RowContext,
) -> Vec<MessageRow> {
    let mut rows = Vec::with_capacity(msgs.len() + local.len());
    let mut prev: Option<&MessageRecord> = None;
    // The first message after the cursor that is not your own; none once found.
    let mut divider_after = ctx.read_cursor.map(ts_num);
    let all = msgs
        .iter()
        .map(|m| (m, None))
        .chain(local.iter().map(|&(m, id, state)| (m, Some((id, state)))));
    for (m, pending) in all {
        let new_divider = pending.is_none()
            && !is_own(m, ctx)
            && divider_after.is_some_and(|cursor| ts_num(&m.ts) > cursor);
        if new_divider {
            divider_after = None;
        }
        rows.push(build_row(m, prev, names, tz, ctx, new_divider, pending));
        prev = Some(m);
    }
    rows
}

fn is_own(m: &MessageRecord, ctx: RowContext) -> bool {
    ctx.self_id.is_some() && m.user.as_deref() == ctx.self_id
}

/// The index of the message the "New" divider sits above: the first after the cursor that is
/// not your own. `msgs` is in ts order, as [`rows_with_local`] walks it.
pub(crate) fn divider_index(msgs: &[MessageRecord], ctx: RowContext) -> Option<usize> {
    let cursor = ts_num(ctx.read_cursor?);
    let from = msgs.partition_point(|m| ts_num(&m.ts) <= cursor);
    msgs[from..]
        .iter()
        .position(|m| !is_own(m, ctx))
        .map(|i| from + i)
}

/// The clock label of a ts, as on message rows.
pub(crate) fn clock_label(ts: &str, tz: chrono_tz::Tz) -> String {
    local_time(ts, tz).format("%H:%M").to_string()
}

/// The local time of a ts.
fn local_time(ts: &str, tz: chrono_tz::Tz) -> DateTime<chrono_tz::Tz> {
    tz.timestamp_opt(ts_secs(ts), 0)
        .single()
        .unwrap_or_else(|| tz.timestamp_opt(0, 0).unwrap())
}

/// The row of `m`, which follows `prev`. `pending`: its local id and state when not sent yet.
pub(crate) fn build_row(
    m: &MessageRecord,
    prev: Option<&MessageRecord>,
    names: &impl NameLookup,
    tz: chrono_tz::Tz,
    ctx: RowContext,
    new_divider: bool,
    pending: Option<(u64, SendState)>,
) -> MessageRow {
    let secs = ts_secs(&m.ts);
    let local = local_time(&m.ts, tz);
    let date = local.date_naive();
    let new_day = prev.is_none_or(|p| local_time(&p.ts, tz).date_naive() != date);
    let same_author = prev.is_some_and(|p| {
        m.user.is_some() && p.user == m.user && secs - ts_secs(&p.ts) <= GROUP_SECS
    });
    let author = match &m.user {
        Some(id) => names.user(id).unwrap_or_else(|| id.clone()),
        None => m
            .author_name
            .clone()
            .unwrap_or_else(|| "unknown".to_string()),
    };
    // A person's message sent through an app names the app too: it stays the person's.
    let bot = m
        .bot
        .as_ref()
        .filter(|_| m.user.as_deref().is_none_or(|u| names.is_bot(u)));
    let saved_entry = ctx
        .saved
        .and_then(|s| s.get(&m.channel))
        .and_then(|t| t.get(&m.ts))
        .copied();
    let own = is_own(m, ctx);
    let controls = Controls::new(m, ctx.uses, tz);
    let attachments = attachment_rows(m, own, names, tz, &controls);
    let blocks = block_rows(&m.blocks, names, &controls, None);
    let spans = body_spans(m, &blocks, &attachments, names);
    let reactions: Vec<ReactionRow> = m
        .reactions
        .iter()
        .map(|r| {
            let (who, unnamed) = reactors(r, ctx.self_id, names);
            ReactionRow {
                emoji: emoji_ref_with(&r.name, |base| names.custom_emoji(base)),
                count: r.count,
                mine: ctx
                    .self_id
                    .is_some_and(|me| r.users.iter().any(|u| u == me)),
                who,
                unnamed,
            }
        })
        .collect();
    let time_label = clock_label(&m.ts, tz);
    let flags = crate::a11y::MessageFlags {
        edited: m.edited,
        files: m.files.len(),
        saved: saved_entry.is_some(),
        failed: pending.is_some_and(|l| l.1 == SendState::Failed),
    };
    let a11y_label = crate::a11y::message_label(
        &author,
        &time_label,
        &spans,
        &reactions,
        m.reply_count,
        &flags,
    );
    MessageRow {
        a11y_label,
        ts: m.ts.clone(),
        author,
        time_label,
        date_label: crate::search_state::day_label(&local, Some(chrono::Utc::now().year())),
        day: new_day.then_some(date),
        show_header: new_day || !same_author,
        spans,
        edited: m.edited,
        reply_count: m.reply_count,
        reactions,
        avatar: bot
            .and_then(|b| b.image.as_deref())
            .and_then(crate::rows::content::media_key)
            .or_else(|| {
                let user = m.user.as_deref()?;
                names.avatar(user).map(MediaKey)
            }),
        avatar_emoji: bot
            .and_then(|b| b.emoji.as_deref())
            .map(|e| emoji_ref_with(e.trim_matches(':'), |base| names.custom_emoji(base)))
            .filter(|e| e.unicode.is_some() || e.custom.is_some()),
        app: bot.is_some(),
        files: m.files.iter().map(file_row).collect(),
        is_own: is_own(m, ctx),
        edit_text: own.then(|| edit_text(&m.text)),
        // Block Kit blocks beside the text (not `rich_text`) have no place in the editor, and a
        // save would drop them: such a message is not edited.
        edit_doc: (own && m.blocks.is_empty()).then(|| edit_doc(&m.rich_text, &m.text)),
        broadcast: m.subtype.as_deref() == Some("thread_broadcast"),
        thread_ts: m.thread_ts.clone(),
        new_divider,
        send_state: pending.map_or(SendState::Sent, |l| l.1),
        local_id: pending.map(|l| l.0),
        saved: saved_entry.is_some(),
        reminder: saved_entry == Some(true),
        attachments,
        blocks,
        pinned_by: crate::pins::label(m, names),
        author_status: m.user.as_deref().and_then(|u| names.status(u)),
        author_id: m.user.clone(),
        keyword_hits: Vec::new(),
    }
}

pub(crate) fn ts_key(ts: &Option<String>) -> (i64, i64) {
    let Some(ts) = ts else { return (-1, 0) };
    let (a, b) = ts.split_once('.').unwrap_or((ts, "0"));
    (a.parse().unwrap_or(0), b.parse().unwrap_or(0))
}

/// How a conversation is named: the channel's name, the person's name, or the group's people.
/// The one naming the sidebar, the jump list and notifications share.
pub(crate) fn conversation_name(c: &ConversationRecord, names: &impl NameLookup) -> String {
    let user = |id: &String| names.user(id).unwrap_or_else(|| id.clone());
    match c.kind {
        ConversationKind::Channel => c.name.clone(),
        ConversationKind::Im => c.dm_peer.as_ref().map_or_else(|| c.name.clone(), user),
        ConversationKind::Mpim if c.mpim_members.is_empty() => c.name.clone(),
        ConversationKind::Mpim => c
            .mpim_members
            .iter()
            .map(user)
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// The largest image preview box side in the app's design units (ruling 4: 360 px at 100%
/// zoom, which is 288 design units: the app scales them by 1.25).
pub(crate) const PREVIEW_MAX: u32 = 288;

pub(crate) fn file_row(f: &FileRecord) -> FileRow {
    let name = [&f.title, &f.name]
        .into_iter()
        .flatten()
        .find(|s| !s.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| "Untitled".into());
    let size_label = f.size.map(size_label).unwrap_or_default();
    let kind_label = kind_label(f.filetype.as_deref(), f.mimetype.as_deref());
    let clip = crate::clip::clip_row(f);
    FileRow {
        id: f.id.clone(),
        name,
        info: match (size_label.is_empty(), kind_label.is_empty()) {
            (false, false) => format!("{size_label} \u{b7} {kind_label}"),
            (false, true) => size_label.clone(),
            _ => kind_label.into(),
        },
        size_label,
        kind_label: kind_label.into(),
        preview: preview(f).filter(|_| clip.is_none()),
        full: crate::viewer::full(f).filter(|_| clip.is_none()),
        permalink: f.permalink.clone(),
        clip,
    }
}

/// Mimetypes shown inline from the original when Slack gave no thumbnail.
pub(crate) const INLINE: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// The preview of an image file: the image fit in a [`PREVIEW_MAX`] square, never upscaled,
/// drawn from the smallest thumbnail that covers that box at 2x, else the largest one, else a
/// small original (`viewer::small_original`: a big one is a file card).
fn preview(f: &FileRecord) -> Option<ImagePreview> {
    let mime = f.mimetype.as_deref()?;
    if !mime.starts_with("image/") {
        return None;
    }
    let largest = f.thumbs.iter().max_by_key(|t| t.size);
    let (w, h) = match (f.original_w, f.original_h) {
        (Some(w), Some(h)) => (w, h),
        _ => largest.and_then(|t| t.w.zip(t.h))?,
    };
    if w == 0 || h == 0 {
        return None;
    }
    let scale = (PREVIEW_MAX as f64 / w.max(h) as f64).min(1.0);
    let display_w = ((w as f64 * scale).round() as u32).max(1);
    let display_h = ((h as f64 * scale).round() as u32).max(1);
    let covers = |t: &&slack_store::ThumbRecord| {
        t.w.is_some_and(|tw| tw >= 2 * display_w) && t.h.is_some_and(|th| th >= 2 * display_h)
    };
    let url = f
        .thumbs
        .iter()
        .filter(covers)
        .min_by_key(|t| t.size)
        .or(largest)
        .map(|t| t.url.clone())
        .or_else(|| crate::viewer::small_original(f).map(|(url, _)| url))?;
    Some(ImagePreview {
        key: MediaKey(url),
        display_w,
        display_h,
    })
}

/// A file size as Slack shows it: "340 KB", "1.2 MB" (1024-based, one decimal below 10).
pub fn size_label(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if unit > 0 && v < 10.0 {
        let tenths = (v * 10.0).round() / 10.0;
        if tenths < 10.0 {
            let text = format!("{tenths:.1}");
            let text = text.strip_suffix(".0").unwrap_or(&text);
            return format!("{text} {}", UNITS[unit]);
        }
    }
    let mut n = v.round();
    if n >= 1024.0 && unit < UNITS.len() - 1 {
        n = 1.0;
        unit += 1;
    }
    format!("{} {}", n as u64, UNITS[unit])
}

/// A short file type label from Slack's `filetype`, else the mimetype's family.
pub(crate) fn kind_label(filetype: Option<&str>, mimetype: Option<&str>) -> &'static str {
    let known = match filetype.unwrap_or("") {
        "pdf" => "PDF",
        "png" => "PNG",
        "jpg" | "jpeg" => "JPEG",
        "gif" => "GIF",
        "webp" => "WebP",
        "heic" => "HEIC",
        "svg" => "SVG",
        "zip" => "Zip",
        "gzip" | "tgz" => "GZip",
        "doc" | "docx" => "Word Document",
        "xls" | "xlsx" => "Excel Spreadsheet",
        "ppt" | "pptx" => "PowerPoint Presentation",
        "key" => "Keynote",
        "pages" => "Pages",
        "numbers" => "Numbers",
        "mp4" => "MP4",
        "mov" => "QuickTime",
        "mp3" => "MP3",
        "csv" => "CSV",
        "json" => "JSON",
        "html" => "HTML",
        "markdown" | "md" => "Markdown",
        "text" | "txt" => "Plain Text",
        _ => "",
    };
    if !known.is_empty() {
        return known;
    }
    match mimetype.and_then(|m| m.split('/').next()) {
        Some("image") => "Image",
        Some("video") => "Video",
        Some("audio") => "Audio",
        Some("text") => "Text",
        _ => "File",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_text_caps_at_99() {
        assert_eq!(badge_text(3), "3");
        assert_eq!(badge_text(99), "99");
        assert_eq!(badge_text(100), "99+");
    }

    #[test]
    fn reply_label_pluralises() {
        assert_eq!(reply_label(1), "1 reply");
        assert_eq!(reply_label(4), "4 replies");
    }

    #[test]
    fn group_dm_tile_label() {
        let mut r = ChannelRow {
            id: "G1".into(),
            name: "ada, bo".into(),
            kind: ChannelKind::Mpim,
            unread: false,
            mentions: 0,
            avatar: None,
            has_draft: false,
            member_count: 3,
            muted: false,
            presence: None,
            collapsed_hidden: false,
            starred: false,
            a11y_label: String::new(),
            status: None,
            general: false,
            real_name: String::new(),
            last_message: String::new(),
        };
        assert_eq!(r.tile_label(), "3");
        r.kind = ChannelKind::Im;
        assert_eq!(r.tile_label(), "A");
    }

    #[test]
    fn can_leave_channels_but_not_general_or_dms() {
        let mut r = ChannelRow {
            id: "C1".into(),
            name: "random".into(),
            kind: ChannelKind::Channel,
            unread: false,
            mentions: 0,
            avatar: None,
            has_draft: false,
            member_count: 0,
            muted: false,
            presence: None,
            collapsed_hidden: false,
            starred: false,
            a11y_label: String::new(),
            status: None,
            general: false,
            real_name: String::new(),
            last_message: String::new(),
        };
        assert!(r.can_leave());
        r.kind = ChannelKind::PrivateChannel;
        assert!(r.can_leave());
        r.kind = ChannelKind::Im;
        assert!(!r.can_leave());
        r.kind = ChannelKind::Channel;
        r.general = true;
        assert!(!r.can_leave());
    }

    #[test]
    fn default_section_follows_kind() {
        use crate::view_sidebar::SectionKind;
        let mut r = ChannelRow {
            id: "C1".into(),
            name: "random".into(),
            kind: ChannelKind::PrivateChannel,
            unread: false,
            mentions: 0,
            avatar: None,
            has_draft: false,
            member_count: 0,
            muted: false,
            presence: None,
            collapsed_hidden: false,
            starred: false,
            a11y_label: String::new(),
            status: None,
            general: false,
            real_name: String::new(),
            last_message: String::new(),
        };
        assert_eq!(r.default_section(), SectionKind::Channels);
        r.kind = ChannelKind::Mpim;
        assert_eq!(r.default_section(), SectionKind::DirectMessages);
    }

    #[test]
    fn initial_is_first_letter_upper() {
        assert_eq!(initial("ada"), "A");
        assert_eq!(initial("  \u{e9}mile"), "\u{c9}");
        assert_eq!(initial("@@"), "?");
        assert_eq!(initial(""), "?");
    }
}
