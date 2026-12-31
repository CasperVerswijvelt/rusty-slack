//! Jump to a message in context: a window of history around it, newer pages after it, and
//! per-conversation history generations, so an answer to an older jump request is dropped (#5).
//! A latest page or a thread is dropped only once a newer answer is in (`Model::may_land`).
//!
//! A jumped window lives in the model only: the cache keeps a suffix of the history (its
//! latest page and older pages joined to it), so no page of a jump is written there.

use crate::JumpPoint;
use crate::drafts;
use crate::left_off::LeftOff;
use crate::model::{Model, Older, insert_sorted};
use crate::search_state;
use crate::source::SlackSource;
use crate::sync::{
    Ctx, HISTORY_LIMIT, SyncError, authors, cache_latest, cached_before, open_thread, records,
};
use crate::view::ts_num;
use slack_store::{ConversationKind, ConversationRecord, MessageRecord};
use std::sync::Arc;

/// The toast for a link or a jump to a message that is not there.
pub(crate) const MESSAGE_GONE: &str = "Couldn't find that message. It may be deleted.";
/// Messages a jump shows at or before the target.
const JUMP_BEFORE: u32 = 25;
/// Messages a jump shows after the target.
const JUMP_AFTER: u32 = 25;
/// Messages per newer page.
const NEWER_PAGE: u32 = 100;

/// A pane of the open conversation that can show a jump's highlight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightPane {
    Channel,
    Thread,
}

/// Where the list scrolls after a day jump: the day's chip at the top with its first message
/// under it. A new `seq` is a new scroll, also to the same row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayScroll {
    pub seq: u64,
    /// The first message of the target day (or the next day with messages); `None`: the bottom.
    pub to: Option<String>,
    /// `to` is a message to show at the top itself, not a day's chip (the first unread).
    pub row: bool,
    /// The newest message takes the keyboard focus ([`LatestJump::focus`]).
    pub focus: bool,
}

/// [`crate::Command::JumpToLatest`]: a window that ends before the newest messages loads the
/// latest page and scrolls to the end of it. The thread pane, the "New" line and the bar stay.
/// Nothing for a window that has the newest ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestJump {
    pub channel: String,
    /// [`crate::first_new`] as the pill was pressed: it goes to the top of the view, or as
    /// near as the end of the list lets it.
    pub first_new: Option<String>,
    /// From the End key: the newest message takes the focus.
    pub focus: bool,
}

/// The open conversation's jump state. Reset whenever a conversation opens.
#[derive(Debug, Default)]
pub(crate) struct Window {
    /// The shown rows came from a jump: the cache does not back them, so pages of them are
    /// never written there.
    pub active: bool,
    /// Slack has messages after the last shown one: live messages wait for the newer pages.
    pub newer: bool,
    /// Slack sent the rows up to the newest message since the conversation opened: what
    /// `+:emoji:` needs.
    pub latest_known: bool,
    /// The latest page did not come: nothing is on its way, and nothing says it is empty.
    pub history_failed: bool,
    /// The window or a newer page is loading.
    pub loading: bool,
    /// The last newer page did not arrive.
    pub newer_failed: bool,
    /// Counts the newer pages that ended.
    pub newer_answered: u64,
    /// The history request of the day jump whose window is loading. `newer` stays as it was
    /// until the window is there, so arrivals keep joining the rows; a refetch meanwhile keeps
    /// this request (`Model::jump_loading`).
    pub jump: Option<u64>,
    /// The jumped-to message: (channel, ts).
    pub highlight: Option<(String, String)>,
    /// The jumped-to reply in the open thread.
    pub thread_highlight: Option<String>,
    /// The open conversation when the sidebar lacks it.
    pub visiting: Option<ConversationRecord>,
    /// The scroll of the last day jump.
    pub scroll: Option<DayScroll>,
    pub left_off: LeftOff,
    /// The fetch of the last jump that showed its messages: a latest page asked before it is
    /// too old for these rows.
    pub landed: u64,
    /// [`crate::Command::JumpToLatest`] brought the newest messages back: a refetch begun while
    /// the window was jumped still counts.
    pub to_latest: bool,
}

impl Model {
    /// Starts a history request of `channel`; returns its generation.
    pub fn bump_history(&mut self, channel: &str) -> u64 {
        let g = self.seqs.next();
        self.open.history_gen.insert(channel.to_string(), g);
        g
    }

    /// The generation of the newest history request of `channel`.
    pub fn history_now(&self, channel: &str) -> u64 {
        self.open.history_gen.get(channel).copied().unwrap_or(0)
    }

    /// Whether `channel` is open and shows its latest messages, so a new one joins the rows.
    pub fn shows_latest(&self, channel: &str) -> bool {
        self.open.shows_latest(channel)
    }

    /// The open conversation `channel` waits for the window of a day jump.
    pub fn jump_loading(&self, channel: &str) -> bool {
        self.open.selected.as_deref() == Some(channel) && self.open.window.jump.is_some()
    }

    /// The open conversation `channel` shows a jumped window with newer messages to load.
    pub fn jumped(&self, channel: &str) -> bool {
        self.open.selected.as_deref() == Some(channel) && self.open.window.newer
    }
}

/// A conversation the sidebar lacks, named from the open search when it has a match there:
/// a channel by its name, a DM by its person, a group DM by its name or
/// handles. Else a channel named
/// by its id.
fn visiting_record(m: &Model, channel: &str) -> ConversationRecord {
    let found = m.search.as_ref().and_then(|s| s.match_in(channel));
    let name = found.and_then(|f| f.channel_name.clone());
    let (kind, name, dm_peer) = match found {
        Some(f) if f.is_im => (ConversationKind::Im, String::new(), name),
        Some(f) if f.is_mpim => (
            ConversationKind::Mpim,
            name.unwrap_or_else(|| channel.to_string()),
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
/// `ts`, highlighted, and closes the search results. A reply (`thread_ts` set and not `ts`)
/// centres on its parent and opens the thread with the reply highlighted.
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
    if !ctx.is_window() {
        drafts::opened(ctx, &channel);
    }
    let (req, fetch, seq) = {
        let mut m = ctx.model.lock().unwrap();
        let in_sidebar = m.convs.iter().any(|c| c.id == channel);
        let extra = m.open.is_extra();
        let entering = m.entering.take_if(|v| !extra && v.id == channel);
        let visiting = entering.or_else(|| match m.visited(&channel) {
            Some(v) => Some(v.clone()),
            None => (!in_sidebar).then(|| visiting_record(&m, &channel)),
        });
        // Closed once the record has its name from the results; Back returns to them.
        if m.search.is_some() && !m.open.is_extra() {
            search_state::close(&mut m);
        }
        m.scrolled_away(&channel);
        // It is asked about again: an earlier failure says nothing about this visit.
        m.details.info_failed.remove(&channel);
        m.open.jump_seq = m.seqs.next();
        m.open.thread_seq = m.seqs.next();
        m.open(channel.clone(), Vec::new(), false);
        m.show_messages();
        m.close_right_pane();
        m.open.window = Window {
            active: true,
            newer: true,
            loading: true,
            highlight: Some((channel.clone(), anchor.clone())),
            thread_highlight: reply.then(|| ts.clone()),
            visiting,
            ..Window::default()
        };
        (
            m.bump_history(&channel),
            m.begin_fetch(&channel, None),
            m.open.thread_seq,
        )
    };
    crate::sync::opening_dm(ctx, &channel);
    ctx.publish();
    // A channel you only visit: whether you are in it (the join bar).
    crate::sync::details_on_open(ctx, &channel);
    crate::sync::dm_notice_on_open(ctx);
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
    let r = window_page(&ctx, &channel, &anchor, req, fetch, None).await;
    ctx.model.lock().unwrap().end_fetch(fetch);
    match r {
        Ok(()) => {
            let gone = {
                let m = ctx.model.lock().unwrap();
                m.history_now(&channel) == req
                    && m.open.selected.as_deref() == Some(&channel)
                    && !m.open.messages.iter().any(|r| r.ts == anchor)
            };
            if gone {
                ctx.toast(MESSAGE_GONE, None);
            }
            ctx.publish();
        }
        Err(e) => {
            // Nothing to show around the message: the conversation as an open shows it.
            show_cached_page(&ctx, &channel, req);
            ctx.fail(e);
        }
    }
}

/// Shows the cached latest page of `channel` as an open does, for a load that failed with
/// nothing to show, when `req` is still the newest request. The thread pane stays.
fn show_cached_page<S>(ctx: &Ctx<S>, channel: &str, req: u64) {
    let cached = ctx
        .store
        .lock()
        .unwrap()
        .latest_messages(channel, HISTORY_LIMIT)
        .unwrap_or_default();
    let mut m = ctx.model.lock().unwrap();
    if m.history_now(channel) == req && m.open.selected.as_deref() == Some(channel) {
        let thread = m.open.thread.take();
        m.open(channel.to_string(), cached, false);
        m.open.thread = thread;
        m.open.window.history_failed = true;
    }
}

/// Fetches 25 messages at or before `anchor` and 25 after it, then shows them when this is
/// still the newest request and `channel` is open. With `scroll` (a start ts, and whether the
/// row itself goes to the top), the list then scrolls to the first of them at or after it.
async fn window_page<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    anchor: &str,
    req: u64,
    fetch: u64,
    scroll: Option<(&str, bool)>,
) -> Result<(), SyncError> {
    let src = &ctx.source;
    let (before, after) = tokio::join!(
        src.history_range(channel, None, Some(anchor), true, JUMP_BEFORE),
        self::after(src.as_ref(), channel, anchor, JUMP_AFTER),
    );
    let (before, (after, newer)) = (before?, after?);
    {
        let mut m = ctx.model.lock().unwrap();
        m.fetched(channel, &before.messages);
        m.fetched(channel, &after);
    }
    let mut recs = records(channel, before.messages);
    recs.extend(records(channel, after));
    recs.sort_by_key(|m| ts_num(&m.ts));
    recs.dedup_by(|a, b| a.ts == b.ts);
    ctx.know_users(authors(&recs)).await?;
    let mut m = ctx.model.lock().unwrap();
    if m.history_now(channel) != req || m.open.selected.as_deref() != Some(channel) {
        return Ok(());
    }
    // Reaching the latest: messages that came in meanwhile join.
    let arrived = if newer {
        Vec::new()
    } else {
        m.arrivals(fetch, &recs)
    };
    m.start_missed();
    // Nothing shown yet: the window's rows were there as it was opened.
    if m.open.messages.is_empty() {
        recs.iter().for_each(|r| m.open.counted.raise(&r.ts));
    }
    let me = m.self_id.clone();
    m.open.keep_counted(&recs, newer, me.as_deref());
    let older = Older {
        cached: false,
        on_server: before.has_more,
        loading: false,
        failed: false,
        answered: m.open.older.answered,
    };
    m.land_rows(recs, arrived, older, true, newer, fetch);
    if let Some((start, row)) = scroll {
        let left_off = std::mem::take(&mut m.open.window.left_off);
        match m.first_from(start) {
            Some(ts) if row => m.scroll_to_row(ts),
            to => m.scroll_to(to),
        }
        m.open.window.left_off = left_off;
    }
    Ok(())
}

impl Model {
    /// Puts the loaded `rows` of the open conversation, and what `arrived` while they were asked
    /// for, in place of the shown ones. `active` and `newer`: as in [`Window`].
    fn land_rows(
        &mut self,
        rows: Vec<MessageRecord>,
        arrived: Vec<MessageRecord>,
        older: Older,
        active: bool,
        newer: bool,
        fetch: u64,
    ) {
        self.open.messages.set(rows);
        for rec in arrived {
            insert_sorted(&mut self.open.messages, rec);
        }
        self.open.older = older;
        let w = &mut self.open.window;
        (w.active, w.newer, w.latest_known) = (active, newer, !newer);
        (w.loading, w.jump, w.landed) = (false, None, fetch);
        self.open.settle_counted();
        self.open.gap = None;
        if !self.connected {
            self.note_gap(true);
        }
        settle_channel(self);
    }

    /// The first shown message at or after `start`.
    fn first_from(&self, start: &str) -> Option<String> {
        let start = ts_num(start);
        self.open
            .messages
            .iter()
            .find(|r| ts_num(&r.ts) >= start)
            .map(|r| r.ts.clone())
    }

    /// Asks the list to scroll to `to` (`None`: the bottom).
    fn scroll_to(&mut self, to: Option<String>) {
        // Asked for since the open: the first unread message is no longer the place.
        self.open.window.left_off = LeftOff::None;
        self.open.window.scroll = Some(DayScroll {
            seq: self.seqs.next(),
            to,
            row: false,
            focus: false,
        });
    }

    /// Asks the list to scroll message `ts` to its top.
    pub(crate) fn scroll_to_row(&mut self, ts: String) {
        self.scroll_to(Some(ts));
        if let Some(s) = &mut self.open.window.scroll {
            s.row = true;
        }
    }

    /// Where a jump to `start` scrolls when the shown rows settle it: `Some(row)` (`None`: the
    /// bottom), or `None` when Slack must be asked. Rows are contiguous, so the first one at or
    /// after `start` is the answer when an older row precedes it or nothing older exists, and
    /// no row at or after it means the bottom once the latest is shown.
    fn loaded_target(&self, start: &str) -> Option<Option<String>> {
        match self.first_from(start) {
            Some(ts) => {
                let first = self.open.messages.first().is_some_and(|r| r.ts == ts);
                (!first || !self.has_older()).then_some(Some(ts))
            }
            None => (!self.open.window.newer && !self.open.messages.is_empty()).then_some(None),
        }
    }
}

/// `Command::JumpToDate`: scrolls to the day when the shown rows hold it, else shows a window
/// that starts a page of context before it. The rows stay until the page is there, and stay when
/// it does not come.
pub(crate) fn jump_to_date<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    point: JumpPoint,
) {
    let fetch = {
        let mut m = ctx.model.lock().unwrap();
        if m.open.selected.as_deref() != Some(channel.as_str()) {
            return;
        }
        m.show_messages();
        match m.loaded_target(&point.start) {
            Some(to) => {
                m.scroll_to(to);
                None
            }
            None => Some(m.begin_window(&channel)),
        }
    };
    ctx.publish();
    if let Some(fetch) = fetch {
        load_at(ctx, channel, point.anchor, point.start, false, fetch);
    }
}

/// Shows a window around read cursor `cursor` of the open `channel`, scrolled to the first
/// message after it. `left_off`: what the window is for.
pub(crate) fn jump_after<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    cursor: String,
    left_off: LeftOff,
) {
    let fetch = {
        let mut m = ctx.model.lock().unwrap();
        if m.open.selected.as_deref() != Some(channel.as_str()) || m.open.window.loading {
            return;
        }
        let fetch = m.begin_window(&channel);
        m.open.window.left_off = left_off;
        fetch
    };
    ctx.publish();
    let (secs, micros) = ts_num(&cursor);
    let start = format!("{secs}.{:06}", micros + 1);
    // Slack reads a zero cursor as no bound at all.
    let anchor = if secs == 0 { "0.000001".into() } else { cursor };
    load_at(ctx, channel, anchor, start, true, fetch);
}

impl Model {
    /// Starts the load of a window that replaces the rows once it is there: (request, fetch).
    fn begin_window(&mut self, channel: &str) -> (u64, u64) {
        self.scrolled_away(channel);
        self.open.window.left_off = LeftOff::None;
        self.open.window.loading = true;
        self.open.window.to_latest = false;
        // A history refetch meanwhile keeps this request.
        let req = self.bump_history(channel);
        self.open.window.jump = Some(req);
        (req, self.begin_fetch(channel, None))
    }
}

fn load_at<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    anchor: String,
    start: String,
    row: bool,
    (req, fetch): (u64, u64),
) {
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let scroll = Some((start.as_str(), row));
        let r = window_page(&ctx, &channel, &anchor, req, fetch, scroll).await;
        loaded(&ctx, &channel, req, fetch, r);
    });
}

/// A load [`Model::begin_window`] started is over.
fn loaded<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    req: u64,
    fetch: u64,
    r: Result<(), SyncError>,
) {
    {
        let mut m = ctx.model.lock().unwrap();
        m.end_fetch(fetch);
        if m.history_now(channel) == req && m.open.selected.as_deref() == Some(channel) {
            // The rows stay as they were when the load failed.
            m.open.window.loading = false;
            m.open.window.jump = None;
        }
    }
    match r {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

/// [`crate::Command::JumpToLatest`].
pub(crate) fn jump_to_latest<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, jump: LatestJump) {
    let (req, fetch) = {
        let mut m = ctx.model.lock().unwrap();
        if !m.jumped(&jump.channel) {
            return;
        }
        // A jump still loading is off, and so is its flash.
        m.open.window.highlight = None;
        m.begin_window(&jump.channel)
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = latest_page(&ctx, &jump, req, fetch).await;
        // Still loading what it was to jump from: not nothing.
        if r.is_err() && ctx.model.lock().unwrap().open.messages.is_empty() {
            show_cached_page(&ctx, &jump.channel, req);
        }
        loaded(&ctx, &jump.channel, req, fetch, r);
    });
}

/// Replaces the rows of the jumped window with the latest page, when this is still the newest
/// request.
async fn latest_page<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    jump: &LatestJump,
    req: u64,
    fetch: u64,
) -> Result<(), SyncError> {
    let channel = jump.channel.as_str();
    let page = ctx
        .source
        .conversation_history(channel, HISTORY_LIMIT as u32, None)
        .await?;
    ctx.model.lock().unwrap().fetched(channel, &page.messages);
    let recs = records(channel, page.messages);
    ctx.know_users(authors(&recs)).await?;
    let mut m = ctx.model.lock().unwrap();
    let current = m.history_now(channel) == req && m.open.selected.as_deref() == Some(channel);
    if !current {
        return Ok(());
    }
    let arrived = m.cached_all(m.arrivals(fetch, &recs));
    let (rows, cached) = {
        let store = ctx.store.lock().unwrap();
        if m.may_land(fetch) {
            let older = cache_latest(&store, channel, &recs, &arrived, page.has_more)?;
            (recs, older)
        } else {
            // A later request's answer is in: the cache has it, and it is newer than this.
            let rows = store.latest_messages(channel, HISTORY_LIMIT)?;
            let older = cached_before(&store, channel, rows.first())?;
            (rows, older)
        }
    };
    m.landed(fetch);
    m.start_missed();
    let older = Older {
        cached,
        on_server: page.has_more,
        loading: false,
        failed: false,
        answered: m.open.older.answered,
    };
    m.land_rows(rows, arrived, older, false, false, fetch);
    (m.open.window.history_failed, m.open.window.to_latest) = (false, true);
    let to = jump.first_new.as_deref().and_then(|ts| m.first_from(ts));
    match to {
        Some(ts) => m.scroll_to_row(ts),
        None => m.scroll_to(None),
    }
    if let Some(s) = &mut m.open.window.scroll {
        s.focus = jump.focus;
    }
    Ok(())
}

/// `Command::LoadNewer`: the next page after the last shown message of a jumped window, once
/// at a time. The last page joins the latest: the conversation then behaves as an open one.
pub(crate) fn load_newer<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    let start = {
        let mut m = ctx.model.lock().unwrap();
        let last = m.open.messages.last().map(|r| r.ts.clone());
        match last {
            Some(last) if m.jumped(&channel) && !m.open.window.loading => {
                m.open.window.loading = true;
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
            if m.open.selected.as_deref() == Some(&channel) {
                m.open.window.newer_answered += 1;
                m.open.window.newer_failed = r.is_err();
                if m.history_now(&channel) == req {
                    m.open.window.loading = false;
                }
            }
        }
        match r {
            Ok(()) => ctx.publish(),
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
) -> Result<(), SyncError> {
    let still = |m: &Model| {
        m.history_now(channel) == req
            && m.jumped(channel)
            && m.open.messages.last().is_some_and(|r| r.ts == last)
    };
    let (page, newer) = after(ctx.source.as_ref(), channel, last, NEWER_PAGE).await?;
    ctx.model.lock().unwrap().fetched(channel, &page);
    let recs: Vec<MessageRecord> = records(channel, page);
    ctx.know_users(authors(&recs)).await?;
    let mut m = ctx.model.lock().unwrap();
    if !still(&m) {
        return Ok(());
    }
    let arrived = if newer {
        Vec::new()
    } else {
        m.arrivals(fetch, &recs)
    };
    for rec in recs.into_iter().chain(arrived) {
        insert_sorted(&mut m.open.messages, rec);
    }
    m.open.window.newer = newer;
    m.open.window.latest_known = !newer;
    m.open.settle_counted();
    Ok(())
}

/// The messages right after `lo` (exclusive), oldest first, at most `limit` of them, and
/// whether newer ones exist. One call: Slack answers `oldest` alone with the `limit` messages
/// right after it and sets `has_more` when more follow (confirmed live).
pub(crate) async fn after<S: SlackSource>(
    src: &S,
    channel: &str,
    lo: &str,
    limit: u32,
) -> Result<(Vec<slack_api::Message>, bool), slack_api::Error> {
    let page = src
        .history_range(channel, Some(lo), None, false, limit)
        .await?;
    let mut msgs = page.messages;
    msgs.sort_by_key(|m| ts_num(&m.ts));
    Ok((msgs, page.has_more))
}

/// Clears the channel highlight when its row is not among the shown messages (the window
/// ended without it), so nothing waits for a tint that cannot draw. Returns whether it cleared.
pub(crate) fn settle_channel(m: &mut Model) -> bool {
    let missing = m
        .open
        .window
        .highlight
        .as_ref()
        .is_some_and(|(_, ts)| !m.open.messages.iter().any(|r| r.ts == *ts));
    if missing {
        m.open.window.highlight = None;
    }
    missing
}

/// Clears the thread highlight unless thread (`channel`, `root`) is open and has the reply, once
/// the thread's fetch ended. A fetch of an open that a newer one replaced settles nothing.
/// Returns whether it cleared.
pub(crate) fn settle_thread(m: &mut Model, channel: &str, root: &str, seq: u64) -> bool {
    if m.open.thread_seq != seq {
        return false;
    }
    let Some(ts) = m.open.window.thread_highlight.as_ref() else {
        return false;
    };
    let shown = m.open.thread.as_ref().is_some_and(|t| {
        t.channel == channel && t.root_ts == root && t.messages.iter().any(|r| r.ts == *ts)
    });
    if !shown {
        m.open.window.thread_highlight = None;
    }
    !shown
}

/// `Command::HighlightSeen`: the app's tint of `pane` ended.
pub(crate) fn seen(m: &mut Model, pane: HighlightPane) -> bool {
    match pane {
        HighlightPane::Channel => m.open.window.highlight.take().is_some(),
        HighlightPane::Thread => m.open.window.thread_highlight.take().is_some(),
    }
}
