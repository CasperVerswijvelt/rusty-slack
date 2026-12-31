//! Realtime events: the gateway's stream applied to model, store and view (D5, D7, D8,
//! D21, D33).

use crate::emoji_names::send_name;
use crate::in_turn::ReactionOf;
use crate::realtime_messages::{on_changed, on_message};
use crate::source::SlackSource;
use crate::sync::{
    Ctx, List, Pass, Status, SyncError, closed_elsewhere, conv_record, counts_arrived, dialogs,
    fetch_history_in_pass, fetch_thread, opened_elsewhere, refresh_activity_badge, spelled,
    sync_fresh, sync_fresh_or_limit, sync_or_limit, thread_fetch_failed, toggle,
};
use crate::{presence, typing};
use slack_api::{Event, Gateway, GatewayEvent, GatewaySender};
use slack_store::MessageRecord;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

/// How long the connection may be down before the "Connecting to Slack" banner shows (D21).
const BANNER_DELAY: Duration = Duration::from_secs(3);

/// After a gap longer than this the conversation list may have changed: a full sync follows
/// instead of the counts.
const LONG_GAP: Duration = Duration::from_secs(600);

/// The wait before the one repeat of a catch-up that could not reach Slack.
const UNREACHED: Duration = Duration::from_secs(5);

/// A stream of gateway events: the real gateway, or a channel a test or the demo feeds,
/// and the sender for frames back. Dropping it stops the gateway.
pub struct Realtime {
    inner: Inner,
    sender: Option<GatewaySender>,
}

enum Inner {
    Gateway(Gateway),
    Channel(UnboundedReceiver<GatewayEvent>),
}

impl Realtime {
    /// Events sent into the other end of `rx`. Frames go nowhere until [`Realtime::with_sender`].
    pub fn from_channel(rx: UnboundedReceiver<GatewayEvent>) -> Self {
        Realtime {
            inner: Inner::Channel(rx),
            sender: None,
        }
    }

    /// Frames the core sends go to `sender` (a [`GatewaySender::recording`] one in the demo
    /// and tests).
    pub fn with_sender(mut self, sender: GatewaySender) -> Self {
        self.sender = Some(sender);
        self
    }

    pub(crate) fn gateway(gateway: Gateway) -> Self {
        let sender = Some(gateway.sender());
        Realtime {
            inner: Inner::Gateway(gateway),
            sender,
        }
    }

    /// The next event; `None` once the stream has ended. Cancel safe.
    async fn next(&mut self) -> Option<GatewayEvent> {
        match &mut self.inner {
            Inner::Gateway(g) => g.next().await,
            Inner::Channel(rx) => rx.recv().await,
        }
    }

    /// An event already waiting, without waiting for one.
    async fn ready(&mut self) -> Option<Option<GatewayEvent>> {
        tokio::select! {
            biased;
            e = self.next() => Some(e),
            _ = std::future::ready(()) => None,
        }
    }
}

/// Applies `rt` until it ends or the user signs out. Events that arrive together are applied
/// together and published once: a publish rebuilds every row of the open conversation.
pub(crate) async fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, mut rt: Realtime) {
    let mut stop = ctx.stop.subscribe();
    *ctx.gateway.lock().unwrap() = rt.sender.clone();
    went_offline(&ctx);
    loop {
        let first = tokio::select! {
            e = rt.next() => e,
            _ = stop.wait_for(|s| *s) => break,
        };
        let Some(first) = first else { break };
        let mut changed = handle(&ctx, first);
        let mut ended = false;
        while let Some(next) = rt.ready().await {
            match next {
                Some(e) => changed |= handle(&ctx, e),
                None => {
                    ended = true;
                    break;
                }
            }
        }
        if changed {
            ctx.publish();
        }
        if ended || *stop.borrow() {
            break;
        }
    }
    *ctx.gateway.lock().unwrap() = None;
}

/// Applies one gateway event; returns whether the view changed. Publishing is the caller's.
fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, e: GatewayEvent) -> bool {
    match e {
        GatewayEvent::Connected => {
            let first = !ctx.rereads.connected();
            let full = std::mem::take(&mut *ctx.away.lock().unwrap()) > LONG_GAP;
            let (link, dnd) = {
                let mut m = ctx.model.lock().unwrap();
                m.connected = true;
                m.link_gen += 1;
                m.link_fetch = m.next_fetch;
                m.connecting_banner = false;
                // A new connection subscribes afresh.
                m.presence_sub = None;
                // Names that failed while the link was down are asked for again.
                m.reactors_asked.clear();
                // A pause set elsewhere meanwhile was missed; not at launch, which just read it.
                m.dnd.known &= first;
                (m.link_gen, !m.dnd.known)
            };
            presence::subscribe(ctx);
            crate::sync::read_presence(ctx);
            // The full sync reads it itself.
            if dnd && !full {
                tokio::spawn(crate::sync::refresh_dnd(ctx.clone()));
            }
            crate::sync::dm_notice_on_connect(ctx);
            crate::sync::reread_on_connect(ctx, full);
            crate::sync::take_back::connected(ctx);
            ctx.model.lock().unwrap().details.stale_members();
            // Images that failed while the link was down are asked for again now.
            ctx.media().retry_failed(std::time::Duration::ZERO);
            tokio::spawn(catch_up(ctx.clone(), link, full));
            true
        }
        GatewayEvent::Disconnected { .. } => {
            // Retries while down keep the first timer.
            if ctx.model.lock().unwrap().connected {
                went_offline(ctx);
            }
            false
        }
        GatewayEvent::Away { quiet } => {
            *ctx.away.lock().unwrap() = quiet;
            false
        }
        GatewayEvent::Woke => {
            ctx.source.woke();
            if ctx.model.lock().unwrap().connected {
                went_offline(ctx);
            }
            false
        }
        GatewayEvent::AuthFailed => {
            ctx.fail(SyncError::Api(slack_api::Error::InvalidAuth));
            false
        }
        GatewayEvent::Event(e) => handle_event(ctx, e),
    }
}

/// The connection is down: the banner shows in 3 s unless it is back by then.
fn went_offline<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let generation = {
        let mut m = ctx.model.lock().unwrap();
        m.connected = false;
        m.take_back.disconnected(crate::sync::take_back::now_ms());
        m.link_gen += 1;
        m.dnd.known = false;
        // An earlier gap still waiting for its page stays.
        m.each_conversation(|m| {
            if m.open.gap.is_none() {
                m.note_gap(true);
            }
        });
        m.link_gen
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(BANNER_DELAY).await;
        {
            let mut m = ctx.model.lock().unwrap();
            if m.link_gen != generation || m.connected || *ctx.stop.borrow() {
                return;
            }
            m.connecting_banner = true;
        }
        ctx.publish();
    });
}

/// After every (re)connect: counts, the latest page of each open conversation (merged, D29) and
/// the open threads, so no gap from the time offline stays (D5). `full`: a full sync, which reads
/// the counts too. A rate limit on any of them keeps the connected status: the whole catch-up
/// runs again once after its `Retry-After`, unless link `link` was replaced by then; a second
/// one gives up quietly (D6). It also runs again when it could not reach Slack: a network that
/// just came back may still fail a call.
async fn catch_up<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, link: u64, full: bool) {
    let again = catch_up_once(&ctx, full).await;
    let offline = ctx.model.lock().unwrap().status == Status::Offline;
    let Some(wait) = again.or(offline.then_some(UNREACHED)) else {
        return;
    };
    tokio::time::sleep(wait).await;
    if ctx.model.lock().unwrap().link_gen != link || *ctx.stop.borrow() {
        return;
    }
    catch_up_once(&ctx, full).await;
}

/// One catch-up pass; returns the wait before another, if it needs one. A rate limit ends it
/// unreported and returns its `Retry-After`; other errors are reported as anywhere else.
async fn catch_up_once<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    full: bool,
) -> Option<Duration> {
    if full {
        if let Some(wait) = sync_fresh_or_limit(ctx.clone()).await {
            return Some(wait);
        }
        if *ctx.stop.borrow() || ctx.model.lock().unwrap().status == Status::Offline {
            return None;
        }
    } else {
        let since = ctx.model.lock().unwrap().reads.generation;
        let counts = match ctx.source.counts().await {
            Ok(c) => c,
            Err(e) => return limit_or_fail(ctx, e.into()),
        };
        let changed = ctx.model.lock().unwrap().apply_counts(&counts, since);
        let stored = ctx.store.lock().unwrap().put_conversations(&changed);
        if let Err(e) = stored {
            return limit_or_fail(ctx, e.into());
        }
        if counts_arrived(ctx, &counts) {
            tokio::spawn(sync_fresh(ctx.clone()));
        }
        ctx.publish();
    }
    crate::sync::resend_marks(ctx);
    let (open, threads, offline) = {
        let m = ctx.model.lock().unwrap();
        let offline = m.status == Status::Offline;
        (m.open_channels(), m.open_threads(), offline)
    };
    // Nothing open whose history says that Slack is back.
    if open.is_empty()
        && offline
        && let Some(wait) = sync_or_limit(ctx.clone()).await
    {
        return Some(wait);
    }
    let mut pass = Pass::default();
    for id in open {
        match fetch_history_in_pass(ctx, id, true, &mut pass).await {
            Ok(true) => {
                if let Some(wait) = sync_or_limit(ctx.clone()).await {
                    return Some(wait);
                }
            }
            Ok(false) => {}
            Err(wait) => return Some(wait),
        }
    }
    for (channel, root) in threads {
        match fetch_thread(ctx, &channel, &root).await {
            Ok(()) => ctx.publish(),
            Err(e) => match e.retry_after() {
                Some(wait) => return Some(wait),
                None => {
                    pass.unreached |= e.unreached();
                    thread_fetch_failed(ctx, e)
                }
            },
        }
    }
    if let Err(e) = crate::sync::threads_reconnected(ctx).await {
        match e.retry_after() {
            Some(wait) => return Some(wait),
            None => {
                pass.unreached |= e.unreached();
                thread_fetch_failed(ctx, e)
            }
        }
    }
    pass.unreached.then_some(UNREACHED)
}

/// A rate limit's `Retry-After`; any other error is reported.
fn limit_or_fail<S: SlackSource + 'static>(ctx: &Ctx<S>, e: SyncError) -> Option<Duration> {
    let wait = e.retry_after();
    if wait.is_none() {
        ctx.fail(e);
    }
    wait
}

/// Applies one Slack event to model and store; returns whether the view changed. The one
/// entry for live events, from the gateway or simulated (demo). Publishing is the caller's.
pub(crate) fn handle_event<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, e: Event) -> bool {
    let r = match crate::realtime_sections::on_section_event(ctx, &e) {
        Some(r) => r,
        None => handle_other(ctx, e),
    };
    match r {
        Ok(changed) => changed,
        Err(e) => {
            ctx.fail(e);
            false
        }
    }
}

fn handle_other<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, e: Event) -> Result<bool, SyncError> {
    match e {
        Event::Message { channel, message } => on_message(ctx, &channel, message),
        Event::MessageChanged { channel, message } => on_changed(ctx, &channel, message),
        Event::MessageDeleted { channel, ts } => {
            let back = crate::sync::take_back::deleted(ctx, &channel, &ts);
            let clip = crate::media::lose_clip_message(ctx, &channel, &ts);
            let removed = {
                let mut m = ctx.model.lock().unwrap();
                let sent = m.views.sent.deleted(&channel, &ts);
                if sent {
                    m.views.touch();
                }
                let lifted = m.vip.section.deleted(&channel, &ts);
                let before = m.views.generation;
                // Not a row of a window that only counts it.
                let counted = m.forget_arrival(&channel, &ts);
                let gone = m.slash.remove(&channel, &ts) || m.remove(&channel, &ts).is_some();
                // A reply a Threads item knows and does not show.
                let gone = gone || m.views.generation != before;
                gone || counted || lifted || sent || back || clip
            };
            crate::kept_edits::forget(ctx, &channel, &ts);
            ctx.withdraw(|n| n.deleted(&channel, &ts));
            ctx.store
                .lock()
                .unwrap()
                .delete_message(&channel, &ts)
                .map(|()| removed)
                .map_err(SyncError::from)
        }
        Event::ReactionAdded {
            channel,
            ts,
            name,
            user,
        } => on_reaction(ctx, &channel, &ts, &name, &user, true),
        Event::ReactionRemoved {
            channel,
            ts,
            name,
            user,
        } => on_reaction(ctx, &channel, &ts, &name, &user, false),
        Event::Marked {
            channel,
            ts,
            unread_count,
            mention_count,
        } => {
            let conv = ctx
                .model
                .lock()
                .unwrap()
                .marked(&channel, &ts, unread_count, mention_count);
            store_convs(ctx, conv.into_iter().collect())
        }
        Event::Joined { conversation } => {
            let rec = {
                let mut m = ctx.model.lock().unwrap();
                let me = m.self_id.clone().unwrap_or_default();
                let rec = conv_record(&conversation, None, &me);
                m.joined(rec.clone());
                m.list_channel(&rec.id);
                rec
            };
            store_convs(ctx, vec![rec])
        }
        Event::Left { channel } => {
            let (left, convs) = {
                let mut m = ctx.model.lock().unwrap();
                let conv = m.details_conv(&channel).cloned();
                let archived = m.details.facts.get(&channel).is_some_and(|f| f.archived);
                // Archived while open: it stays to be read, in the main window.
                if archived && conv.is_some() && m.open.selected.as_deref() == Some(&channel) {
                    return Ok(m.drop_windows_of(&channel));
                }
                if conv.is_some_and(|c| c.is_private) {
                    m.forget_channel(&channel);
                }
                (m.left(&channel), m.convs.clone())
            };
            if left {
                ctx.store
                    .lock()
                    .unwrap()
                    .replace_conversations(&convs)
                    .map(|()| true)
                    .map_err(SyncError::from)
            } else {
                Ok(false)
            }
        }
        Event::PresenceChange { users, presence } => {
            Ok(crate::sync::presence_reported(ctx, &users, presence))
        }
        Event::ManualPresenceChange { presence } => Ok(presence::set_by_hand(
            &mut ctx.model.lock().unwrap(),
            presence,
        )),
        Event::UserTyping {
            channel,
            user,
            thread_ts,
        } => Ok(typing::typing_in(ctx, channel, user, thread_ts)),
        Event::PrefChange { name, value } => on_pref(ctx, &name, &value),
        // Sync lists the new conversation and its people, as for an unknown one.
        Event::ImCreated { channel, .. } | Event::MpimJoined { channel } => {
            let shown = opened_elsewhere(ctx, &channel);
            tokio::spawn(sync_fresh(ctx.clone()));
            Ok(shown)
        }
        Event::ImOpen { channel, .. } | Event::MpimOpen { channel } => {
            let shown = opened_elsewhere(ctx, &channel);
            let m = ctx.model.lock().unwrap();
            let known = m.convs.iter().any(|c| c.id == channel);
            drop(m);
            if !known {
                tokio::spawn(sync_fresh(ctx.clone()));
            }
            Ok(shown)
        }
        Event::ImClose { channel } | Event::MpimClose { channel } => {
            Ok(closed_elsewhere(ctx, &channel))
        }
        Event::UserChange(user)
        | Event::UserStatusChanged(user)
        | Event::UserProfileChanged(user) => {
            let id = user.id.clone();
            let changed = on_user_change(ctx, user);
            crate::sync::full_profile_changed(ctx, &id);
            changed
        }
        Event::ThreadSubscription {
            channel,
            thread_ts,
            active,
        } => {
            let mut m = ctx.model.lock().unwrap();
            m.follows.set(&channel, &thread_ts, active);
            Ok(false)
        }
        Event::ThreadMarked {
            channel,
            thread_ts,
            last_read,
        } => {
            // Its Activity item is read or unread now too (#32).
            refresh_activity_badge(ctx);
            ctx.withdraw(|n| n.thread_read(&channel, &thread_ts, last_read.as_deref()));
            Ok(ctx.model.lock().unwrap().views.thread_marked(
                &channel,
                &thread_ts,
                last_read.as_deref(),
            ))
        }
        // Read again; that publishes.
        Event::StarsChanged => {
            crate::sync::reread(ctx, List::Stars);
            Ok(false)
        }
        Event::SavedChanged => {
            crate::sync::reread(ctx, List::Saved);
            Ok(false)
        }
        Event::EmojiChanged(change) => Ok(crate::sync::emoji_changed(ctx, change)),
        // Section events go to `realtime_sections`.
        Event::SectionUpserted { .. }
        | Event::SectionDeleted { .. }
        | Event::SectionChannelsUpserted { .. }
        | Event::SectionChannelsRemoved { .. }
        | Event::Unknown => Ok(false),
        Event::ViewOpened(e) => Ok(dialogs::opened(ctx, &e)),
        Event::ViewUpdated(e) => Ok(dialogs::updated(ctx, &e)),
        Event::DndUpdated(info) => {
            let mut m = ctx.model.lock().unwrap();
            let before = m.dnd.clone();
            m.dnd.take_info(&info);
            let now = m.changes.now();
            // A pause or resume on its way still shows.
            m.take_snooze(&info, now);
            m.dnd_events += 1;
            Ok(m.dnd != before)
        }
        Event::DndUpdatedUser { user, info } => Ok(crate::sync::on_dnd_of(ctx, &user, info)),
        Event::ChannelRenamed { channel, name } => crate::sync::on_renamed(ctx, &channel, &name),
        Event::ChannelArchived { channel, archived } => {
            crate::sync::on_archived(ctx, &channel, archived);
            Ok(true)
        }
        Event::ChannelDeleted { channel } => {
            crate::sync::on_deleted(ctx, &channel);
            Ok(true)
        }
        Event::MemberJoined { channel, user } => {
            Ok(crate::sync::on_member(ctx, &channel, user, true))
        }
        Event::MemberLeft { channel, user } => {
            Ok(crate::sync::on_member(ctx, &channel, user, false))
        }
        // The user groups are read again; that publishes when they differ.
        Event::SubteamChanged => {
            tokio::spawn(crate::sync::refresh_groups(ctx.clone()));
            Ok(false)
        }
        Event::PinAdded {
            channel,
            ts,
            created_by,
        } => crate::sync::on_pin_added(ctx, channel, ts, created_by),
        Event::PinRemoved {
            channel,
            ts,
            has_pins,
        } => crate::sync::on_pin_removed(ctx, channel, ts, has_pins),
        Event::BookmarkAdded { channel }
        | Event::BookmarkUpdated { channel }
        | Event::BookmarkRemoved { channel } => {
            crate::sync::on_bookmark_event(ctx, channel);
            Ok(false)
        }
        Event::FileShared { file_id, channel } => {
            crate::sync::file_event(ctx, &file_id);
            if let Some(c) = channel {
                crate::sync::channel_files_changed(ctx, &c);
            }
            Ok(false)
        }
        Event::FileChange { file_id } => {
            crate::sync::file_event(ctx, &file_id);
            Ok(false)
        }
        Event::FileDeleted { file_id } => crate::sync::file_deleted(ctx, &file_id),
    }
}

/// A user's profile or status changed (#2). Only users this client already knows (in memory or
/// cached) are written: the cache does not fill with the whole workspace. A payload without a
/// handle is partial (`user_status_changed`): what it carries is merged into the known record.
fn on_user_change<S>(ctx: &Ctx<S>, user: slack_api::User) -> Result<bool, SyncError> {
    ctx.user_lookup.exists(&user.id);
    let known = {
        let m = ctx.model.lock().unwrap();
        m.users.get(&user.id).cloned()
    };
    let known = match known {
        Some(k) => Some(k),
        None => ctx
            .store
            .lock()
            .unwrap()
            .users(std::slice::from_ref(&user.id))?
            .pop(),
    };
    let Some(known) = known else {
        return Ok(false);
    };
    ctx.user_lookup.changed_live(&user.id);
    ctx.update_users(vec![merge_user(known, user)])
}

/// `known` with what `event` carries. A whole user (it has a handle) sets the names too; the
/// other fields change only when sent. A new status without an expiration never ends.
fn merge_user(known: slack_store::UserRecord, event: slack_api::User) -> slack_store::UserRecord {
    let mut u = known;
    let status_sent = event.status_text.is_some() || event.status_emoji.is_some();
    if !event.name.is_empty() {
        u.name = event.name;
        u.real_name = event.real_name.unwrap_or_default();
        u.display_name = event.display_name.unwrap_or_default();
        u.is_bot = event.is_bot;
        u.deleted = event.deleted;
    } else {
        u.real_name = event.real_name.unwrap_or(u.real_name);
        u.display_name = event.display_name.unwrap_or(u.display_name);
    }
    let set = |old: &mut Option<String>, new: Option<String>| {
        if new.is_some() {
            *old = new;
        }
    };
    // A new small picture without a large one beside it must not keep the old large one.
    let new_avatar = event.avatar_url.map(crate::sync::drop_token);
    if new_avatar.is_some() && new_avatar != u.avatar_url && event.image_192.is_none() {
        u.image_192 = None;
    }
    set(&mut u.avatar_url, new_avatar);
    set(&mut u.title, event.title);
    set(&mut u.tz, event.tz);
    set(&mut u.status_text, event.status_text);
    set(&mut u.status_emoji, event.status_emoji);
    set(
        &mut u.image_192,
        event.image_192.map(crate::sync::drop_token),
    );
    u.tz_offset = event.tz_offset.or(u.tz_offset);
    u.status_expiration = match (event.status_expiration, status_sent) {
        (Some(e), _) => Some(e),
        (None, true) => Some(0),
        (None, false) => u.status_expiration,
    };
    u
}

/// `channel_sort` sets the sort (P2). A mute pref's list replaces that pref's muted set, the
/// other pref's stays (#14). A notification pref replaces what it holds (D9). A change of ours
/// on its way stays over it.
fn on_pref<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    name: &str,
    value: &serde_json::Value,
) -> Result<bool, SyncError> {
    let one = serde_json::Map::from_iter([(name.to_owned(), value.clone())]);
    let changed = {
        let mut m = ctx.model.lock().unwrap();
        let now = m.changes.now();
        m.take_prefs(&one, now)
    };
    if changed {
        crate::sync::store_shown(ctx)?;
        crate::sync::name_vips(ctx);
    }
    Ok(changed)
}

fn store_convs<S>(
    ctx: &Ctx<S>,
    convs: Vec<slack_store::ConversationRecord>,
) -> Result<bool, SyncError> {
    if convs.is_empty() {
        return Ok(false);
    }
    ctx.store.lock().unwrap().put_conversations(&convs)?;
    Ok(true)
}

/// A reaction added or taken back; your own echo counts once.
fn on_reaction<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    ts: &str,
    name: &str,
    user: &str,
    add: bool,
) -> Result<bool, SyncError> {
    let mut updated: Option<MessageRecord> = None;
    let mut m = ctx.model.lock().unwrap();
    let own = m.self_id.as_deref() == Some(user);
    let me = m.self_id.clone();
    let mut to_me = false;
    let emoji = m.emoji.clone();
    let turn = ReactionOf {
        channel: channel.into(),
        ts: ts.into(),
        name: send_name(name, &emoji),
    };
    // A change of yours on its way shows until its answer.
    if own && m.turns.reactions.heard(&turn, add) {
        return Ok(false);
    }
    m.update(channel, ts, |r| {
        let local = spelled(&r.reactions, name, user, &emoji);
        let name = local.as_str();
        let listed = r
            .reactions
            .iter()
            .any(|x| x.name == name && x.users.iter().any(|u| u == user));
        // The echo of your own change, already applied.
        if own && listed == add {
            return;
        }
        toggle(&mut r.reactions, name, user, add);
        to_me = add && !own && me.is_some() && r.user == me;
        updated = Some(r.clone());
    });
    let updated = updated.map(|r| m.cached(r));
    drop(m);
    // Someone reacted to your message: a new Activity item (#32).
    if to_me {
        refresh_activity_badge(ctx);
    }
    let Some(rec) = updated else {
        return Ok(false);
    };
    ctx.store_loaded(rec)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    /// A photo change that carries only the new `image_72` drops the old `image_192`;
    /// an event without pictures keeps both.
    #[test]
    fn a_changed_small_picture_drops_the_old_large_one() {
        let known = slack_store::UserRecord {
            id: "U1".into(),
            avatar_url: Some("https://a/old_72.png".into()),
            image_192: Some("https://a/old_192.png".into()),
            ..Default::default()
        };
        let changed = slack_api::User {
            id: "U1".into(),
            avatar_url: Some("https://a/new_72.png".into()),
            ..Default::default()
        };
        let u = super::merge_user(known.clone(), changed);
        assert_eq!(u.avatar_url.as_deref(), Some("https://a/new_72.png"));
        assert_eq!(u.image_192, None);
        let bare = slack_api::User {
            id: "U1".into(),
            ..Default::default()
        };
        assert_eq!(super::merge_user(known.clone(), bare), known);
    }

    use crate::demo;
    use crate::model::{Model, insert_sorted};
    use slack_store::Store;
    use std::time::Instant;

    /// Cost of one publish with the 10,000-message firehose open and one new message, after
    /// the first full build. Run with
    /// `cargo test -p slack-core --release view_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn view_cost_with_firehose_open() {
        let data = demo::build();
        let store = Store::open_in_memory().unwrap();
        demo::fill(&store, &data).unwrap();
        let mut m = Model {
            convs: store.conversations().unwrap(),
            ..Model::default()
        };
        for u in data.users.iter() {
            m.users.insert(u.id.clone(), u.clone());
        }
        let msgs = store.latest_messages(demo::FIREHOSE, usize::MAX).unwrap();
        let n = msgs.len();
        let mut last = msgs.last().unwrap().clone();
        m.open(demo::FIREHOSE.into(), msgs, false);
        let start = Instant::now();
        let _ = m.view(chrono_tz::UTC);
        println!("first view with {n} messages: {:?}", start.elapsed());
        let runs = 20u32;
        let mut spent = std::time::Duration::ZERO;
        for i in 0..runs {
            let (secs, _) = last.ts.split_once('.').unwrap();
            last.ts = format!("{}.000100", secs.parse::<i64>().unwrap() + 60);
            last.text = format!("new message {i} with <@{}>", data.users[0].id);
            insert_sorted(&mut m.open.messages, last.clone());
            let start = Instant::now();
            std::hint::black_box(m.view(chrono_tz::UTC));
            spent += start.elapsed();
        }
        println!(
            "view with {n} messages and one new: {:?} per publish",
            spent / runs
        );
    }
}
