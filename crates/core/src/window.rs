//! Jump to a message in context: a window of history around it, newer pages after it, and
//! per-conversation history generations, so an answer to an older request is dropped (#5).
//!
//! A jumped window lives in the model only: the cache keeps a suffix of the history (its
//! latest page and older pages joined to it), so no page of a jump is written there.

use crate::drafts;
use crate::model::{Model, Older, insert_sorted};
use crate::search_state::mpdm_handles;
use crate::source::SlackSource;
use crate::sync::{Ctx, SyncError, authors, fetch_users, open_thread, records};
use crate::view::ts_num;
use slack_store::{ConversationKind, ConversationRecord, MessageRecord};
use std::sync::Arc;

/// Messages a jump shows at or before the target.
const JUMP_BEFORE: u32 = 25;
/// Messages a jump shows after the target.
const JUMP_AFTER: u32 = 25;
/// Messages per newer page.
const NEWER_PAGE: u32 = 100;
/// Most `conversations.history` calls one [`after`] makes.
const AFTER_CALLS: usize = 12;
/// Messages [`after`] asks for once it narrows a range: Slack's most per call.
const WIDE: u32 = 999;

/// A pane of the open conversation that can show a jump's highlight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightPane {
    Channel,
    Thread,
}

/// The open conversation's jump state. Reset whenever a conversation opens.
#[derive(Debug, Default)]
pub(crate) struct Window {
    /// The shown rows came from a jump: the cache does not back them, so pages of them are
    /// never written there.
    pub active: bool,
    /// Slack has messages after the last shown one: live messages wait for the newer pages.
    pub newer: bool,
    /// The window or a newer page is loading.
    pub loading: bool,
    /// The jumped-to message: (channel, ts).
    pub highlight: Option<(String, String)>,
    /// The jumped-to reply in the open thread.
    pub thread_highlight: Option<String>,
    /// The open conversation when the sidebar lacks it.
    pub visiting: Option<ConversationRecord>,
}

impl Model {
    /// Starts a history request of `channel`; returns its generation.
    pub fn bump_history(&mut self, channel: &str) -> u64 {
        let g = self.history_gen.entry(channel.to_string()).or_default();
        *g += 1;
        *g
    }

    /// The generation of the newest history request of `channel`.
    pub fn history_now(&self, channel: &str) -> u64 {
        self.history_gen.get(channel).copied().unwrap_or(0)
    }

    /// Whether `channel` is open and shows its latest messages, so a new one joins the rows.
    pub fn shows_latest(&self, channel: &str) -> bool {
        self.selected.as_deref() == Some(channel) && !self.window.newer
    }

    /// The open conversation `channel` shows a jumped window with newer messages to load.
    pub fn jumped(&self, channel: &str) -> bool {
        self.selected.as_deref() == Some(channel) && self.window.newer
    }
}

/// A conversation the sidebar lacks, named from the open search when it has a match there:
/// a channel by its name, a DM by its person, a group DM by its handles. Else a channel named
/// by its id.
fn visiting_record(m: &Model, channel: &str) -> ConversationRecord {
    let found = m.search.as_ref().and_then(|s| s.match_in(channel));
    let name = found.and_then(|f| f.channel_name.clone());
    let (kind, name, dm_peer) = match found {
        Some(f) if f.is_im => (ConversationKind::Im, String::new(), name),
        Some(f) if f.is_mpim => (
            ConversationKind::Mpim,
            mpdm_handles(name.as_deref().unwrap_or(channel)),
            None,
        ),
        _ => (
            ConversationKind::Channel,
            name.unwrap_or_else(|| channel.to_string()),
            None,
        ),
    };
    ConversationRecord {
        id: channel.to_string(),
        name,
        kind,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer,
        mpim_members: Vec::new(),
        last_read: None,
    }
}

/// `Command::JumpToMessage`: opens `channel` (also one the sidebar lacks) on a window around
/// `ts`, highlighted. A reply (`thread_ts` set and not `ts`) centres on its parent and opens
/// the thread with the reply highlighted.
pub(crate) fn jump<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    thread_ts: Option<String>,
) {
    let reply = thread_ts.as_ref().is_some_and(|t| *t != ts);
    let anchor = if reply {
        thread_ts.clone().unwrap()
    } else {
        ts.clone()
    };
    drafts::opened(ctx, &channel);
    let (req, fetch, seq) = {
        let mut m = ctx.model.lock().unwrap();
        let in_sidebar = m.convs.iter().any(|c| c.id == channel);
        let visiting = match &m.window.visiting {
            Some(v) if v.id == channel => Some(v.clone()),
            _ => (!in_sidebar).then(|| visiting_record(&m, &channel)),
        };
        m.scrolled_away(&channel);
        m.jump_seq += 1;
        m.thread_seq += 1;
        m.open(channel.clone(), Vec::new(), false);
        m.thread = None;
        m.window = Window {
            active: true,
            newer: true,
            loading: true,
            highlight: Some((channel.clone(), anchor.clone())),
            thread_highlight: reply.then(|| ts.clone()),
            visiting,
        };
        (
            m.bump_history(&channel),
            m.begin_fetch(&channel, None),
            m.thread_seq,
        )
    };
    ctx.publish();
    tokio::spawn(load_window(
        ctx.clone(),
        channel.clone(),
        anchor.clone(),
        req,
        fetch,
    ));
    if reply {
        tokio::spawn(open_thread(ctx.clone(), channel, anchor, seq));
    }
}

async fn load_window<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    channel: String,
    anchor: String,
    req: u64,
    fetch: u64,
) {
    let r = window_page(&ctx, &channel, &anchor, req, fetch).await;
    ctx.model.lock().unwrap().end_fetch(fetch);
    match r {
        Ok(Shown::Window) => ctx.publish(),
        Ok(Shown::GaveUp) => to_latest(&ctx, channel, req).await,
        Err(e) => {
            // Nothing to show around the message: the conversation as an open shows it.
            let cached = ctx
                .store
                .lock()
                .unwrap()
                .latest_messages(&channel, crate::sync::HISTORY_LIMIT)
                .unwrap_or_default();
            {
                let mut m = ctx.model.lock().unwrap();
                if m.history_now(&channel) == req && m.selected.as_deref() == Some(&channel) {
                    let thread = m.thread.take();
                    m.open(channel, cached, false);
                    m.thread = thread;
                }
            }
            ctx.fail(e);
        }
    }
}

/// What a window or newer page fetch did.
enum Shown {
    /// Shown, or dropped as no longer current.
    Window,
    /// [`after`] gave up while the request is current: the window must end.
    GaveUp,
}

/// Fetches 25 messages at or before `anchor` and 25 after it, then shows them when this is
/// still the newest request and `channel` is open.
async fn window_page<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    anchor: &str,
    req: u64,
    fetch: u64,
) -> Result<Shown, SyncError> {
    let src = &ctx.source;
    let (before, after) = tokio::join!(
        src.history_range(channel, None, Some(anchor), true, JUMP_BEFORE),
        self::after(src.as_ref(), channel, anchor, JUMP_AFTER),
    );
    let (before, after) = (before?, after?);
    let Some((after, newer)) = after else {
        let m = ctx.model.lock().unwrap();
        let current = m.history_now(channel) == req && m.selected.as_deref() == Some(channel);
        return Ok(if current {
            Shown::GaveUp
        } else {
            Shown::Window
        });
    };
    let mut recs = records(channel, before.messages);
    recs.extend(records(channel, after));
    recs.sort_by_key(|m| ts_num(&m.ts));
    recs.dedup_by(|a, b| a.ts == b.ts);
    let missing = ctx.known_users(authors(&recs))?;
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)?;
    let mut m = ctx.model.lock().unwrap();
    if m.history_now(channel) != req || m.selected.as_deref() != Some(channel) {
        return Ok(Shown::Window);
    }
    // Reaching the latest: messages that came in meanwhile join.
    let arrived = if newer {
        Vec::new()
    } else {
        m.arrivals(fetch, &recs)
    };
    m.messages.set(recs);
    for rec in arrived {
        insert_sorted(&mut m.messages, rec);
    }
    m.older = Older {
        cached: false,
        on_server: before.has_more,
        loading: false,
    };
    m.window.newer = newer;
    m.window.loading = false;
    settle_channel(&mut m);
    Ok(Shown::Window)
}

/// `Command::LoadNewer`: the next page after the last shown message of a jumped window, once
/// at a time. The last page joins the latest: the conversation then behaves as an open one.
pub(crate) fn load_newer<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    let start = {
        let mut m = ctx.model.lock().unwrap();
        let last = m.messages.last().map(|r| r.ts.clone());
        match last {
            Some(last) if m.jumped(&channel) && !m.window.loading => {
                m.window.loading = true;
                let req = m.history_now(&channel);
                Some((last, req, m.begin_fetch(&channel, None)))
            }
            _ => None,
        }
    };
    let Some((last, req, fetch)) = start else {
        return;
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = newer_page(&ctx, &channel, &last, req, fetch).await;
        {
            let mut m = ctx.model.lock().unwrap();
            m.end_fetch(fetch);
            if m.history_now(&channel) == req && m.selected.as_deref() == Some(&channel) {
                m.window.loading = false;
            }
        }
        match r {
            Ok(Shown::Window) => ctx.publish(),
            Ok(Shown::GaveUp) => to_latest(&ctx, channel, req).await,
            Err(e) => ctx.fail(e),
        }
    });
}

async fn newer_page<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    last: &str,
    req: u64,
    fetch: u64,
) -> Result<Shown, SyncError> {
    let still = |m: &Model| {
        m.history_now(channel) == req
            && m.jumped(channel)
            && m.messages.last().is_some_and(|r| r.ts == last)
    };
    let Some((page, newer)) = after(ctx.source.as_ref(), channel, last, NEWER_PAGE).await? else {
        let current = still(&ctx.model.lock().unwrap());
        return Ok(if current {
            Shown::GaveUp
        } else {
            Shown::Window
        });
    };
    let recs: Vec<MessageRecord> = records(channel, page);
    let missing = ctx.known_users(authors(&recs))?;
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)?;
    let mut m = ctx.model.lock().unwrap();
    if !still(&m) {
        return Ok(Shown::Window);
    }
    let arrived = if newer {
        Vec::new()
    } else {
        m.arrivals(fetch, &recs)
    };
    for rec in recs.into_iter().chain(arrived) {
        insert_sorted(&mut m.messages, rec);
    }
    m.window.newer = newer;
    Ok(Shown::Window)
}

/// [`after`] gave up, so the rows after the shown ones are unknown: the jump ends and `channel`
/// shows its latest messages as an open does, rather than a window that cannot grow. The
/// highlight stays only when its row is among them.
async fn to_latest<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, req: u64) {
    let mut opened = false;
    let r = crate::sync::open_latest(ctx, &channel, |m, msgs, older| {
        if m.history_now(&channel) != req || m.selected.as_deref() != Some(&channel) {
            return;
        }
        let highlight = m.window.highlight.take();
        let thread_highlight = m.window.thread_highlight.take();
        m.open(channel.clone(), msgs, older);
        m.window.highlight = highlight;
        m.window.thread_highlight = thread_highlight;
        opened = true;
    });
    if let Err(e) = r {
        return ctx.fail(e);
    }
    if !opened {
        return;
    }
    ctx.publish();
    if crate::sync::fetch_history(ctx, channel.clone()).await {
        crate::sync::sync(ctx.clone(), false).await;
    }
    let mut m = ctx.model.lock().unwrap();
    // A newer jump owns its highlight.
    if !m.window.active && m.selected.as_deref() == Some(&channel) && settle_channel(&mut m) {
        drop(m);
        ctx.publish();
    }
}

/// The messages right after `lo` (exclusive), oldest first, at most `limit` of them, and
/// whether newer ones exist. `None`: the search gave up. Which end of a range Slack answers
/// when it holds more than `limit` is unprobed (closest to `oldest` or closest to `latest`), so
/// only an answer is trusted that holds its whole range (no `has_more`), or an empty one. A
/// page with more is kept when nothing lies between `lo` and it (2 calls when Slack starts at
/// `oldest`). Otherwise later calls ask for [`WIDE`] and lower the `latest` bound to the
/// lowest of: the page's oldest message, the midpoint, and `lo` plus half the page's span (about
/// half a page when the rate holds; 3 calls). At most [`AFTER_CALLS`] calls.
pub(crate) async fn after<S: SlackSource>(
    src: &S,
    channel: &str,
    lo: &str,
    limit: u32,
) -> Result<Option<(Vec<slack_api::Message>, bool)>, slack_api::Error> {
    let mut lo = ts_micros(lo);
    // Exclusive upper bound of the next call; `None`: now.
    let mut hi: Option<i128> = None;
    // An exclusive bound with more than `WIDE` messages between `lo` and it.
    let mut top: Option<i128> = None;
    // A page that starts at `hi`: right after `lo` when nothing lies between.
    let mut first: Vec<slack_api::Message> = Vec::new();
    for _ in 0..AFTER_CALLS {
        let (oldest, latest) = (micros_ts(lo), hi.map(micros_ts));
        let ask = if hi.is_some() { WIDE } else { limit };
        let page = src
            .history_range(channel, Some(&oldest), latest.as_deref(), false, ask)
            .await?;
        let mut msgs = page.messages;
        msgs.sort_by_key(|m| ts_micros(&m.ts));
        if !page.has_more || msgs.is_empty() {
            if msgs.is_empty()
                && first.is_empty()
                && let (Some(h), Some(t)) = (hi, top)
            {
                // Nothing before `hi`: look between it and `top`.
                lo = h - 1;
                hi = Some(lo + (t - lo) / 2);
                continue;
            }
            // The whole range, and the page that starts where it ends: the closest to `lo`.
            msgs.append(&mut first);
            msgs.truncate(limit as usize);
            return Ok(Some((msgs, hi.is_some())));
        }
        let start = ts_micros(&msgs[0].ts);
        let Some(h) = hi else {
            // Whether this page starts at `lo` or ends at the newest is unknown yet.
            hi = Some(start);
            first = msgs;
            continue;
        };
        // More than `WIDE` before `h`.
        let span = ts_micros(&msgs[msgs.len() - 1].ts) - start;
        let narrow = (lo + (h - lo) / 2).min(lo + span / 2).max(lo + 1);
        if start <= narrow {
            hi = Some(start);
            first = msgs;
        } else {
            first.clear();
            top = hi;
            hi = Some(narrow);
        }
    }
    Ok(None)
}

/// `1700000000.000100` as microseconds.
fn ts_micros(ts: &str) -> i128 {
    let (secs, frac) = ts.split_once('.').unwrap_or((ts, ""));
    let frac: String = frac.chars().chain(std::iter::repeat('0')).take(6).collect();
    secs.parse::<i128>().unwrap_or(0) * 1_000_000 + frac.parse::<i128>().unwrap_or(0)
}

fn micros_ts(us: i128) -> String {
    format!(
        "{}.{:06}",
        us.div_euclid(1_000_000),
        us.rem_euclid(1_000_000)
    )
}

/// Clears the channel highlight when its row is not among the shown messages (the window
/// ended without it), so nothing waits for a tint that cannot draw. Returns whether it cleared.
pub(crate) fn settle_channel(m: &mut Model) -> bool {
    let missing = m
        .window
        .highlight
        .as_ref()
        .is_some_and(|(_, ts)| !m.messages.iter().any(|r| r.ts == *ts));
    if missing {
        m.window.highlight = None;
    }
    missing
}

/// Clears the thread highlight unless thread (`channel`, `root`) is open and has the reply, once
/// the thread's fetch ended. A fetch of an open that a newer one replaced settles nothing.
/// Returns whether it cleared.
pub(crate) fn settle_thread(m: &mut Model, channel: &str, root: &str, seq: u64) -> bool {
    if m.thread_seq != seq {
        return false;
    }
    let Some(ts) = m.window.thread_highlight.as_ref() else {
        return false;
    };
    let shown = m.thread.as_ref().is_some_and(|t| {
        t.channel == channel && t.root_ts == root && t.messages.iter().any(|r| r.ts == *ts)
    });
    if !shown {
        m.window.thread_highlight = None;
    }
    !shown
}

/// `Command::HighlightSeen`: the app's tint of `pane` ended.
pub(crate) fn seen(m: &mut Model, pane: HighlightPane) -> bool {
    match pane {
        HighlightPane::Channel => m.window.highlight.take().is_some(),
        HighlightPane::Thread => m.window.thread_highlight.take().is_some(),
    }
}
