//! Realtime message events: a new message and an edit, with the notification a message earns.

use crate::announce::{AnnounceCtx, announcement};
use crate::model::{Model, Names, mentions_user};
use crate::notify::{Notification, NotifyCtx, author, should_notify};
use crate::reactors::NAMED_MAX;
use crate::rows::notes::Gone;
use crate::source::SlackSource;
use crate::sync::{
    Ctx, SyncError, authors, message_arrived, records, refresh_activity_badge, sync_fresh,
};
use crate::typing;
use slack_store::{ConversationKind, FileRecord, MessageRecord};
use std::sync::Arc;
use std::time::Duration;

/// Messages for a conversation the sidebar lacks ask for a sync at most this often, per id.
const UNKNOWN_SYNC_EVERY: Duration = Duration::from_secs(180);

/// A new message, thread reply or broadcast. Your own echo is shown once (D33).
pub(super) fn on_message<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    message: slack_api::Message,
) -> Result<bool, SyncError> {
    if message.is_ephemeral {
        return Ok(on_ephemeral(ctx, channel, message));
    }
    // The late echo of a message taken back.
    if (ctx.model.lock().unwrap().take_back).is_taken(channel, &message.ts) {
        return Ok(false);
    }
    if matches!(
        message.subtype.as_deref(),
        Some("channel_topic" | "channel_purpose")
    ) {
        crate::sync::on_note_message(ctx, channel);
    }
    let client_msg_id = message.client_msg_id.clone();
    let parent_user = message.parent_user_id.clone();
    ctx.model
        .lock()
        .unwrap()
        .follows
        .seen(channel, std::slice::from_ref(&message));
    let Some(rec) = records(channel, vec![message]).pop() else {
        return Ok(false);
    };
    message_arrived(ctx, channel, &rec.ts);
    if !rec.files.is_empty() || rec.text.contains("<http") {
        crate::sync::channel_files_changed(ctx, channel);
    }
    let (to_store, conv, unknown, note, mentioned) = {
        let mut m = ctx.model.lock().unwrap();
        if !m.convs.iter().any(|c| c.id == channel) {
            // A conversation the sidebar lacks (a new DM): it still notifies, and sync lists
            // it when Slack does.
            let demo = ctx.source.demo_live();
            // No row is added here, so nothing is said.
            let note = notification(&mut m, &rec, parent_user.as_deref(), demo, ctx.tz(), |_| {});
            let now = tokio::time::Instant::now();
            m.unknown_synced
                .retain(|_, at| now.duration_since(*at) < UNKNOWN_SYNC_EVERY);
            if !m.unknown_synced.contains_key(channel) {
                m.unknown_synced.insert(channel.to_string(), now);
                drop(m);
                tokio::spawn(sync_fresh(ctx.clone()));
            } else {
                drop(m);
            }
            if let Some(n) = note {
                ctx.notify(n);
            }
            return Ok(false);
        }
        let own = m.self_id.is_some() && rec.user == m.self_id;
        if own {
            m.echoed(&rec, client_msg_id.as_deref());
            m.views.sent.posted(&rec);
            m.views.touch();
        }
        m.arrived(&rec);
        m.preview_arrived(&rec);
        typing::message_from(&mut m, channel, rec.user.as_deref());
        let demo = ctx.source.demo_live();
        let note = notification(&mut m, &rec, parent_user.as_deref(), demo, ctx.tz(), |t| {
            ctx.announce(t)
        });
        let root = rec.thread_ts.clone().filter(|t| *t != rec.ts);
        let in_channel = root.is_none() || rec.subtype.as_deref() == Some("thread_broadcast");
        let at_latest = m.at_latest(channel);
        let mut to_store = vec![rec.clone()];
        if in_channel && !own {
            m.each_conversation(|m| {
                if m.shows_latest(channel) && !m.open.messages.iter().any(|r| r.ts == rec.ts) {
                    m.restart_unread(channel, &rec.ts, at_latest);
                }
            });
        }
        m.add_new(&rec);
        if let Some(root) = &root {
            to_store.extend(m.reply_added(channel, root, &rec.ts, rec.user.as_deref()));
        }
        let mentions = m.convs.iter().find(|c| c.id == channel).map(|c| c.mentions);
        // A reply only in its thread leaves the conversation's read state alone.
        let conv = in_channel
            .then(|| m.count_message(&rec, at_latest))
            .flatten();
        // A counted mention is likely a new Activity item (#32); a DM's never is one.
        let mentioned = conv.as_ref().is_some_and(|c| {
            Some(c.mentions) > mentions
                && !matches!(c.kind, ConversationKind::Im | ConversationKind::Mpim)
        });
        let unknown: Vec<String> = authors(std::slice::from_ref(&rec))
            .into_iter()
            .filter(|u| !m.users.contains_key(u))
            .collect();
        (to_store, conv, unknown, note, mentioned)
    };
    if mentioned {
        refresh_activity_badge(ctx);
    }
    // Before the store write: a failed write must not drop the notification.
    if let Some(n) = note {
        ctx.notify(n);
    }
    {
        let store = ctx.store.lock().unwrap();
        store.put_arrival(channel, &to_store, conv.as_ref())?;
    }
    if !unknown.is_empty() {
        tokio::spawn(fetch_authors(ctx.clone(), unknown));
    }
    Ok(true)
}

/// A message only you see (an app's reply): an ephemeral row, never a stored message, an unread
/// or a notification (D7).
fn on_ephemeral<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    message: slack_api::Message,
) -> bool {
    let bot = message.bot_id.clone();
    let said = (ctx.model.lock().unwrap()).add_ephemeral(channel, message, false, ctx.tz());
    if let Some(said) = said {
        ctx.announce(said);
    }
    if let Some(bot) = bot {
        let ctx = ctx.clone();
        // Its name and icon; without an answer the row stays as the message names it.
        tokio::spawn(async move {
            crate::sync::slash::bot(&ctx, &bot).await;
            ctx.publish();
        });
    }
    true
}

/// Demo live events notify at most this often.
const DEMO_NOTIFY_EVERY: Duration = Duration::from_secs(30);

/// How many seen messages are remembered, so a redelivered one does not notify.
const NOTIFIED_KEPT: usize = 256;

/// Takes what `rec` proves about the threads you follow, and whether its own thread is one
/// ([`crate::follows::Follows::follows`]).
fn followed(m: &mut Model, rec: &MessageRecord, parent_user: Option<&str>) -> Option<bool> {
    let me = m.self_id.clone()?;
    let channel = rec.channel.as_str();
    let root = rec.thread_ts.as_deref().filter(|t| *t != rec.ts);
    if let Some(root) = root
        && rec.user.as_deref() == Some(me.as_str())
    {
        m.follows.set(channel, root, true);
    } else if mentions_user(&rec.text, &me) {
        m.follows.mentioned(channel, root.unwrap_or(&rec.ts));
    }
    let root = root?;
    let yours = parent_user == Some(me.as_str())
        || m.find(channel, root)
            .is_some_and(|p| p.user.as_ref() == Some(&me) || mentions_user(&p.text, &me));
    m.follows.follows(channel, root, yours)
}

/// The notification for a new message, if it earns one. The demo's live events only notify
/// while no window is in front, once per [`DEMO_NOTIFY_EVERY`]. `tz` is the zone Do Not
/// Disturb reads in when the user has none. `say` takes what a screen reader is told.
fn notification(
    m: &mut Model,
    rec: &MessageRecord,
    parent_user: Option<&str>,
    demo: bool,
    tz: chrono_tz::Tz,
    say: impl FnOnce(String),
) -> Option<Notification> {
    let followed = followed(m, rec, parent_user);
    // Every message seen is remembered, so a redelivery never notifies, whatever the first
    // arrival decided.
    if m.notified
        .iter()
        .any(|(c, t)| *c == rec.channel && *t == rec.ts)
    {
        return None;
    }
    if m.notified.len() >= NOTIFIED_KEPT {
        m.notified.pop_front();
    }
    m.notified.push_back((rec.channel.clone(), rec.ts.clone()));
    let now = crate::saved::now_secs();
    let me = m.self_id.as_deref()?;
    let names = Names::new(&m.users, &m.convs, &m.groups, &m.emoji, Some(me), m.display);
    let front = m.front_conv();
    let thread = front.and_then(|f| f.thread.as_ref());
    let looking = AnnounceCtx {
        me,
        seen: front.and_then(|f| f.seen.as_deref().filter(|c| f.shows_latest(c))),
        thread,
        names: &names,
    };
    if let Some(text) = announcement(rec, &looking) {
        say(text);
    }
    let stub;
    let conv = match m.convs.iter().find(|c| c.id == rec.channel) {
        Some(c) => c,
        None => {
            stub = unknown_conversation(rec, &names);
            &stub
        }
    };
    let team_id = m.team_key();
    let ctx = NotifyCtx {
        me,
        team_id: &team_id,
        focused: front.is_some(),
        open: front.and_then(|f| m.shown_in(f)),
        open_thread: thread.map(|t| (&*t.channel, &*t.root_ts)),
        local: &m.choices.notifications,
        conv,
        muted: m.is_muted(&rec.channel),
        names: &names,
        prefs: &m.notify,
        groups: &m.groups,
        now,
        dnd: crate::notify_prefs::dnd_active(m, now, tz),
        vip: m.vip.breaks_through(rec.user.as_deref()),
        from_vip: rec.user.as_deref().is_some_and(|u| m.vip.has(u)),
        followed,
    };
    let note = should_notify(rec, &ctx)?;
    if demo {
        let now = tokio::time::Instant::now();
        let recent = m
            .demo_notified
            .is_some_and(|t| now.duration_since(t) < DEMO_NOTIFY_EVERY);
        if front.is_some() || recent {
            return None;
        }
        m.demo_notified = Some(now);
    }
    // Last: only a message that does notify stands in for our reminder, so no sound alone.
    (note.quiet || !m.slack_reminds(rec, now)).then_some(note)
}

/// A stand-in for a conversation the sidebar does not list yet, from its id prefix: `D` is a
/// DM, `G` a group DM, anything else a channel. A DM is named for its author.
fn unknown_conversation(rec: &MessageRecord, names: &Names) -> slack_store::ConversationRecord {
    use slack_store::ConversationKind as K;
    let author = author(rec, names);
    let (kind, name) = match rec.channel.chars().next() {
        Some('D') => (K::Im, author),
        Some('G') => (K::Mpim, author),
        _ => (K::Channel, rec.channel.clone()),
    };
    slack_store::ConversationRecord {
        id: rec.channel.clone(),
        name,
        kind,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer: None,
        mpim_members: Vec::new(),
        last_read: None,
    }
}

/// [`crate::Command::NameReactors`]: loads the people its tooltip would name, asking for each
/// unknown one once per connection.
pub(crate) fn name_reactors<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    ts: &str,
    name: &str,
) {
    let ids: Vec<String> = {
        let mut m = ctx.model.lock().unwrap();
        let reactions = m.find(channel, ts).map(|r| r.reactions.as_slice());
        let reaction = reactions.and_then(|l| l.iter().find(|r| r.name == name));
        let users = reaction.map_or(&[][..], |r| &r.users);
        let mut ids: Vec<String> = users.iter().take(NAMED_MAX).cloned().collect();
        let m = &mut *m;
        ids.retain(|id| m.users.contains_key(id) || m.reactors_asked.insert(id.clone()));
        ids
    };
    tokio::spawn(fetch_authors(ctx.clone(), ids));
}

/// Names the authors of live messages that neither the model nor the cache knows.
pub(crate) async fn fetch_authors<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, ids: Vec<String>) {
    match ctx.know_users(ids).await {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

/// An edit, or a thread parent whose replies changed: the loaded copies take the new version.
pub(super) fn on_changed<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    message: slack_api::Message,
) -> Result<bool, SyncError> {
    if message.is_ephemeral {
        return Ok(ctx.model.lock().unwrap().slash.change(channel, message));
    }
    // `message_replied` carries a parent without a `files` key: keep the known files.
    // A present list replaces them, also when empty (the last file was deleted).
    // Attachments and blocks the same way: only a present list replaces the known one. But new
    // text without blocks also removes the known blocks, as `chat.update` documents; it
    // documents that the attachments stay.
    let has_files = message.files.is_some();
    let has_attachments = message.attachments.is_some();
    let has_blocks = message.blocks.is_some();
    ctx.model
        .lock()
        .unwrap()
        .follows
        .seen(channel, std::slice::from_ref(&message));
    let Some(new) = records(channel, vec![message]).pop() else {
        return Ok(false);
    };
    // Before the lock, and for a message that is not loaded too.
    let tombstone = new.subtype.as_deref() == Some("tombstone");
    let clip = crate::media::lose_clip(ctx, |k| {
        let kept = |f: &FileRecord| f.id == k.file_id && Gone::of(f) != Some(Gone::Deleted);
        k.channel == channel
            && k.ts == new.ts
            && (tombstone || has_files && !new.files.iter().any(kept))
    });
    let mut updated: Option<MessageRecord> = None;
    let mut m = ctx.model.lock().unwrap();
    // A deleted thread parent stays as a tombstone.
    let lifted = tombstone && m.vip.section.deleted(channel, &new.ts);
    let rich = has_blocks.then_some(new.rich_text.as_slice());
    m.pending_edits
        .received(channel, &new.ts, &new.text, new.edited, rich);
    if tombstone {
        ctx.withdraw(|n| n.deleted(channel, &new.ts));
    }
    let apply = |r: &mut MessageRecord| {
        // An unfurl arriving after the post changes attachments or blocks, not the text: not
        // an edit, and an earlier "edited" stays.
        let text_same = new.text.is_empty() || new.text == r.text;
        let content_only = text_same
            && (has_attachments && new.attachments != r.attachments
                || has_blocks && new.blocks != r.blocks);
        if !new.text.is_empty() {
            r.text = new.text.clone();
        }
        r.edited = if content_only {
            r.edited
        } else {
            new.edited || r.edited && new.text.is_empty()
        };
        r.reply_count = new.reply_count;
        if new.latest_reply.is_some() {
            r.latest_reply = new.latest_reply.clone();
        }
        // A version without the list keeps the known repliers, unless no reply is left.
        if !new.reply_users.is_empty() || new.reply_count == 0 {
            r.reply_users = new.reply_users.clone();
        }
        if new.thread_ts.is_some() {
            r.thread_ts = new.thread_ts.clone();
        }
        // A reply sent to the channel after its post, or a parent that was deleted.
        if matches!(
            new.subtype.as_deref(),
            Some("thread_broadcast" | "tombstone")
        ) {
            r.subtype = new.subtype.clone();
        }
        if new.root.is_some() {
            r.root = new.root.clone();
        }
        if new.user.is_some() {
            r.user = new.user.clone();
        }
        if new.bot_id.is_some() {
            r.bot_id = new.bot_id.clone();
        }
        if new.app_id.is_some() {
            r.app_id = new.app_id.clone();
        }
        if let Some(bot) = &new.bot {
            let known = r.bot.get_or_insert_default();
            if bot.team_id.is_some() {
                known.team_id = bot.team_id.clone();
            }
            if bot.function_execution_id.is_some() {
                known.function_execution_id = bot.function_execution_id.clone();
            }
        }
        // Reactions come as their own events; a version without them keeps the known ones.
        if !new.reactions.is_empty() {
            r.reactions = new.reactions.clone();
        }
        if has_files {
            r.files = new.files.clone();
            r.files_deleted |= new.files_deleted;
        }
        if has_attachments {
            r.attachments = new.attachments.clone();
        }
        if has_blocks {
            r.blocks = new.blocks.clone();
            r.rich_text = new.rich_text.clone();
        } else if !text_same {
            // New text without blocks: the old blocks and their controls are gone.
            r.blocks.clear();
            r.rich_text.clear();
        }
    };
    let sent_row = !new.text.is_empty() && m.views.sent.changed(channel, &new.ts, &new.text);
    if sent_row {
        m.views.touch();
    }
    let counted = tombstone && m.forget_arrival(channel, &new.ts);
    let joined = crate::thread_line::also_sent(ctx, &mut m, &new, apply)?;
    m.uses.update(channel, &new.ts, apply);
    let (me, emoji) = (m.self_id.clone().unwrap_or_default(), m.emoji.clone());
    let mut turns = std::mem::take(&mut m.turns);
    turns.heard(&new, has_attachments, &me, &emoji);
    m.update(channel, &new.ts, |r| {
        apply(r);
        turns.put(r, false, &me, &emoji);
        updated = Some(r.clone());
    });
    m.turns = turns;
    let updated = updated.map(|r| m.cached(r));
    let mut people = authors(updated.as_slice());
    people.retain(|u| !m.users.contains_key(u));
    drop(m);
    let Some(rec) = updated else {
        return Ok(lifted || counted || sent_row || joined || clip);
    };
    if !people.is_empty() {
        tokio::spawn(fetch_authors(ctx.clone(), people.into_iter().collect()));
    }
    ctx.store_loaded(rec)?;
    Ok(true)
}
