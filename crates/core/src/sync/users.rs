//! Records from Slack replies, user fetches and the sidebar merge.

use super::USER_FETCHES;
use super::content_records::{attachment_records, block_records};
use crate::interact::{initial_users, message_controls};
use crate::model::Model;
use crate::said::{placed, text_of};
use crate::source::SlackSource;
use crate::view::ts_num;
use slack_api::{ConversationCounts, Counts, User, UserBoot};
use slack_store::{
    BotRecord, ClipRecord, ConversationKind, ConversationRecord, FileRecord, MessageRecord,
    ReactionRecord, RootRecord, ThumbRecord, UserRecord,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use tokio::task::JoinSet;

/// Records of a fetched page, oldest first.
pub(crate) fn records(channel: &str, msgs: Vec<slack_api::Message>) -> Vec<MessageRecord> {
    let mut recs: Vec<MessageRecord> = msgs
        .into_iter()
        .map(|mut m| {
            let blocks = placed(block_records(m.blocks.take()));
            (m.bot_id.is_some(), blocks, m)
        })
        .map(|(app, blocks, m)| MessageRecord {
            channel: channel.to_string(),
            ts: m.ts,
            user: m.user,
            text: text_of(m.text, &m.rich_text, &blocks, app),
            edited: m.edited,
            reply_count: m.reply_count,
            subtype: m.subtype,
            bot: m.bot_id.is_some().then_some(BotRecord {
                emoji: m.icons.emoji,
                image: m.icons.image.map(super::content_records::drop_token),
                team_id: m.bot_team_id,
                function_execution_id: m.function_execution_id,
            }),
            author_name: m.username.or(m.sender),
            bot_id: m.bot_id,
            app_id: m.app_id,
            thread_ts: m.thread_ts,
            latest_reply: m.latest_reply,
            reply_users: m.reply_users,
            reactions: m
                .reactions
                .into_iter()
                .map(|r| ReactionRecord {
                    name: r.name,
                    count: r.count,
                    users: r.users,
                })
                .collect(),
            files: m.files.into_iter().flatten().map(file_record).collect(),
            files_deleted: m.files_deleted,
            attachments: attachment_records(m.attachments),
            blocks,
            pinned_to: m.pinned_to,
            rich_text: crate::compose::rich_values(&m.rich_text),
            root: m.root.map(|r| RootRecord {
                text: text_of(r.text, &r.rich_text, &block_records(Some(r.blocks)), false),
                files: r.files,
            }),
        })
        .collect();
    recs.sort_by_key(|m| ts_num(&m.ts));
    recs
}

/// `users.info` for each id, at most [`USER_FETCHES`] in flight. A user that
/// cannot be fetched is skipped (shown by id); invalid auth stops everything.
pub(crate) async fn fetch_users<S: SlackSource + 'static>(
    src: &Arc<S>,
    ids: Vec<String>,
) -> slack_api::Result<Vec<UserRecord>> {
    let mut ids = ids.into_iter();
    let mut set = JoinSet::new();
    let mut out = Vec::new();
    loop {
        while set.len() < USER_FETCHES {
            let Some(id) = ids.next() else { break };
            let src = src.clone();
            set.spawn(async move { src.user_info(&id).await });
        }
        let Some(done) = set.join_next().await else {
            return Ok(out);
        };
        match done.expect("users.info task panicked") {
            Ok(u) => out.push(user_record(u)),
            Err(slack_api::Error::InvalidAuth) => return Err(slack_api::Error::InvalidAuth),
            Err(_) => {}
        }
    }
}

pub(crate) fn user_record(u: User) -> UserRecord {
    UserRecord {
        id: u.id,
        name: u.name,
        real_name: u.real_name.unwrap_or_default(),
        display_name: u.display_name.unwrap_or_default(),
        avatar_url: u.avatar_url.map(drop_token),
        is_bot: u.is_bot,
        deleted: u.deleted,
        title: u.title,
        tz: u.tz,
        tz_offset: u.tz_offset,
        status_text: u.status_text,
        status_emoji: u.status_emoji,
        status_expiration: u.status_expiration,
        image_192: u.image_192.map(drop_token),
    }
}

/// Whether `u` has any picture URL.
pub(crate) fn has_picture(u: &UserRecord) -> bool {
    u.avatar_url.is_some() || u.image_192.is_some()
}

/// A reply without picture fields (a members list, a search hit) keeps the `known` pictures.
/// The old `image_192` stays only while the photo is the same: a new `avatar_url` with no
/// `image_192` beside it would pair a new small picture with an old large one.
pub(crate) fn keep_pictures(known: Option<&UserRecord>, new: &mut UserRecord) {
    let Some(known) = known else { return };
    let same_photo = new.avatar_url.is_none() || new.avatar_url == known.avatar_url;
    if new.avatar_url.is_none() {
        new.avatar_url.clone_from(&known.avatar_url);
    }
    if new.image_192.is_none() && same_photo {
        new.image_192.clone_from(&known.image_192);
    }
}

/// A media URL without Slack's `t` file token query parameter: fetching sends the `d`
/// cookie, and a token must never reach SQLite or a cache key.
pub(crate) fn drop_token(url: String) -> String {
    let Ok(mut u) = url::Url::parse(&url) else {
        return url;
    };
    if !u.query_pairs().any(|(k, _)| k == "t") {
        return url;
    }
    let kept: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| k != "t")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        u.set_query(None);
    } else {
        u.query_pairs_mut().clear().extend_pairs(kept);
    }
    u.into()
}

/// Slack sends about 100 waveform samples; more are not kept.
const MAX_WAVE_SAMPLES: usize = 256;

pub(crate) fn file_record(f: slack_api::File) -> FileRecord {
    let thumbs = [
        (360, f.thumb_360, f.thumb_360_w, f.thumb_360_h),
        (480, f.thumb_480, f.thumb_480_w, f.thumb_480_h),
        (720, f.thumb_720, f.thumb_720_w, f.thumb_720_h),
    ]
    .into_iter()
    .filter_map(|(size, url, w, h)| {
        Some(ThumbRecord {
            size,
            url: drop_token(url?),
            w,
            h,
        })
    })
    .collect();
    let clip = ClipRecord {
        subtype: f.subtype,
        mp4: f.mp4.map(drop_token),
        mp4_low: f.mp4_low.map(drop_token),
        aac: f.aac.map(drop_token),
        duration_ms: f.duration_ms,
        wave: (f.audio_wave_samples.unwrap_or_default().into_iter())
            .take(MAX_WAVE_SAMPLES)
            .map(|v| v.min(u8::MAX.into()) as u8)
            .collect(),
        thumb_video: f.thumb_video.map(drop_token),
        thumb_video_w: f.thumb_video_w,
        thumb_video_h: f.thumb_video_h,
    };
    FileRecord {
        clip,
        id: f.id,
        user: f.user,
        alt: f.alt_txt,
        name: f.name,
        title: f.title,
        mimetype: f.mimetype,
        filetype: f.filetype,
        size: f.size,
        url_private: f.url_private.map(drop_token),
        url_private_download: f.url_private_download.map(drop_token),
        thumbs,
        original_w: f.original_w,
        original_h: f.original_h,
        permalink: f.permalink,
        mode: f.mode,
        preview: f.preview.as_deref().map(crate::text_files::cut_preview),
        lines: f.lines,
        access: f.access,
        preview_is_truncated: f.preview_is_truncated,
        is_external: f.is_external,
    }
}

/// The people `msgs` name: who wrote them, and whom an app preselected in their controls.
pub(crate) fn authors(msgs: &[MessageRecord]) -> BTreeSet<String> {
    let chosen = msgs
        .iter()
        .flat_map(message_controls)
        .flat_map(|(_, e)| initial_users(e));
    let wrote = msgs.iter().filter_map(|m| m.user.clone());
    // Only a parent with replies names its repliers.
    let threads = msgs.iter().filter(|m| m.reply_count > 0);
    let repliers = threads.flat_map(|m| m.reply_users.iter().cloned());
    wrote.chain(chosen).chain(repliers).collect()
}

/// DM peers and group DM members.
pub(super) fn peers(convs: &[ConversationRecord]) -> Vec<String> {
    let ids: BTreeSet<&String> = convs
        .iter()
        .flat_map(|c| c.dm_peer.iter().chain(&c.mpim_members))
        .collect();
    ids.into_iter().cloned().collect()
}

/// DMs and group DMs Slack lists open: in boot's `is_open` list or by their own `is_open`.
pub(super) fn open_dms(boot: &UserBoot) -> impl Iterator<Item = &str> {
    let dms = boot.ims.iter().chain(&boot.mpims);
    let own = dms
        .filter(|c| c.is_open == Some(true))
        .map(|c| c.id.as_str());
    boot.is_open.iter().map(String::as_str).chain(own)
}

/// Sidebar conversations from boot and counts: member channels, plus DMs and
/// group DMs that are open or unread; nothing archived. A DM is open when boot's
/// `is_open` list names it or its own `is_open` is true; with neither known, all
/// show. Unread state and latest ts come from counts (boot's `latest` is unreliable).
///
/// Also returns whether a conversation was dropped without an explicit reason (`is_member`
/// false, archived, or closed by its own `is_open` or boot's open list): a sign of a reply
/// shape this app does not know.
pub(super) fn merge(
    boot: &UserBoot,
    counts: &Counts,
    self_id: &str,
) -> (Vec<ConversationRecord>, bool) {
    let counts: HashMap<&str, &ConversationCounts> =
        counts.all().map(|c| (c.id.as_str(), c)).collect();
    let open: HashSet<&str> = boot.is_open.iter().map(String::as_str).collect();
    let dms = || boot.ims.iter().chain(&boot.mpims);
    let open_known = !open.is_empty() || dms().any(|c| c.is_open.is_some());
    let unread = |id: &str| counts.get(id).is_some_and(|n| n.has_unreads);
    let mut unexplained = false;
    let channels = boot
        .channels
        .iter()
        .filter(|c| c.is_member && !c.is_archived);
    let dms = dms().filter(|c| {
        let is_open = open.contains(c.id.as_str()) || c.is_open == Some(true);
        let keep = !c.is_archived && (!open_known || is_open || unread(&c.id));
        let closed = c.is_open == Some(false) || !open.is_empty();
        if !keep && !c.is_archived && !closed {
            unexplained = true;
        }
        keep
    });
    let convs = channels
        .chain(dms)
        .map(|c| conv_record(c, counts.get(c.id.as_str()).copied(), self_id))
        .collect();
    (convs, unexplained)
}

/// A sidebar conversation from Slack's, with its unread state from counts when known.
pub(crate) fn conv_record(
    c: &slack_api::Conversation,
    n: Option<&ConversationCounts>,
    self_id: &str,
) -> ConversationRecord {
    let kind = match c.kind {
        slack_api::ConversationKind::Channel => ConversationKind::Channel,
        slack_api::ConversationKind::Im => ConversationKind::Im,
        slack_api::ConversationKind::Mpim => ConversationKind::Mpim,
    };
    ConversationRecord {
        id: c.id.clone(),
        name: c.name.clone(),
        kind,
        is_private: c.is_private,
        unread: n.is_some_and(|n| n.has_unreads),
        mentions: n.map_or(0, |n| n.mention_count),
        latest_ts: n.and_then(|n| n.latest.clone()),
        dm_peer: c.user.clone(),
        mpim_members: if kind == ConversationKind::Mpim {
            c.members
                .iter()
                .filter(|m| *m != self_id)
                .cloned()
                .collect()
        } else {
            Vec::new()
        },
        last_read: n
            .and_then(|n| n.last_read.clone())
            .or_else(|| c.last_read.clone()),
    }
}

/// Keeps the known read cursor of conversations for which Slack gave none, and the read
/// state of those with a local mark still to send ([`Model::wished`]) or changed here after the
/// fetch noted `since` (#35), unless Slack's cursor would raise a mark all read wish
/// ([`Model::would_raise`]). Changes nothing in `model`; [`Model::apply_raises`] applies the
/// raises after it, under the same lock.
pub(super) fn keep_last_read(convs: &mut [ConversationRecord], model: &Model, since: u64) {
    let raised: HashSet<String> = convs
        .iter()
        .filter(|c| {
            c.last_read
                .as_deref()
                .is_some_and(|ts| model.would_raise(&c.id, ts))
        })
        .map(|c| c.id.clone())
        .collect();
    let known: HashMap<&str, &ConversationRecord> =
        model.convs.iter().map(|c| (c.id.as_str(), c)).collect();
    for c in convs.iter_mut() {
        let Some(k) = known.get(c.id.as_str()) else {
            continue;
        };
        let local = model.wished(&c.id) || model.reads.touched_since(&c.id, since);
        if local && !raised.contains(&c.id) {
            (c.unread, c.mentions, c.last_read) = (k.unread, k.mentions, k.last_read.clone());
        } else if c.last_read.is_none() {
            c.last_read = k.last_read.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_urls_drop_token_query() {
        let tok = |u: &str| Some(u.to_string());
        let f = file_record(slack_api::File {
            id: "F1".into(),
            url_private: tok("https://files.slack.com/files-pri/T1-F1/a.png?t=xoxe-1"),
            url_private_download: tok("https://files.slack.com/a.png?t=xoxe-1&dl=1"),
            thumb_360: tok("https://files.slack.com/a_360.png?t=xoxe-1"),
            mp4: tok("https://files.slack.com/a.mp4?t=xoxe-1"),
            mp4_low: tok("https://files.slack.com/low.mp4?t=xoxe-1"),
            aac: tok("https://files.slack.com/a.aac?t=xoxe-1"),
            thumb_video: tok("https://files.slack.com/a.jpg?t=xoxe-1"),
            audio_wave_samples: Some((0..400).collect()),
            ..slack_api::File::default()
        });
        let clip = &f.clip;
        assert_eq!(
            [&clip.mp4, &clip.mp4_low, &clip.aac, &clip.thumb_video].map(|u| u.as_deref()),
            [
                Some("https://files.slack.com/a.mp4"),
                Some("https://files.slack.com/low.mp4"),
                Some("https://files.slack.com/a.aac"),
                Some("https://files.slack.com/a.jpg"),
            ]
        );
        assert_eq!((clip.wave.len(), clip.wave.last()), (256, Some(&255)));
        assert_eq!(
            f.url_private.as_deref(),
            Some("https://files.slack.com/files-pri/T1-F1/a.png")
        );
        assert_eq!(
            f.url_private_download.as_deref(),
            Some("https://files.slack.com/a.png?dl=1")
        );
        assert_eq!(f.thumbs[0].url, "https://files.slack.com/a_360.png");
        let u = user_record(User {
            id: "U1".into(),
            name: "u".into(),
            real_name: None,
            display_name: None,
            is_bot: false,
            deleted: false,
            avatar_url: tok("https://avatars.slack-edge.com/a_72.png?t=xoxe-1"),
            ..Default::default()
        });
        assert_eq!(
            u.avatar_url.as_deref(),
            Some("https://avatars.slack-edge.com/a_72.png")
        );
        // Untouched without a token, demo keys included.
        assert_eq!(drop_token("demo:image-wide".into()), "demo:image-wide");
        let plain = "https://files.slack.com/a.png?x=1&y=%20";
        assert_eq!(drop_token(plain.into()), plain);
    }

    /// A reply without picture fields (a members list, a search hit) must not blank a known
    /// picture: the author would show an initial until the next full refetch.
    #[test]
    fn a_record_without_pictures_keeps_the_known_ones() {
        let rec = |a: Option<&str>, i: Option<&str>| UserRecord {
            id: "U1".into(),
            avatar_url: a.map(Into::into),
            image_192: i.map(Into::into),
            ..UserRecord::default()
        };
        let known = rec(Some("https://a/72.png"), Some("https://a/192.png"));
        let mut bare = rec(None, None);
        keep_pictures(Some(&known), &mut bare);
        assert_eq!(bare, known);
        // A new picture wins; an unknown user stays as it is.
        let mut newer = rec(Some("https://a/new_72.png"), None);
        keep_pictures(Some(&known), &mut newer);
        assert_eq!(newer.avatar_url.as_deref(), Some("https://a/new_72.png"));
        // The photo changed and the reply has no large one: the old large one is dropped.
        assert_eq!(newer.image_192, None);
        // The same small picture keeps the large one.
        let mut same = rec(Some("https://a/72.png"), None);
        keep_pictures(Some(&known), &mut same);
        assert_eq!(same.image_192.as_deref(), Some("https://a/192.png"));
        let mut fresh = rec(None, None);
        keep_pictures(None, &mut fresh);
        assert_eq!(fresh, rec(None, None));
    }
}
