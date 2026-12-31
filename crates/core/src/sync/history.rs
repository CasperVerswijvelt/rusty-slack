//! Opening a conversation or thread: history, older pages and replies.
//!
//! [`crate::Command::JumpToDate`]: The day chip's "Jump to" menu: shows `channel` from the first message at or after the
//! start of `target`'s local day (`now` and `tz` say which day that is), no highlight. With
//! none, the latest messages; [`JumpTarget::Beginning`] the oldest. Sets
//! [`crate::ConvView::day_scroll`] to the row the list scrolls to, once. A load that fails shows
//! the error and leaves the rows.

use super::full::sync;
use super::serve::{Ctx, SyncError};
use super::users::{authors, records};
use super::{HISTORY_LIMIT, Status, THREAD_CAP, THREAD_PAGE};
use crate::latest_pill::Counted;
use crate::left_off::LeftOff;
use crate::model::{Model, Thread, insert_sorted};
use crate::on_view;
use crate::source::SlackSource;
use crate::window;
use slack_store::{MessageRecord, Store};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Shows the cached rows of `id` at once, so the command after this one sees it selected.
/// False when the cache failed; [`refresh_channel`] then has nothing to do.
pub(super) fn show_cached<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) -> bool {
    let mut timer = None;
    let cached = (|| -> Result<(), SyncError> {
        // Open again: keep what is loaded and the divider, refetch only. A jumped window
        // goes back to the latest, unless the opening itself loaded it.
        {
            let m = ctx.model.lock().unwrap();
            let keep = !m.open.window.active || m.open.window.left_off == LeftOff::Window;
            if m.open.selected.as_deref() == Some(id) && keep {
                return Ok(());
            }
        }
        open_latest(ctx, id, |m, msgs, older| {
            m.open(id.to_owned(), msgs, older);
            // Another conversation closes the right pane (D38).
            m.close_right_pane();
            m.open_left_off();
            timer = m.wait_open_mark();
        })
    })();
    on_view::start_timer(ctx, timer);
    match cached {
        Ok(()) => ctx.publish(),
        Err(e) => {
            load_failed(ctx, id, None);
            ctx.fail(e);
            return false;
        }
    }
    true
}

/// Opens `id`: its cached rows, then what Slack has.
pub(super) async fn open_channel<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String) {
    if show_cached(&ctx, &id) {
        refresh_channel(ctx, id).await;
    }
}

/// Loads what an opened conversation shows from Slack.
pub(super) async fn refresh_channel<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String) {
    super::pins::on_open(&ctx, &id);
    super::bookmarks::on_open(&ctx, &id);
    super::details::on_open(&ctx, &id);
    super::dm_notice::on_open(&ctx);
    if fetch_history(&ctx, id).await {
        sync(ctx, false).await;
    }
}

/// Loads the cached latest messages of `id` and their known authors, then hands them to `open`
/// under the model lock. Shared by an open and a jump that ends.
fn open_latest<S>(
    ctx: &Ctx<S>,
    id: &str,
    open: impl FnOnce(&mut Model, Vec<MessageRecord>, bool),
) -> Result<(), SyncError> {
    let (msgs, older) = {
        let store = ctx.store.lock().unwrap();
        let msgs = store.latest_messages(id, HISTORY_LIMIT)?;
        let older = cached_before(&store, id, msgs.first())?;
        (msgs, older)
    };
    ctx.known_users(authors(&msgs))?;
    open(&mut ctx.model.lock().unwrap(), msgs, older);
    Ok(())
}

/// What a history request does to one window that shows its conversation.
struct Landing<S> {
    ctx: Arc<Ctx<S>>,
    jumped: bool,
    left_off: Option<String>,
    timer: Option<u64>,
}

impl<S> Landing<S> {
    fn begin(ctx: Arc<Ctx<S>>, id: &str) -> Self {
        let jumped = {
            let mut m = ctx.model.lock().unwrap();
            let jumped = m.jumped(id) || m.jump_loading(id);
            if !jumped {
                // A jump asked before this is off.
                m.bump_history(id);
            }
            jumped
        };
        Landing {
            ctx,
            jumped,
            left_off: None,
            timer: None,
        }
    }

    /// Merges page `recs` of request `fetch`. Returns the rows the cache must take.
    fn merge(
        &mut self,
        id: &str,
        fetch: u64,
        recs: Vec<MessageRecord>,
        has_more: bool,
        cached_older: bool,
    ) -> Vec<MessageRecord> {
        let mut m = self.ctx.model.lock().unwrap();
        // Too late: a newer request's answer is in, or a jump asked since showed its messages.
        let late = !m.may_land(fetch) || fetch < m.open.window.landed;
        // One that was jumped and has jumped to the latest since takes it: the page may hold
        // what that jump's did not.
        let jumped = self.jumped && !m.open.window.to_latest;
        if jumped || late || !m.shows_latest(id) {
            return Vec::new();
        }
        let arrived = m.arrivals(fetch, &recs);
        // The first page: what it brings was there as the conversation opened.
        if !m.open.window.latest_known {
            recs.iter().for_each(|r| m.open.counted.raise(&r.ts));
        }
        // Asked before the link came back: it may end before what was missed, or the target.
        let old = fetch <= m.link_fetch;
        m.caught_up(id, &recs, has_more, old);
        let joined = m.merge_latest(recs, has_more, cached_older, arrived);
        self.left_off = m.left_off_page(true);
        self.timer = if old { None } else { m.open_mark_page(true) };
        m.cached_all(joined)
    }

    /// Request `fetch` is over, however it ended. With no other on its way, a window that
    /// counts on it and got no rows stops waiting.
    fn settle(&self, id: &str, fetch: u64) {
        let mut m = self.ctx.model.lock().unwrap();
        let idle = fetch > m.open.opened_fetch && !m.fetching(id);
        let w = &m.open.window;
        // A jump has a wait of its own.
        let waits = !w.latest_known && !w.active;
        if idle && waits && m.open.selected.as_deref() == Some(id) {
            m.open.window.history_failed = true;
        }
    }

    /// Gives up on the page, unless the rows are in or another request may still bring them.
    fn failed(&self, id: &str) {
        let mut m = self.ctx.model.lock().unwrap();
        let waits = m.open.window.latest_known || m.fetching(id);
        if !waits && m.open.selected.as_deref() == Some(id) {
            m.left_off_page(false);
            m.open_mark_page(false);
        }
    }
}

/// Fetches the latest messages and their unknown authors, drops cached
/// messages Slack no longer has, then publishes. Every window that shows `id` takes the page.
/// Messages that arrive meanwhile stay (D29).
/// Dropped when the answer to a newer request of `id` is in already (#5). While `id` shows a
/// jumped window with newer messages, only the cache takes the page.
/// Returns true when the fetch worked but the last full sync did not: the caller should sync
/// again.
pub(crate) async fn fetch_history<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) -> bool {
    let r = fetch_history_in_pass(ctx, id, false, &mut Pass::default()).await;
    r.unwrap_or(false)
}

/// What failed in a pass over the open conversations.
#[derive(Default)]
pub(crate) struct Pass {
    /// A load failed: a later page does not say that all is well.
    failed: bool,
    /// One could not reach Slack: asking again may help.
    pub unreached: bool,
}

/// [`fetch_history`] as one of a pass over the open conversations. With `quiet_limit` a rate
/// limit is not reported but returns its `Retry-After`.
pub(crate) async fn fetch_history_in_pass<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    id: String,
    quiet_limit: bool,
    pass: &mut Pass,
) -> Result<bool, Duration> {
    let windows = ctx.showing(&id).into_iter();
    let mut windows: Vec<_> = windows.map(|w| Landing::begin(w, &id)).collect();
    let fetch = ctx.model.lock().unwrap().begin_fetch(&id, None);
    let r = async {
        let page = ctx
            .source
            .conversation_history(&id, HISTORY_LIMIT as u32, None)
            .await?;
        ctx.model.lock().unwrap().fetched(&id, &page.messages);
        let recs = records(&id, page.messages);
        let cached_older = {
            let mut m = ctx.model.lock().unwrap();
            if !m.may_land(fetch) {
                return Ok(false);
            }
            let arrived = m.cached_all(m.arrivals(fetch, &recs));
            let store = ctx.store.lock().unwrap();
            let cached_older = cache_latest(&store, &id, &recs, &arrived, page.has_more)?;
            m.landed(fetch);
            cached_older
        };
        ctx.know_users(authors(&recs)).await?;
        let page_from = recs.first().map(|m| m.ts.clone());
        let mut m = ctx.model.lock().unwrap();
        let resync = !ctx.sync_ok.load(Ordering::SeqCst);
        let hides = pass.failed || fetch < m.failed_fetch;
        if !resync && !hides && matches!(m.status, Status::Offline | Status::Error(_)) {
            m.status = Status::Ready;
        }
        drop(m);
        let pages = std::iter::repeat_n(recs, windows.len());
        for (w, recs) in windows.iter_mut().zip(pages) {
            let joined = w.merge(&id, fetch, recs, page.has_more, cached_older);
            // The cache now backs a window that reached the latest: it takes the window's rows.
            if let (Some(first), Some(to)) = (joined.first(), &page_from) {
                let from = first.ts.clone();
                let store = ctx.store.lock().unwrap();
                store.replace_range(&id, &joined, &from, to)?;
            }
        }
        Ok::<bool, SyncError>(resync)
    }
    .await;
    {
        let mut m = ctx.model.lock().unwrap();
        m.end_fetch(fetch);
        if r.as_ref()
            .is_err_and(|e| !quiet_limit || e.retry_after().is_none())
        {
            m.failed_fetch = m.failed_fetch.max(fetch);
        }
    }
    windows.iter().for_each(|w| w.settle(&id, fetch));
    match r {
        Ok(resync) => {
            ctx.publish();
            super::take_back::check(ctx, Some(&id));
            for w in windows {
                on_view::start_timer(&w.ctx, w.timer);
                if let Some(cursor) = w.left_off {
                    window::jump_after(&w.ctx, id.clone(), cursor, LeftOff::Window);
                }
            }
            Ok(resync)
        }
        Err(e) => match e.retry_after().filter(|_| quiet_limit) {
            Some(wait) => Err(wait),
            None => {
                pass.failed = true;
                pass.unreached |= e.unreached();
                windows.iter().for_each(|w| w.failed(&id));
                load_failed(ctx, &id, None);
                ctx.fail(e);
                Ok(false)
            }
        },
    }
}

/// The page before `oldest`, the oldest shown message: from Slack, else (offline) from the
/// cache. Prepended only while the shown rows still start there. `detached`: the rows were a
/// jumped window when the page was asked for, so it stays out of the cache.
pub(super) async fn load_older<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    id: String,
    oldest: String,
    detached: bool,
) {
    let r = older_page(&ctx, &id, &oldest, detached).await;
    {
        let mut m = ctx.model.lock().unwrap();
        if m.open.selected.as_deref() == Some(id.as_str()) {
            m.open.older.loading = false;
            m.open.older.answered += 1;
            m.open.older.failed = r.is_err();
        }
    }
    match r {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

async fn older_page<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    id: &str,
    oldest: &str,
    detached: bool,
) -> Result<(), SyncError> {
    let limit = HISTORY_LIMIT as u32;
    let page = match ctx
        .source
        .history_range(id, None, Some(oldest), false, limit)
        .await
    {
        Ok(page) => page,
        Err(e) => {
            // Show what the cache has; Slack is not asked again until the conversation reopens.
            let (recs, cached_older) = {
                let store = ctx.store.lock().unwrap();
                let recs = store.messages_before(id, oldest, HISTORY_LIMIT)?;
                let cached_older = cached_before(&store, id, recs.first())?;
                (recs, cached_older)
            };
            ctx.known_users(authors(&recs))?;
            let mut m = ctx.model.lock().unwrap();
            if m.open.selected.as_deref() == Some(id) {
                m.open.older.on_server = false;
                if m.prepend(oldest, recs) {
                    m.open.older.cached = cached_older;
                }
            }
            return Err(e.into());
        }
    };
    ctx.model.lock().unwrap().fetched(id, &page.messages);
    let recs = records(id, page.messages);
    let more = page.has_more && !recs.is_empty();
    // A jumped window is not joined to the cache: its pages stay out of it.
    let cached_older = if detached {
        false
    } else {
        let store = ctx.store.lock().unwrap();
        // Without more, the page reaches the start: nothing older stays cached.
        let from = recs.first().filter(|_| more).map_or("0", |m| m.ts.as_str());
        store.replace_range(id, &recs, from, oldest)?;
        more && cached_before(&store, id, recs.first())?
    };
    ctx.know_users(authors(&recs)).await?;
    let mut m = ctx.model.lock().unwrap();
    if m.open.selected.as_deref() == Some(id) && m.prepend(oldest, recs) {
        m.open.older.on_server = more;
        m.open.older.cached = cached_older;
        // Joined to the cache meanwhile: this page is not in it, so older ones stay out too.
        m.open.window.active |= detached;
    }
    Ok(())
}

/// Shows the cached thread, then fetches all of it (D31) and stores it (D30).
pub(crate) async fn open_thread<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    channel: String,
    ts: String,
    seq: u64,
) {
    let cached = (|| -> Result<bool, SyncError> {
        let msgs = ctx.store.lock().unwrap().thread_messages(&channel, &ts)?;
        ctx.known_users(authors(&msgs))?;
        let mut m = ctx.model.lock().unwrap();
        // A later open, of a thread or a profile, took the pane.
        if m.open.thread_seq != seq {
            return Ok(false);
        }
        // In one lock: no view has both, or neither on the way.
        if !m.open.is_extra() {
            m.full_profile.open = None;
        }
        // The newest reply known as it opens: the cache's, or what the parent says.
        let parent = m.find(&channel, &ts).and_then(|p| p.latest_reply.clone());
        let known = (msgs.last().map(|r| r.ts.as_str()))
            .into_iter()
            .chain(parent.as_deref());
        let counted = Counted::opened(m.seqs.next(), known);
        m.open.thread = Some(Thread {
            counted,
            channel: channel.clone(),
            root_ts: ts.clone(),
            messages: msgs.into(),
            complete: false,
        });
        Ok(true)
    })();
    match cached {
        Ok(true) => {}
        Ok(false) => return,
        Err(e) => {
            // The highlight of this open must not stay stuck.
            window::settle_thread(&mut ctx.model.lock().unwrap(), &channel, &ts, seq);
            load_failed(&ctx, &channel, Some(&ts));
            return ctx.fail(e);
        }
    }
    ctx.publish();
    // From a view its channel may never have been opened.
    if ctx.model.lock().unwrap().open.selected.as_ref() != Some(&channel) {
        super::details::on_open(&ctx, &channel);
    }
    let fetched = fetch_thread(&ctx, &channel, &ts).await;
    {
        let mut m = ctx.model.lock().unwrap();
        // Dropped for a later answer that still waits for its people: it may bring the reply
        // of a jump.
        let waits = fetched.is_ok() && m.open.thread.as_ref().is_some_and(|t| !t.complete);
        // The reply of a jump that the thread lacks, or a thread that went away, flashes nothing.
        if !waits {
            window::settle_thread(&mut m, &channel, &ts, seq);
        }
    }
    match fetched {
        Ok(()) => {
            ctx.publish();
            super::take_back::check(&ctx, Some(&channel));
        }
        Err(e) => {
            load_failed(&ctx, &channel, Some(&ts));
            thread_fetch_failed(&ctx, e)
        }
    }
}

/// Notes that conversation `id`, or its thread `ts`, failed to load.
fn load_failed<S>(ctx: &Ctx<S>, id: &str, ts: Option<&str>) {
    let mut m = ctx.model.lock().unwrap();
    let count = m.failed_load.as_ref().map_or(0, |f| f.1) + 1;
    m.failed_load = Some((crate::composer_key(id, ts), count));
}

/// Says why a thread could not be fetched. A deleted one is not an error of the workspace.
pub(crate) fn thread_fetch_failed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, e: SyncError) {
    match e {
        SyncError::Api(slack_api::Error::Slack { code }) if code == "thread_not_found" => {
            ctx.toast(window::MESSAGE_GONE, None);
            ctx.publish();
        }
        e => ctx.fail(e),
    }
}

/// Fetches all of thread `ts` (D31) for every window that shows it, and stores it (D30).
/// Replies that arrive meanwhile stay. Dropped when the answer to a newer request of the thread,
/// from any of them, is in already.
pub(crate) async fn fetch_thread<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
) -> Result<(), SyncError> {
    let fetch = ctx.model.lock().unwrap().begin_fetch(channel, Some(ts));
    let r = fetch_thread_inner(ctx, channel, ts, fetch).await;
    ctx.model.lock().unwrap().end_fetch(fetch);
    r
}

async fn fetch_thread_inner<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
    fetch: u64,
) -> Result<(), SyncError> {
    // Slack (confirmed live): with no bounds the first page is the parent and the newest
    // replies, each cursor goes older, and every page repeats the parent. `oldest` with a
    // cursor skips replies, so it is never sent.
    let mut msgs = Vec::new();
    let mut seen = HashSet::new();
    let mut replies = 0;
    let mut cursor: Option<String> = None;
    loop {
        let page = ctx
            .source
            .replies(channel, ts, THREAD_PAGE, cursor.as_deref())
            .await?;
        for m in page.messages {
            if seen.insert(m.ts.clone()) {
                replies += usize::from(m.ts != ts);
                msgs.push(m);
            }
        }
        match page.next_cursor {
            Some(next) if page.has_more && replies < THREAD_CAP => cursor = Some(next),
            _ => break,
        }
    }
    ctx.model.lock().unwrap().fetched(channel, &msgs);
    let mut recs = records(channel, msgs);
    // Over the cap: the newest replies stay, the oldest go.
    let mut over = replies.saturating_sub(THREAD_CAP);
    recs.retain(|m| {
        let drop = over > 0 && m.ts != ts;
        over -= usize::from(drop);
        !drop
    });
    {
        let mut m = ctx.model.lock().unwrap();
        if !m.may_land(fetch) {
            return Ok(());
        }
        let arrived = m.cached_all(m.arrivals(fetch, &recs));
        let all: Vec<_> = recs.iter().chain(&arrived).cloned().collect();
        // Every cached reply goes: a capped thread keeps no older replies with a gap before the
        // kept ones.
        let store = ctx.store.lock().unwrap();
        store.replace_thread(channel, ts, &all)?;
        m.landed(fetch);
    }
    ctx.know_users(authors(&recs)).await?;
    let mut m = ctx.model.lock().unwrap();
    if !m.may_land(fetch) {
        return Ok(());
    }
    let arrived = m.arrivals(fetch, &recs);
    m.listed_fetched(channel, ts, fetch, &recs);
    let threads = m.conversations_mut().filter_map(|c| c.thread.as_mut());
    let threads: Vec<_> = threads.filter(|t| t.is(channel, ts)).collect();
    let answers = std::iter::repeat_n((recs, arrived), threads.len());
    for (t, (recs, arrived)) in threads.into_iter().zip(answers) {
        // The first load: what it brings was there as the thread opened.
        if !t.complete {
            recs.iter().for_each(|r| t.counted.raise(&r.ts));
        }
        t.messages.set(recs);
        for rec in arrived {
            insert_sorted(&mut t.messages, rec);
        }
        t.complete = true;
    }
    Ok(())
}

/// Writes latest page `recs` of `id` to the cache, with what `arrived` while it was asked for:
/// what Slack no longer has goes. The page covers everything from its oldest message on, or the
/// whole history when there is no more. Returns whether the cache holds rows older than it.
pub(crate) fn cache_latest(
    store: &Store,
    id: &str,
    recs: &[MessageRecord],
    arrived: &[MessageRecord],
    has_more: bool,
) -> Result<bool, SyncError> {
    let oldest = recs.first();
    if !has_more || oldest.is_some() {
        let from = oldest.map(|m| m.ts.as_str()).filter(|_| has_more);
        let all: Vec<_> = recs.iter().chain(arrived).cloned().collect();
        store.replace_messages(id, &all, from)?;
    }
    cached_before(store, id, oldest)
}

/// Whether the cache holds top-level messages of `id` older than `first`.
pub(crate) fn cached_before(
    store: &Store,
    id: &str,
    first: Option<&MessageRecord>,
) -> Result<bool, SyncError> {
    Ok(match first {
        Some(m) => !store.messages_before(id, &m.ts, 1)?.is_empty(),
        None => false,
    })
}
