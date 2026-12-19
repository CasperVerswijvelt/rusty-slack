//! Realtime events: the gateway's stream applied to model, store and view (D5, D7, D8,
//! D21, D33).

use crate::model::{Model, Names, insert_sorted};
use crate::mrkdwn::NameLookup;
use crate::notify::{Notification, NotifyCtx, should_notify};
use crate::source::SlackSource;
use crate::sync::{
    Ctx, SyncError, authors, conv_record, fetch_history, fetch_thread, fetch_users, records,
    refresh_activity_badge, sync, sync_fresh, toggle, user_record,
};
use crate::{presence, typing};
use slack_api::{Event, Gateway, GatewayEvent, GatewaySender};
use slack_store::{ConversationKind, MessageRecord};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

/// How long the connection may be down before the "Connecting to Slack" banner shows (D21).
const BANNER_DELAY: Duration = Duration::from_secs(3);
/// Messages for a conversation the sidebar lacks ask for a sync at most this often, per id.
const UNKNOWN_SYNC_EVERY: Duration = Duration::from_secs(180);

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
            {
                let mut m = ctx.model.lock().unwrap();
                m.connected = true;
                m.link_gen += 1;
                m.connecting_banner = false;
                // A new connection subscribes afresh.
                m.presence_sub = None;
            }
            presence::subscribe(ctx);
            tokio::spawn(catch_up(ctx.clone()));
            true
        }
        GatewayEvent::Disconnected { .. } => {
            // Retries while down keep the first timer.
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
        m.link_gen += 1;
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

/// After every (re)connect: counts, the open conversation's latest page (merged, D29) and the
/// open thread, so no gap from the time offline stays (D5).
async fn catch_up<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let since = ctx.model.lock().unwrap().reads.generation;
    let counts = match ctx.source.counts().await {
        Ok(c) => c,
        Err(e) => return ctx.fail(e.into()),
    };
    let changed = ctx.model.lock().unwrap().apply_counts(&counts, since);
    if let Err(e) = ctx.store.lock().unwrap().put_conversations(&changed) {
        return ctx.fail(e.into());
    }
    ctx.publish();
    let (selected, thread) = {
        let m = ctx.model.lock().unwrap();
        let thread = m
            .thread
            .as_ref()
            .map(|t| (t.channel.clone(), t.root_ts.clone()));
        (m.selected.clone(), thread)
    };
    if let Some(id) = selected
        && fetch_history(&ctx, id).await
    {
        sync(ctx.clone(), false).await;
    }
    if let Some((channel, root)) = thread {
        match fetch_thread(&ctx, &channel, &root).await {
            Ok(()) => ctx.publish(),
            Err(e) => ctx.fail(e),
        }
    }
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
            let removed = ctx.model.lock().unwrap().remove(&channel, &ts).is_some();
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
                rec
            };
            store_convs(ctx, vec![rec])
        }
        Event::Left { channel } => {
            let (left, convs) = {
                let mut m = ctx.model.lock().unwrap();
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
        Event::PresenceChange { users, presence } => Ok(presence::set(
            &mut ctx.model.lock().unwrap(),
            &users,
            presence,
        )),
        Event::ManualPresenceChange { presence } => {
            Ok(presence::set_self(&mut ctx.model.lock().unwrap(), presence))
        }
        Event::UserTyping {
            channel,
            user,
            thread_ts,
        } => Ok(typing::typing_in(ctx, channel, user, thread_ts)),
        Event::PrefChange { name, value } => on_pref(ctx, &name, &value),
        // Sync lists the new conversation and its people, as for an unknown one.
        Event::ImCreated { channel, .. } | Event::MpimJoined { channel } => {
            let shown = ctx.model.lock().unwrap().hidden.remove(&channel);
            tokio::spawn(sync_fresh(ctx.clone()));
            Ok(shown)
        }
        Event::ImOpen { channel, .. } => {
            let (shown, known) = {
                let mut m = ctx.model.lock().unwrap();
                let known = m.convs.iter().any(|c| c.id == channel);
                (m.hidden.remove(&channel), known)
            };
            if !known {
                tokio::spawn(sync_fresh(ctx.clone()));
            }
            Ok(shown)
        }
        Event::ImClose { channel } | Event::MpimClose { channel } => {
            let mut m = ctx.model.lock().unwrap();
            m.hidden_gen += 1;
            Ok(m.hidden.insert(channel))
        }
        Event::UserChange(user) => on_user_change(ctx, user_record(user)),
        Event::ThreadMarked {
            channel,
            thread_ts,
            last_read,
        } => {
            // Its Activity item is read or unread now too (#32).
            refresh_activity_badge(ctx);
            Ok(ctx.model.lock().unwrap().views.thread_marked(
                &channel,
                &thread_ts,
                last_read.as_deref(),
            ))
        }
        Event::SavedAdded(r) | Event::SavedUpdated(r) => {
            Ok(crate::sync::on_saved_event(ctx, r, false))
        }
        Event::SavedDeleted(r) => Ok(crate::sync::on_saved_event(ctx, r, true)),
        // Section events go to `realtime_sections`.
        Event::SectionUpserted { .. }
        | Event::SectionDeleted { .. }
        | Event::SectionChannelsUpserted { .. }
        | Event::SectionChannelsRemoved { .. }
        | Event::Unknown => Ok(false),
    }
}

/// A user's profile changed (#2). Only users this client already knows (in memory or
/// cached) are written: the cache does not fill with the whole workspace. A user without a
/// handle is a partial object and would blank the cached names, so it is dropped.
fn on_user_change<S>(ctx: &Ctx<S>, user: slack_store::UserRecord) -> Result<bool, SyncError> {
    if user.name.is_empty() {
        return Ok(false);
    }
    let known = ctx.model.lock().unwrap().users.contains_key(&user.id)
        || !ctx
            .store
            .lock()
            .unwrap()
            .users(std::slice::from_ref(&user.id))?
            .is_empty();
    if !known {
        return Ok(false);
    }
    ctx.user_refresh.changed_live(&user.id);
    ctx.update_users(vec![user])
}

/// `channel_sort` sets the sort. A mute pref's list replaces that pref's muted set, the
/// other pref's stays (#14).
fn on_pref<S>(ctx: &Ctx<S>, name: &str, value: &serde_json::Value) -> Result<bool, SyncError> {
    if let Some(r) = crate::realtime_sections::on_sort_pref(ctx, name, value) {
        return r;
    }
    let Some(ids) = slack_api::muted_in_pref(name, value) else {
        return Ok(false);
    };
    let all = {
        let mut m = ctx.model.lock().unwrap();
        m.mute_gen += 1;
        m.muted.insert(name.to_owned(), ids.into_iter().collect());
        m.muted_ids()
    };
    ctx.store.lock().unwrap().replace_muted(&all)?;
    Ok(true)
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

/// A new message, thread reply or broadcast. Your own echo is shown once (D33).
fn on_message<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    message: slack_api::Message,
) -> Result<bool, SyncError> {
    let Some(rec) = records(channel, vec![message]).pop() else {
        return Ok(false);
    };
    let (to_store, conv, unknown, note, mentioned) = {
        let mut m = ctx.model.lock().unwrap();
        // A closed DM shows again with its next message.
        m.hidden.remove(channel);
        if !m.convs.iter().any(|c| c.id == channel) {
            // A conversation the sidebar lacks (a new DM): it still notifies, and sync lists
            // it when Slack does.
            let note = notification(&mut m, &rec, ctx.source.demo_live());
            let now = tokio::time::Instant::now();
            m.unknown_synced
                .retain(|_, at| now.duration_since(*at) < UNKNOWN_SYNC_EVERY);
            if !m.unknown_synced.contains_key(channel) {
                m.unknown_synced.insert(channel.to_string(), now);
                drop(m);
                tokio::spawn(sync(ctx.clone(), false));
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
            m.echoed(&rec);
        }
        m.arrived(&rec);
        m.preview_arrived(&rec);
        typing::message_from(&mut m, channel, rec.user.as_deref());
        let note = notification(&mut m, &rec, ctx.source.demo_live());
        let root = rec.thread_ts.clone().filter(|t| *t != rec.ts);
        let in_channel = root.is_none() || rec.subtype.as_deref() == Some("thread_broadcast");
        let at_latest = m.at_latest(channel);
        let mut to_store = vec![rec.clone()];
        if in_channel && m.shows_latest(channel) {
            insert_sorted(&mut m.messages, rec.clone());
        }
        if let Some(root) = &root {
            if let Some(t) = m.thread.as_mut().filter(|t| t.is(channel, root)) {
                insert_sorted(&mut t.messages, rec.clone());
            }
            to_store.extend(m.reply_added(channel, root, &rec.ts));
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
        store.put_messages(channel, &to_store)?;
        if let Some(conv) = &conv {
            store.put_conversations(std::slice::from_ref(conv))?;
        }
    }
    if !unknown.is_empty() {
        tokio::spawn(fetch_authors(ctx.clone(), unknown));
    }
    Ok(true)
}

/// Demo live events notify at most this often.
const DEMO_NOTIFY_EVERY: Duration = Duration::from_secs(30);

/// How many seen messages are remembered, so a redelivered one does not notify.
const NOTIFIED_KEPT: usize = 256;

/// The notification for a new message, if it earns one. The demo's live events only notify
/// while the window is unfocused, once per [`DEMO_NOTIFY_EVERY`].
fn notification(m: &mut Model, rec: &MessageRecord, demo: bool) -> Option<Notification> {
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
    let me = m.self_id.as_deref()?;
    let names = Names::new(&m.users, &m.convs, &m.emoji, Some(me));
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
        focused: !m.unfocused,
        open: m.shown_conversation(),
        conv,
        muted: m.is_muted(&rec.channel),
        names: &names,
    };
    let note = should_notify(rec, &ctx)?;
    if demo {
        let now = tokio::time::Instant::now();
        let recent = m
            .demo_notified
            .is_some_and(|t| now.duration_since(t) < DEMO_NOTIFY_EVERY);
        if !m.unfocused || recent {
            return None;
        }
        m.demo_notified = Some(now);
    }
    Some(note)
}

/// A stand-in for a conversation the sidebar does not list yet, from its id prefix: `D` is a
/// DM, `G` a group DM, anything else a channel. A DM is named for its author.
fn unknown_conversation(rec: &MessageRecord, names: &Names) -> slack_store::ConversationRecord {
    use slack_store::ConversationKind as K;
    let author = rec
        .user
        .as_deref()
        .and_then(|u| names.user(u))
        .or_else(|| rec.author_name.clone())
        .unwrap_or_else(|| "Someone".into());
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

/// Names the authors of live messages that neither the model nor the cache knows.
pub(crate) async fn fetch_authors<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, ids: Vec<String>) {
    let r = async {
        let missing = ctx.known_users(ids.into_iter().collect())?;
        let fetched = fetch_users(&ctx.source, missing).await?;
        ctx.add_users(fetched)
    }
    .await;
    match r {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

/// An edit, or a thread parent whose replies changed: the loaded copies take the new version.
fn on_changed<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    message: slack_api::Message,
) -> Result<bool, SyncError> {
    // `message_replied` carries a parent without a `files` key: keep the known files.
    // A present list replaces them, also when empty (the last file was deleted).
    let has_files = message.files.is_some();
    let Some(new) = records(channel, vec![message]).pop() else {
        return Ok(false);
    };
    let mut updated: Option<MessageRecord> = None;
    ctx.model.lock().unwrap().update(channel, &new.ts, |r| {
        if !new.text.is_empty() {
            r.text = new.text.clone();
        }
        r.edited = new.edited || r.edited && new.text.is_empty();
        r.reply_count = new.reply_count;
        if new.latest_reply.is_some() {
            r.latest_reply = new.latest_reply.clone();
        }
        if new.thread_ts.is_some() {
            r.thread_ts = new.thread_ts.clone();
        }
        if new.user.is_some() {
            r.user = new.user.clone();
        }
        // Reactions come as their own events; a version without them keeps the known ones.
        if !new.reactions.is_empty() {
            r.reactions = new.reactions.clone();
        }
        if has_files {
            r.files = new.files.clone();
        }
        updated = Some(r.clone());
    });
    let Some(rec) = updated else {
        return Ok(false);
    };
    ctx.store.lock().unwrap().put_messages(channel, &[rec])?;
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
    m.update(channel, ts, |r| {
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
    drop(m);
    // Someone reacted to your message: a new Activity item (#32).
    if to_me {
        refresh_activity_badge(ctx);
    }
    let Some(rec) = updated else {
        return Ok(false);
    };
    ctx.store.lock().unwrap().put_messages(channel, &[rec])?;
    Ok(true)
}

#[cfg(test)]
mod tests {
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
            insert_sorted(&mut m.messages, last.clone());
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
