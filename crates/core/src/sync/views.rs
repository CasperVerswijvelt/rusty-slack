//! View commands and their fetches: Unreads (D10), Threads (D9) and DM previews. What these
//! fetch stays in memory, never in the cache (P5).

use super::Command;
use super::channel_admin::refusal;
use super::serve::{Ctx, SyncError, open_recorded, open_thread_pane, user_message};
use super::users::{authors, fetch_users, records};
use super::writes::mark;
use crate::model::Model;
use crate::nav::NavTarget;
use crate::search_state;
use crate::source::SlackSource;
use crate::view::ts_num;
use crate::views::{DraftsTab, FetchedFor, UNREAD_MESSAGES, ViewKind, ViewStatus, thread_entry};
use slack_api::ThreadCounts;
use slack_store::ConversationKind;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::task::JoinSet;

/// Fetches a view runs at once.
const VIEW_FETCHES: usize = 4;
/// Threads per `subscriptions.thread.getView` page.
const THREADS_PAGE: u32 = 20;
/// DMs whose preview is fetched when the cache has none, newest first.
const PREVIEW_FETCHES: usize = 30;

/// The view commands; others are not sent here.
pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::OpenView(kind) => {
            {
                let mut m = ctx.model.lock().unwrap();
                // Recorded with the side list it shows beside (D21).
                let (target, side) = match (kind, m.selected.clone()) {
                    (ViewKind::Home, Some(id)) => (NavTarget::Conversation(id), None),
                    (ViewKind::Home, None) => (NavTarget::View(kind), None),
                    (k, _) if k.is_side_list() => (NavTarget::View(k), Some(k)),
                    (k, _) => (NavTarget::View(k), m.views.side),
                };
                // Home over nothing selected and no list shows nothing new: no step.
                let idle = kind == ViewKind::Home
                    && m.selected.is_none()
                    && m.views.shown.is_none()
                    && m.views.side.is_none();
                if !idle {
                    let place = m.place(target, side);
                    m.history.push_place(place);
                }
            }
            show(ctx, kind);
        }
        Command::MarkGroupRead { channel } => mark_group(ctx, channel),
        Command::LoadMoreThreads => load_more(ctx),
        Command::OpenThreadFromView { channel, ts } => open_from_view(ctx, channel, ts),
        _ => {}
    }
}

/// Hides the shown pane view, if any: the selected conversation shows again. A side list
/// stays (D21).
pub(super) fn close(m: &mut Model) {
    if m.views.shown.take().is_some() {
        m.views.touch();
    }
}

/// Shows side list `side` (`None`: the channel sidebar), as a step back or forward does: the
/// list loads again when it changes.
pub(super) fn restore_side<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, side: Option<ViewKind>) {
    {
        let mut m = ctx.model.lock().unwrap();
        if m.views.side == side {
            return;
        }
        m.views.side = side;
        m.views.touch();
    }
    if let Some(kind) = side {
        start(ctx, kind);
    }
}

/// Shows `kind` without recording it, and starts its loads. `Home` shows the channel sidebar
/// and the selected conversation; a side list replaces the channel sidebar and closes a pane
/// view; a pane view covers the conversation and keeps the side list (D21). Closes the search,
/// as opening a conversation does.
pub(super) fn show<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, kind: ViewKind) {
    {
        let mut m = ctx.model.lock().unwrap();
        if kind == ViewKind::Home {
            if m.search.is_some() {
                search_state::close(&mut m);
            }
            close(&mut m);
            if m.views.side.take().is_some() {
                m.views.touch();
            }
        } else {
            if m.search.is_some() {
                search_state::close(&mut m);
            }
            if kind.is_drafts() {
                m.views.drafts_tab = Some(kind);
            }
            if kind.is_side_list() {
                close(&mut m);
                m.views.side = Some(kind);
            } else {
                m.views.shown = Some(kind);
                // The hidden conversation is not seen: no mark waits for it.
                m.pending_mark = None;
                m.open_mark = None;
                m.viewed = None;
            }
            m.views.touch();
        }
    }
    start(ctx, kind);
    ctx.publish();
}

/// Starts the loads of view `kind`.
fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, kind: ViewKind) {
    match kind {
        ViewKind::Unreads => start_unreads(ctx),
        ViewKind::Threads => start_threads(ctx),
        ViewKind::Dms => start_previews(ctx),
        ViewKind::Activity(filter) => super::activity::start(ctx, filter),
        ViewKind::Later(tab) => super::later::start(ctx, tab),
        ViewKind::Files => super::files::start(ctx),
        ViewKind::Scheduled => super::scheduled::start(ctx),
        ViewKind::People => super::people::start(ctx),
        ViewKind::Drafts(DraftsTab::Drafts) => super::sent::name_mentioned(ctx),
        ViewKind::Drafts(DraftsTab::Sent) => super::sent::start(ctx),
        ViewKind::Home => {}
    }
}

/// [`Command::JumpToMessage`]: records `channel`, leaves any pane view and opens the message.
pub(super) fn jump_to<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    thread_ts: Option<String>,
) {
    {
        let mut m = ctx.model.lock().unwrap();
        m.record(NavTarget::Conversation(channel.clone()));
        close(&mut m);
    }
    crate::window::jump(ctx, channel, ts, thread_ts)
}

/// Runs `job` for each item, at most [`VIEW_FETCHES`] at once.
async fn limited<T, F, Fut>(items: Vec<T>, job: F)
where
    F: Fn(T) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    let mut items = items.into_iter();
    let mut set = JoinSet::new();
    loop {
        while set.len() < VIEW_FETCHES {
            let Some(item) = items.next() else { break };
            set.spawn(job(item));
        }
        if set.join_next().await.is_none() {
            return;
        }
    }
}

/// Loads the authors of `recs` the model lacks: from the cache, else from Slack.
async fn need_authors<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    recs: &[slack_store::MessageRecord],
) -> Result<(), SyncError> {
    let missing = ctx.known_users(authors(recs))?;
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)
}

/// Publishes after a view fetch; a session that ended signs out.
pub(super) fn after<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, err: Option<SyncError>) {
    match err {
        Some(e @ SyncError::Api(slack_api::Error::InvalidAuth)) => ctx.fail(e),
        _ => ctx.publish(),
    }
}

/// The groups an Unreads load still has to fetch, each with what it fetches for.
pub(super) struct UnreadLoad {
    seq: u64,
    jobs: Vec<(String, FetchedFor)>,
}

/// Chooses the groups of the Unreads view. With `keep`, one chosen before stays as loaded, and
/// is fetched again only when its conversation moved since.
pub(super) fn regroup(m: &mut Model, keep: bool) -> UnreadLoad {
    let mut groups = m.unread_groups();
    let mut old = std::mem::take(&mut m.views.unreads);
    let mut jobs = Vec::new();
    for g in &mut groups {
        let conv = m.convs.iter().find(|c| c.id == g.channel);
        let now = conv.map_or((None, None), |c| (c.last_read.clone(), c.latest_ts.clone()));
        if keep && let Some(i) = old.iter().position(|o| o.channel == g.channel) {
            let kept = old.swap_remove(i);
            if kept.state == ViewStatus::Ready {
                (g.state, g.msgs, g.more, g.fetched) =
                    (kept.state, kept.msgs, kept.more, kept.fetched);
            }
        }
        if g.fetched.as_ref() != Some(&now) {
            jobs.push((g.channel.clone(), now));
        }
    }
    m.views.unreads = groups;
    m.views.unreads_seq += 1;
    m.views.touch();
    UnreadLoad {
        seq: m.views.unreads_seq,
        jobs,
    }
}

pub(super) fn fetch_unreads<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, load: UnreadLoad) {
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let seq = load.seq;
        let job = |(channel, now)| unread_group(ctx.clone(), seq, channel, now);
        limited(load.jobs, job).await;
    });
}

fn start_unreads<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let load = regroup(&mut ctx.model.lock().unwrap(), false);
    fetch_unreads(ctx, load);
}

/// Fetches the messages of one Unreads group after its read cursor, the first of `fetched`.
async fn unread_group<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    seq: u64,
    channel: String,
    fetched: FetchedFor,
) {
    // A newer choice replaced the groups while this one waited its turn.
    if ctx.model.lock().unwrap().views.unreads_seq != seq {
        return;
    }
    let oldest = fetched.0.clone();
    let r = async {
        let page = ctx
            .source
            .history_range(
                &channel,
                oldest.as_deref(),
                None,
                false,
                UNREAD_MESSAGES as u32,
            )
            .await?;
        let mut more = page.has_more;
        ctx.model
            .lock()
            .unwrap()
            .follows
            .seen(&channel, &page.messages);
        let mut recs = records(&channel, page.messages);
        // The first after the cursor, or the newest without one.
        if recs.len() > UNREAD_MESSAGES {
            more = true;
            match oldest {
                Some(_) => recs.truncate(UNREAD_MESSAGES),
                None => drop(recs.drain(..recs.len() - UNREAD_MESSAGES)),
            }
        }
        need_authors(&ctx, &recs).await?;
        Ok::<_, SyncError>((recs, more))
    }
    .await;
    let err = {
        let mut m = ctx.model.lock().unwrap();
        if m.views.unreads_seq != seq {
            return;
        }
        let Some(g) = m.views.unreads.iter_mut().find(|g| g.channel == channel) else {
            return;
        };
        let err = match r {
            Ok((recs, more)) => {
                g.msgs.set(recs);
                g.more = more;
                g.state = ViewStatus::Ready;
                g.fetched = Some(fetched);
                None
            }
            Err(e) => {
                // What an earlier load got stays shown.
                if g.state != ViewStatus::Ready {
                    g.state = ViewStatus::Error(user_message(&e));
                }
                Some(e)
            }
        };
        m.views.touch();
        err
    };
    after(&ctx, err);
}

/// [`Command::MarkGroupRead`]: marks its conversation read up to the newest of its messages and
/// Slack's latest. The group hides while the conversation is read; with nothing to mark it
/// goes.
fn mark_group<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    let ts = {
        let mut m = ctx.model.lock().unwrap();
        let shown = m
            .views
            .unreads
            .iter()
            .find(|g| g.channel == channel)
            .and_then(|g| g.msgs.last().map(|r| r.ts.clone()));
        m.drop_mark(&channel);
        m.reads.held.remove(&channel);
        let ts = m.read_target(&channel, shown);
        if ts.is_none() {
            m.views.unreads.retain(|g| g.channel != channel);
            m.views.touch();
        }
        ts
    };
    match ts {
        Some(ts) => mark(ctx, channel, ts),
        None => ctx.publish(),
    }
}

fn start_threads<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let t = &mut m.views.threads;
        t.seq += 1;
        t.loading_more = false;
        // Loaded items stay shown while the first page loads again.
        if t.items.is_empty() {
            t.state = ViewStatus::Loading;
        }
        t.seq
    };
    tokio::spawn(load_threads(ctx.clone(), seq, None));
}

/// [`Command::LoadMoreThreads`]: the next page, one at a time.
fn load_more<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let next = {
        let mut m = ctx.model.lock().unwrap();
        let t = &mut m.views.threads;
        if !t.has_more || t.loading_more || t.state != ViewStatus::Ready || t.cursor.is_none() {
            return;
        }
        t.loading_more = true;
        let next = (t.seq, t.cursor.clone());
        m.views.touch();
        next
    };
    ctx.publish();
    tokio::spawn(load_threads(ctx.clone(), next.0, next.1));
}

/// A followed thread's unread replies: `unread_replies` when Slack sends it, else the latest
/// replies newer than the thread's read cursor (real `getView` threads lack the key), so at
/// most the `latest_replies` count.
fn thread_unread(t: &slack_api::ThreadSummary) -> u32 {
    if let Some(unread) = &t.unread_replies {
        return unread.len() as u32;
    }
    let Some(read) = t.last_read.as_deref().map(ts_num) else {
        return 0;
    };
    let newer = t.latest_replies.iter().filter(|m| ts_num(&m.ts) > read);
    newer.count() as u32
}

fn thread_root(t: &slack_api::ThreadSummary) -> &str {
    t.root.thread_ts.as_deref().unwrap_or(&t.root.ts)
}

/// Reads the first page of followed threads once, so replies in older ones notify after a
/// restart. Only what you follow is taken; a failure is not retried.
pub(crate) fn load_follows<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    if ctx.follows_loaded.swap(true, Ordering::SeqCst) {
        return;
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let Ok(page) = ctx.source.threads_view(None, THREADS_PAGE).await else {
            return;
        };
        let mut m = ctx.model.lock().unwrap();
        for t in &page.threads {
            m.follows.listed(&t.channel, thread_root(t), t.subscribed);
        }
    });
}

/// One page of followed threads: the first (`cursor` `None`) replaces the list.
async fn load_threads<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    seq: u64,
    cursor: Option<String>,
) {
    let r = async {
        let page = ctx
            .source
            .threads_view(cursor.as_deref(), THREADS_PAGE)
            .await?;
        let next = page
            .threads
            .last()
            .and_then(|t| t.root.latest_reply.clone());
        {
            let mut m = ctx.model.lock().unwrap();
            for t in &page.threads {
                m.follows.fetched(&t.channel, thread_root(t), t.subscribed);
            }
        }
        let mut all = Vec::new();
        let entries: Vec<_> = page
            .threads
            .into_iter()
            .filter_map(|t| {
                let unread = thread_unread(&t);
                let root = records(&t.channel, vec![t.root]).pop()?;
                let latest = root.latest_reply.clone();
                let replies = records(&t.channel, t.latest_replies);
                all.push(root.clone());
                all.extend(replies.iter().cloned());
                Some(thread_entry(t.channel, root, replies, latest, unread))
            })
            .collect();
        need_authors(&ctx, &all).await?;
        Ok::<_, SyncError>((entries, page.has_more, next))
    }
    .await;
    let err = {
        let mut m = ctx.model.lock().unwrap();
        let t = &mut m.views.threads;
        if t.seq != seq {
            return;
        }
        t.loading_more = false;
        let err = match r {
            Ok((entries, has_more, next)) => {
                if cursor.is_none() {
                    t.items.clear();
                }
                t.add(entries);
                t.has_more = has_more && next.is_some();
                t.cursor = next;
                t.state = ViewStatus::Ready;
                None
            }
            Err(e) => {
                if cursor.is_none() {
                    t.state = ViewStatus::Error(user_message(&e));
                }
                Some(e)
            }
        };
        let unread = t.items.iter().any(|i| i.unread > 0);
        refresh_thread_counts(&mut m, unread);
        m.views.touch();
        err
    };
    after(&ctx, err);
}

/// The Threads row is bold while a loaded thread is unread.
fn refresh_thread_counts(m: &mut Model, unread: bool) {
    let counts = m.views.thread_counts;
    m.views.set_thread_counts(ThreadCounts {
        has_unreads: unread,
        ..counts
    });
}

/// [`Command::OpenThreadFromView`]: opens the conversation and the thread, and marks the
/// thread read when the last page called it unread.
fn open_from_view<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    if !open_recorded(ctx, channel.clone()) {
        return;
    }
    open_thread_pane(ctx, channel.clone(), ts.clone());
    let marked = {
        let mut m = ctx.model.lock().unwrap();
        let entry = m
            .views
            .threads
            .items
            .iter_mut()
            .find(|e| e.channel == channel && e.root_ts == ts && e.unread > 0);
        let marked = entry.map(|e| (e.latest.clone(), std::mem::take(&mut e.unread)));
        if marked.is_some() {
            let unread = m.views.threads.items.iter().any(|i| i.unread > 0);
            refresh_thread_counts(&mut m, unread);
            m.views.touch();
        }
        marked
    };
    let Some((latest, before)) = marked else {
        return;
    };
    ctx.withdraw(|n| n.thread_read(&channel, &ts, Some(&latest)));
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = ctx.source.thread_mark(&channel, &ts, &latest, true).await;
        let Err(e) = r else { return };
        {
            let mut m = ctx.model.lock().unwrap();
            if let Some(e) = m
                .views
                .threads
                .items
                .iter_mut()
                .find(|e| e.channel == channel && e.root_ts == ts && e.unread == 0)
            {
                e.unread = before;
                refresh_thread_counts(&mut m, true);
                m.views.touch();
            }
        }
        let other = "Couldn't mark the thread as read. Try again.";
        let text = refusal(&e, "mark this as read", other);
        ctx.write_failed(e, Some(&text));
    });
}

/// DM previews: the cache's last message on every open, then once per run a one-message
/// fetch for the newest DMs the cache has none for.
fn start_previews<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let ids: Vec<String> = {
        let m = ctx.model.lock().unwrap();
        let mut dms: Vec<_> = m
            .convs
            .iter()
            .filter(|c| c.kind != ConversationKind::Channel && !m.closed.contains(&c.id))
            .collect();
        dms.sort_by_key(|c| std::cmp::Reverse(c.latest_ts.as_deref().map(ts_num)));
        dms.into_iter().map(|c| c.id.clone()).collect()
    };
    let cached: Vec<_> = {
        let store = ctx.store.lock().unwrap();
        ids.iter()
            .filter_map(|id| store.latest_messages(id, 1).ok()?.pop())
            .collect()
    };
    let fetch: Vec<String> = {
        let mut m = ctx.model.lock().unwrap();
        for rec in &cached {
            m.views.message_arrived(rec, true);
        }
        if m.views.previews_fetched {
            return;
        }
        m.views.previews_fetched = true;
        ids.into_iter()
            .take(PREVIEW_FETCHES)
            .filter(|id| !m.views.previews.contains_key(id))
            .collect()
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        limited(fetch, |id| preview(ctx.clone(), id)).await;
    });
}

/// The last message of DM `id`, for its preview; not cached.
async fn preview<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String) {
    let r = ctx.source.conversation_history(&id, 1, None).await;
    let err = match r {
        Ok(page) => {
            if let Some(rec) = records(&id, page.messages).pop() {
                ctx.model.lock().unwrap().views.message_arrived(&rec, true);
            }
            None
        }
        Err(e) => Some(SyncError::from(e)),
    };
    after(&ctx, err);
}
