//! Conversions from demo store records to API types, and the history range slice.

use super::*;

pub(crate) fn api_message(m: MessageRecord) -> Message {
    Message {
        ts: m.ts,
        user: m.user,
        text: m.text,
        edited: m.edited,
        reply_count: m.reply_count,
        thread_ts: m.thread_ts,
        latest_reply: m.latest_reply,
        subtype: m.subtype,
        bot_id: m.bot_id,
        app_id: m.app_id,
        bot_team_id: m.bot.as_ref().and_then(|b| b.team_id.clone()),
        function_execution_id: m.bot.as_ref().and_then(|b| b.function_execution_id.clone()),
        icons: m
            .bot
            .map_or_else(Default::default, |b| slack_api::MessageIcons {
                emoji: b.emoji,
                image: b.image,
            }),
        username: m.author_name,
        reactions: m
            .reactions
            .into_iter()
            .map(|r| slack_api::Reaction {
                name: r.name,
                count: r.count,
                users: r.users,
            })
            .collect(),
        files: Some(m.files.into_iter().map(api_file).collect()),
        attachments: Some(super::links::api_attachments(m.attachments)),
        blocks: Some(super::links::api_blocks(m.blocks)),
        pinned_to: m.pinned_to,
        rich_text: crate::compose::rich_blocks(&m.rich_text),
        client_msg_id: None,
        is_ephemeral: false,
        subscribed: None,
        parent_user_id: None,
    }
}

pub(crate) fn api_file(f: FileRecord) -> slack_api::File {
    let thumb = |size: u32| f.thumbs.iter().find(|t| t.size == size).cloned();
    let (t360, t480, t720) = (thumb(360), thumb(480), thumb(720));
    let clip = f.clip;
    slack_api::File {
        subtype: clip.subtype,
        mp4: clip.mp4,
        mp4_low: clip.mp4_low,
        aac: clip.aac,
        duration_ms: clip.duration_ms,
        audio_wave_samples: Some(clip.wave.into_iter().map(u64::from).collect()),
        thumb_video: clip.thumb_video,
        thumb_video_w: clip.thumb_video_w,
        thumb_video_h: clip.thumb_video_h,
        thumb_360_w: t360.as_ref().and_then(|t| t.w),
        thumb_360_h: t360.as_ref().and_then(|t| t.h),
        thumb_360: t360.map(|t| t.url),
        thumb_480_w: t480.as_ref().and_then(|t| t.w),
        thumb_480_h: t480.as_ref().and_then(|t| t.h),
        thumb_480: t480.map(|t| t.url),
        thumb_720_w: t720.as_ref().and_then(|t| t.w),
        thumb_720_h: t720.as_ref().and_then(|t| t.h),
        thumb_720: t720.map(|t| t.url),
        id: f.id,
        name: f.name,
        title: f.title,
        mimetype: f.mimetype,
        filetype: f.filetype,
        size: f.size,
        url_private: f.url_private,
        url_private_download: f.url_private_download,
        original_w: f.original_w,
        original_h: f.original_h,
        permalink: f.permalink,
    }
}

pub(in crate::demo) fn api_user(u: UserRecord) -> slack_api::User {
    let some = |s: String| Some(s).filter(|s| !s.is_empty());
    slack_api::User {
        id: u.id,
        name: u.name,
        real_name: some(u.real_name),
        display_name: some(u.display_name),
        is_bot: u.is_bot,
        deleted: u.deleted,
        is_admin: false,
        is_owner: false,
        avatar_url: u.avatar_url,
        title: u.title,
        tz: u.tz,
        tz_offset: u.tz_offset,
        status_text: u.status_text,
        status_emoji: u.status_emoji,
        status_expiration: u.status_expiration,
        image_192: u.image_192,
    }
}

pub(in crate::demo) fn api_conv(c: ConversationRecord, self_id: &str) -> Conversation {
    let kind = match c.kind {
        ConversationKind::Channel => slack_api::ConversationKind::Channel,
        ConversationKind::Im => slack_api::ConversationKind::Im,
        ConversationKind::Mpim => slack_api::ConversationKind::Mpim,
    };
    let mut members = c.mpim_members;
    if kind == slack_api::ConversationKind::Mpim {
        members.push(self_id.into());
    }
    Conversation {
        id: c.id,
        name: c.name,
        kind,
        is_private: c.is_private,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        is_general: None,
        user: c.dm_peer,
        members,
        latest: c.latest_ts,
        last_read: c.last_read,
    }
}

/// The part of `all` (oldest first) a `conversations.history` range call returns, oldest
/// first, and whether more lie beyond it: the `limit` closest to `latest` when it is set, else
/// the `limit` closest to `oldest`, as Slack answers (confirmed live).
pub(in crate::demo) fn range_page(
    all: Vec<MessageRecord>,
    oldest: Option<&str>,
    latest: Option<&str>,
    inclusive: bool,
    limit: usize,
) -> (Vec<MessageRecord>, bool) {
    use crate::view::ts_num;
    let after = |m: &MessageRecord, b: &str| {
        let (m, b) = (ts_num(&m.ts), ts_num(b));
        m > b || (inclusive && m == b)
    };
    let before = |m: &MessageRecord, b: &str| {
        let (m, b) = (ts_num(&m.ts), ts_num(b));
        m < b || (inclusive && m == b)
    };
    let mut inside: Vec<MessageRecord> = all
        .into_iter()
        .filter(|m| oldest.is_none_or(|o| after(m, o)) && latest.is_none_or(|l| before(m, l)))
        .collect();
    let more = inside.len() > limit;
    if latest.is_some() || oldest.is_none() {
        inside.drain(..inside.len().saturating_sub(limit));
    } else {
        inside.truncate(limit);
    }
    (inside, more)
}
