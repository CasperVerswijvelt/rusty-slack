//! The open search: its tabs, their pages, and result rows ready to draw.

use crate::channels::{BrowserRow, Channels, PersonRow, browser_rows, joined_names, person_row};
use crate::files::{Entry, FileItem, file_items};
use crate::media::MediaKey;
use crate::model::{Model, Names, Users};
use crate::mrkdwn::{NameLookup, Span, parse_mrkdwn};
use crate::search_tabs::{SearchStatus, SearchTab, SearchTabs, SearchView, TabState, TabView};
use crate::source::SlackSource;
use crate::sync::{Ctx, SyncError, fetch_users, load_channel_list, user_record};
use crate::view::{conversation_name, ts_num};
use chrono::TimeZone;
use slack_api::{ChannelInfo, Presence, SearchMatch};
use slack_store::{ConversationKind, ConversationRecord, FileRecord, UserRecord};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// Results asked for per page.
pub(crate) const SEARCH_PAGE: u32 = 20;
/// Shown when a search fails.
const SEARCH_ERROR: &str = "Couldn't search. Try again.";

/// "Dec 14th": the day with its ordinal. With `current_year`, the year follows ("Dec 14th,
/// 2024") when `t` is in another one.
pub(crate) fn day_label<Tz: TimeZone>(t: &chrono::DateTime<Tz>, current_year: Option<i32>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    use chrono::Datelike;
    let d = t.day();
    let suffix = match (d % 10, d / 10) {
        (_, 1) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    let base = format!("{} {d}{suffix}", t.format("%b"));
    match current_year {
        Some(y) if y != t.year() => format!("{base}, {}", t.year()),
        _ => base,
    }
}

/// "Dec 14th at 16:28": the day with its ordinal, then the 24-hour time messages use.
pub(crate) fn stamp<Tz: TimeZone>(t: &chrono::DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    format!("{} at {}", day_label(t, None), t.format("%H:%M"))
}

/// One result.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchRow {
    pub channel_id: String,
    /// "#name" for a channel, the person for a DM, the people for a group DM.
    pub channel_label: String,
    pub author: String,
    pub avatar: Option<MediaKey>,
    pub ts: String,
    /// The thread of a reply; `None` for any other message.
    pub thread_ts: Option<String>,
    /// "Dec 14th at 16:28".
    pub stamp_label: String,
    pub spans: Vec<SearchSpan>,
}

/// A span of a result's text and the byte ranges of its shown text that matched the query.
/// Only text, link and code block spans carry ranges.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchSpan {
    pub span: Span,
    pub highlights: Vec<Range<usize>>,
}

/// What rows read besides their data: generations of what names them, and the signed-in user.
type RowsKey = (u64, u64, u64, Option<String>);

/// A loaded result: its identity, so one that comes again on a later page is dropped.
trait Hit {
    fn key(&self) -> (String, String);
}

impl Hit for SearchMatch {
    fn key(&self) -> (String, String) {
        (self.channel_id.clone(), self.ts.clone())
    }
}

impl Hit for Entry {
    fn key(&self) -> (String, String) {
        (self.file.id.clone(), String::new())
    }
}

impl Hit for UserRecord {
    fn key(&self) -> (String, String) {
        (self.id.clone(), String::new())
    }
}

/// One tab in the model: raw results, rows built from them on publish.
struct Tab<D, T> {
    /// The request whose answer this tab waits for; 0 for none.
    seq: u64,
    state: TabState,
    data: Vec<D>,
    /// Rows and what they were built from; `None` once `data` changed.
    rows: Option<(RowsKey, Arc<Vec<T>>)>,
}

impl<D, T> Default for Tab<D, T> {
    fn default() -> Self {
        Tab {
            seq: 0,
            state: TabState::default(),
            data: Vec::new(),
            rows: None,
        }
    }
}

impl<D, T> Tab<D, T> {
    /// The rows; built again only when `data` or `key` changed.
    fn rows(&mut self, key: RowsKey, build: impl FnOnce(&[D]) -> Vec<T>) -> Arc<Vec<T>> {
        match &self.rows {
            Some((k, rows)) if *k == key => rows.clone(),
            _ => {
                let rows = Arc::new(build(&self.data));
                self.rows = Some((key, rows.clone()));
                rows
            }
        }
    }
}

impl<D: Hit, T> Tab<D, T> {
    fn answered(&mut self, a: Answer<D>, page: u32) {
        if page == 1 {
            self.data.clear();
        }
        let mut seen: HashSet<_> = self.data.iter().map(Hit::key).collect();
        self.data
            .extend(a.data.into_iter().filter(|d| seen.insert(d.key())));
        self.rows = None;
        self.state = TabState {
            status: SearchStatus::Done,
            total: a.total,
            has_more: a.has_more,
            page,
            partial: false,
        };
    }
}

/// A page of results.
struct Answer<D> {
    data: Vec<D>,
    total: Option<u32>,
    has_more: bool,
    /// People its rows name.
    people: BTreeSet<String>,
}

/// The search in the model.
pub(crate) struct SearchState {
    query: String,
    /// The query without its modifiers, for channels and people.
    words: String,
    tab: SearchTab,
    messages: Tab<SearchMatch, SearchRow>,
    files: Tab<Entry, FileItem>,
    /// Rows come from the channel list and the sidebar's channels, so this holds no results;
    /// its state only says whether the tab was opened ([`SearchState::channel_state`]).
    channels: Tab<(), BrowserRow>,
    people: Tab<UserRecord, PersonRow>,
}

/// What a command leaves to do once the model changed.
enum Load {
    /// Only show the new state.
    Show,
    /// Load the team's channel list, unless it is loaded or loading.
    List,
    Fetch {
        tab: SearchTab,
        seq: u64,
        page: u32,
        /// As sent to Slack.
        query: String,
    },
}

/// [`crate::Command::Search`] in `m`; `None` when there is nothing to do. Page 1 of another
/// query, or of the open tab again, starts every tab over. Page 1 of another tab shows that
/// tab, which loads when it never did. A failed page keeps the last loaded one, so asking for
/// the page after it retries.
fn begin(m: &mut Model, query: &str, tab: SearchTab, page: u32) -> Option<Load> {
    if query.trim().is_empty() || page == 0 {
        return None;
    }
    let fresh = m.search.is_none();
    let open = m.search.as_mut().filter(|s| s.query == query);
    if page > 1 {
        let s = open?.state(tab, &m.channels);
        let next = s.status != SearchStatus::Loading && s.has_more && page == s.page + 1;
        return if next { start(m, tab, page) } else { None };
    }
    match open {
        Some(s) if s.tab != tab => {
            s.tab = tab;
            if s.state(tab, &m.channels).status != SearchStatus::Idle {
                return Some(Load::Show);
            }
        }
        Some(s) if s.state(tab, &m.channels).first_failed() => {}
        _ => {
            m.search = Some(SearchState::new(query, tab));
            m.search_closed = None;
            // A new page is a place in history; a new query in the open one is not.
            if fresh {
                m.history.push_search(m.views.side);
            }
        }
    }
    start(m, tab, 1)
}

/// Marks page `page` of `tab` as loading.
fn start(m: &mut Model, tab: SearchTab, page: u32) -> Option<Load> {
    let s = m.search.as_mut()?;
    let by_words = matches!(tab, SearchTab::Channels | SearchTab::People);
    let query = if by_words {
        s.words.clone()
    } else {
        s.query.clone()
    };
    let (seq, state) = s.slot(tab);
    if by_words && query.is_empty() {
        *state = TabState {
            status: SearchStatus::Done,
            total: Some(0),
            has_more: false,
            page: 1,
            partial: false,
        };
        return Some(Load::Show);
    }
    state.status = SearchStatus::Loading;
    if tab == SearchTab::Channels {
        return Some(Load::List);
    }
    m.search_seq += 1;
    *seq = m.search_seq;
    Some(Load::Fetch {
        tab,
        seq: m.search_seq,
        page,
        query: if by_words {
            query
        } else {
            api_query(m, &query)
        },
    })
}

/// The query for Slack: `from:@name` and `in:@name` become user ids when a known user has
/// that handle, display name or real name.
fn api_query(m: &Model, query: &str) -> String {
    let q = crate::search::parse(query);
    crate::search::api_query(&q, &|name| m.users.find_by_name(name))
}

/// [`crate::Command::Search`]: publishes the loading state, then the answer of the tab's newest
/// request only, then again once unknown authors and DM people are fetched.
pub(crate) fn search<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    query: String,
    tab: SearchTab,
    page: u32,
) {
    let load = begin(&mut ctx.model.lock().unwrap(), &query, tab, page);
    run(ctx, load);
}

fn run<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, load: Option<Load>) {
    match load {
        None => {}
        Some(Load::Show) => ctx.publish(),
        Some(Load::List) => load_channel_list(ctx),
        Some(Load::Fetch {
            tab,
            seq,
            page,
            query,
        }) => {
            ctx.publish();
            tokio::spawn(fetch(ctx.clone(), tab, seq, page, query));
        }
    }
}

async fn fetch<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    tab: SearchTab,
    seq: u64,
    page: u32,
    query: String,
) {
    match tab {
        SearchTab::Messages => {
            let r = ctx.source.search(&query, page).await.map(|p| Answer {
                people: people(&p.matches),
                total: Some(p.total),
                has_more: page < p.pages,
                data: p.matches,
            });
            finish(&ctx, |s| &mut s.messages, seq, page, r).await;
        }
        SearchTab::Files => {
            let r = ctx.source.search_files(&query, page).await.map(|p| Answer {
                people: p.files.iter().filter_map(|f| f.user.clone()).collect(),
                total: p.total,
                has_more: p.has_more,
                data: p.files.into_iter().map(Entry::from).collect(),
            });
            finish(&ctx, |s| &mut s.files, seq, page, r).await;
        }
        SearchTab::People => {
            let scope = ctx.model.lock().unwrap().edge_scope.clone();
            let r = match scope {
                Some(scope) => ctx.source.search_people(&scope, &query, page).await,
                None => Err(slack_api::Error::Unsupported),
            };
            let r = r.map(|p| {
                let found: Vec<UserRecord> = p.people.into_iter().map(user_record).collect();
                // Known from now on, as the composer's people search does; a cache that cannot
                // be written only loses them.
                let _ = ctx.update_users(found.clone());
                Answer {
                    people: BTreeSet::new(),
                    total: p.total,
                    has_more: p.has_more,
                    data: found,
                }
            });
            finish(&ctx, |s| &mut s.people, seq, page, r).await;
        }
        // Loads through the channel list.
        SearchTab::Channels => {}
    }
}

/// Keeps the answer to request `seq` in its tab, unless the tab waits for another one or the
/// search is gone.
async fn finish<S: SlackSource + 'static, D: Hit, T>(
    ctx: &Arc<Ctx<S>>,
    tab: impl FnOnce(&mut SearchState) -> &mut Tab<D, T>,
    seq: u64,
    page: u32,
    r: slack_api::Result<Answer<D>>,
) {
    let done = {
        let mut m = ctx.model.lock().unwrap();
        let Some(t) = m.search.as_mut().map(tab).filter(|t| t.seq == seq) else {
            return;
        };
        r.map(|mut a| {
            let people = std::mem::take(&mut a.people);
            t.answered(a, page);
            people
        })
        .inspect_err(|_| t.state.status = SearchStatus::Error(SEARCH_ERROR.into()))
    };
    match done {
        Err(e @ slack_api::Error::InvalidAuth) => ctx.fail(e.into()),
        Err(_) => ctx.publish(),
        Ok(people) => {
            ctx.publish();
            if let Err(e) = resolve(ctx, people).await {
                ctx.fail(e);
            }
        }
    }
}

/// Fetches the people among `ids` not known yet, then publishes when any arrived.
async fn resolve<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    ids: BTreeSet<String>,
) -> Result<(), SyncError> {
    if ids.is_empty() {
        return Ok(());
    }
    let missing = ctx.known_users(ids)?;
    if missing.is_empty() {
        // Users loaded from the cache may have changed the rows.
        ctx.publish();
        return Ok(());
    }
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)?;
    ctx.publish();
    Ok(())
}

/// Authors, and the person of each DM match.
fn people(matches: &[SearchMatch]) -> BTreeSet<String> {
    matches
        .iter()
        .flat_map(|m| {
            let peer = m.is_im.then(|| m.channel_name.clone()).flatten();
            m.user.clone().into_iter().chain(peer)
        })
        .collect()
}

/// [`crate::Command::CloseSearch`], and what opening a conversation or view does: an answer
/// still on its way is dropped. The search is kept for [`reopen`].
pub(crate) fn close(m: &mut Model) {
    if let Some(mut s) = m.search.take() {
        for tab in SearchTab::ALL {
            let (seq, state) = s.slot(tab);
            *seq = 0;
            // The channel list goes on loading without the search.
            if state.status == SearchStatus::Loading && tab != SearchTab::Channels {
                state.status = match state.page {
                    0 => SearchStatus::Idle,
                    _ => SearchStatus::Done,
                };
            }
        }
        m.search_closed = Some(s);
    }
}

/// Back or Forward to the search page: the last closed search, on its tab with its rows. The
/// thread pane closes, as Enter in the field closes it.
pub(crate) fn reopen<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let load = {
        let mut m = ctx.model.lock().unwrap();
        m.thread = None;
        m.window.thread_highlight = None;
        if m.search.is_some() {
            drop(m);
            return run(ctx, Some(Load::Show));
        }
        let Some(s) = m.search_closed.take() else {
            return ctx.publish();
        };
        let tab = s.tab;
        let idle = s.state(tab, &m.channels).status == SearchStatus::Idle;
        m.search = Some(s);
        if idle {
            start(&mut m, tab, 1)
        } else {
            Some(Load::Show)
        }
    };
    run(ctx, load);
}

/// What the rows of the tabs are built from.
pub(crate) struct Parts<'a> {
    pub names: &'a Names<'a>,
    pub convs: &'a [ConversationRecord],
    pub users: &'a Users,
    pub presence: &'a HashMap<String, Presence>,
    pub channels: &'a Channels,
    /// Generations: channel names (also bumped by a join or leave), emoji, presence.
    pub channel_names: u64,
    pub emoji: u64,
    pub presence_gen: u64,
    pub me: Option<&'a str>,
    pub tz: chrono_tz::Tz,
}

impl SearchState {
    fn new(query: &str, tab: SearchTab) -> SearchState {
        SearchState {
            query: query.into(),
            words: crate::search::plain_words(&crate::search::parse(query)),
            tab,
            messages: Tab::default(),
            files: Tab::default(),
            channels: Tab::default(),
            people: Tab::default(),
        }
    }

    /// A loaded match in conversation `channel`.
    pub fn match_in(&self, channel: &str) -> Option<&SearchMatch> {
        self.messages.data.iter().find(|m| m.channel_id == channel)
    }

    /// The record of file `id` among the loaded results.
    pub fn file(&self, id: &str) -> Option<&FileRecord> {
        let mut files = self.files.data.iter().map(|e| &e.file);
        files.find(|f| f.id == id)
    }

    fn slot(&mut self, tab: SearchTab) -> (&mut u64, &mut TabState) {
        match tab {
            SearchTab::Messages => (&mut self.messages.seq, &mut self.messages.state),
            SearchTab::Files => (&mut self.files.seq, &mut self.files.state),
            SearchTab::Channels => (&mut self.channels.seq, &mut self.channels.state),
            SearchTab::People => (&mut self.people.seq, &mut self.people.state),
        }
    }

    fn state(&self, tab: SearchTab, channels: &Channels) -> TabState {
        match tab {
            SearchTab::Messages => self.messages.state.clone(),
            SearchTab::Files => self.files.state.clone(),
            SearchTab::Channels => self.channel_state(channels, 0),
            SearchTab::People => self.people.state.clone(),
        }
    }

    /// The Channels tab with `rows` rows: once opened it follows the channel list's load.
    fn channel_state(&self, c: &Channels, rows: usize) -> TabState {
        if self.channels.state.status != SearchStatus::Loading {
            return self.channels.state.clone();
        }
        match &c.error {
            _ if c.loading => self.channels.state.clone(),
            Some(e) => TabState {
                status: SearchStatus::Error(e.clone()),
                ..TabState::default()
            },
            None => TabState {
                status: SearchStatus::Done,
                // Part of the team's channels: how many match is not known.
                total: (!c.partial).then_some(rows as u32),
                has_more: false,
                page: 1,
                partial: c.partial,
            },
        }
    }

    /// The view; each tab's rows build again only when what they show changed.
    pub fn view(&mut self, p: &Parts) -> SearchView {
        let users = p.users.generation;
        let me = || p.me.map(Into::into);
        let messages = self
            .messages
            .rows((users, p.channel_names, p.emoji, me()), |d| {
                d.iter().map(|m| row(m, p.names, p.convs, p.tz)).collect()
            });
        let files = self
            .files
            .rows((users, p.channel_names, p.emoji, me()), |d| {
                file_items(d, p.names, p.convs, p.tz)
            });
        let people = self.people.rows((users, p.presence_gen, 0, None), |d| {
            let row = |u: &UserRecord| {
                // The loaded user is the newest.
                let u = p.users.get(&u.id).unwrap_or(u);
                person_row(u, p.presence.get(&u.id).copied())
            };
            d.iter().map(row).collect()
        });
        let opened = self.channels.state.status == SearchStatus::Loading;
        let words = &self.words;
        let channels = self.channels.rows(
            (
                p.channels.generation(),
                p.channel_names,
                opened.into(),
                None,
            ),
            |_| match opened {
                true => channel_rows(p.channels.list().unwrap_or_default(), p.convs, words),
                false => Vec::new(),
            },
        );
        SearchView {
            query: self.query.clone(),
            tab: self.tab,
            tabs: SearchTabs {
                messages: TabView {
                    state: self.messages.state.clone(),
                    rows: messages,
                },
                files: TabView {
                    state: self.files.state.clone(),
                    rows: files,
                },
                channels: TabView {
                    state: self.channel_state(p.channels, channels.len()),
                    rows: channels,
                },
                people: TabView {
                    state: self.people.state.clone(),
                    rows: people,
                },
            },
        }
    }
}

/// The channels matching `words` as the channel browser lists them: the team's public ones and
/// those of the sidebar, private ones included.
fn channel_rows(
    list: &[ChannelInfo],
    convs: &[ConversationRecord],
    words: &str,
) -> Vec<BrowserRow> {
    let mine = convs.iter().filter(|c| c.kind == ConversationKind::Channel);
    let listed: HashSet<&str> = list.iter().map(|c| c.id.as_str()).collect();
    let cached: Vec<ChannelInfo> = mine
        .filter(|c| !listed.contains(c.id.as_str()))
        .map(|c| ChannelInfo {
            id: c.id.clone(),
            name: c.name.clone(),
            is_private: c.is_private,
            is_archived: false,
            is_member: true,
            num_members: None,
            topic: None,
            purpose: None,
            created: None,
        })
        .collect();
    browser_rows(list.iter().chain(&cached), words, &joined_names(convs))
}

fn row(
    m: &SearchMatch,
    names: &impl NameLookup,
    convs: &[ConversationRecord],
    tz: chrono_tz::Tz,
) -> SearchRow {
    let secs = ts_num(&m.ts).0;
    let local = tz
        .timestamp_opt(secs, 0)
        .single()
        .unwrap_or_else(|| tz.timestamp_opt(0, 0).unwrap());
    let author = match &m.user {
        Some(id) => names.user(id).unwrap_or_else(|| id.clone()),
        None => m.username.clone().unwrap_or_else(|| "unknown".into()),
    };
    SearchRow {
        channel_id: m.channel_id.clone(),
        channel_label: channel_label(m, names, convs),
        author,
        avatar: m
            .user
            .as_deref()
            .and_then(|u| names.avatar(u))
            .map(MediaKey),
        ts: m.ts.clone(),
        thread_ts: m.thread_ts.clone().filter(|t| *t != m.ts),
        stamp_label: stamp(&local),
        spans: spans(&m.text, names),
    }
}

/// As the sidebar names the conversation, `#` before a channel. A conversation not in the
/// sidebar is named from the match: a DM's name is its person's id, a group DM's lists handles.
fn channel_label(m: &SearchMatch, names: &impl NameLookup, convs: &[ConversationRecord]) -> String {
    if let Some(c) = convs.iter().find(|c| c.id == m.channel_id) {
        let name = conversation_name(c, names);
        return match c.kind {
            ConversationKind::Channel => format!("#{name}"),
            _ => name,
        };
    }
    let name = m
        .channel_name
        .clone()
        .unwrap_or_else(|| m.channel_id.clone());
    if m.is_im {
        names.user(&name).unwrap_or(name)
    } else if m.is_mpim {
        mpdm_handles(&name)
    } else {
        format!("#{name}")
    }
}

/// `mpdm-ann--bob--cy-1` to "ann, bob, cy".
pub(crate) fn mpdm_handles(name: &str) -> String {
    let inner = name.strip_prefix("mpdm-").unwrap_or(name);
    let inner = match inner.rsplit_once('-') {
        Some((head, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => inner,
    };
    inner.split("--").collect::<Vec<_>>().join(", ")
}

/// The shown text of a span that can carry highlights.
fn shown(s: &Span) -> &str {
    match s {
        Span::Text { text, .. } | Span::Link { text, .. } | Span::CodeBlock(text) => text,
        _ => "",
    }
}

/// `raw` without highlight markers, parsed, each span with the highlights in its shown text.
/// A highlighted word is found in the shown text of all spans in order, after the one before
/// it; a word only inside markup (such as a link's address) highlights nothing.
pub(crate) fn spans(raw: &str, names: &impl NameLookup) -> Vec<SearchSpan> {
    let (text, ranges) = crate::search::highlight(raw);
    let spans = parse_mrkdwn(&text, names);
    let plain: String = spans.iter().map(shown).collect();
    let mut found = Vec::new();
    let mut at = 0;
    for r in ranges {
        let word = &text[r];
        if let Some(i) = plain[at..].find(word) {
            found.push(at + i..at + i + word.len());
            at += i + word.len();
        }
    }
    let mut start = 0;
    spans
        .into_iter()
        .map(|span| {
            let end = start + shown(&span).len();
            let highlights = found
                .iter()
                .filter(|r| r.start < end && r.end > start)
                .map(|r| r.start.max(start) - start..r.end.min(end) - start)
                .collect();
            start = end;
            SearchSpan { span, highlights }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mrkdwn::TextStyle;

    /// One highlight range.
    fn one(start: usize, end: usize) -> Vec<std::ops::Range<usize>> {
        std::iter::once(start..end).collect()
    }

    struct NoNames;
    impl NameLookup for NoNames {
        fn user(&self, id: &str) -> Option<String> {
            (id == "U1").then(|| "Ann".into())
        }
        fn channel(&self, _id: &str) -> Option<String> {
            None
        }
    }

    fn text(t: &str, bold: bool) -> Span {
        Span::Text {
            text: t.into(),
            style: TextStyle {
                bold,
                ..TextStyle::default()
            },
        }
    }

    #[test]
    fn highlights_map_onto_spans_by_shown_text() {
        let raw = "Time to \u{E000}deploy\u{E001} *the \u{E000}app\u{E001}* &amp; <https://x.io/deploy|\u{E000}deploy\u{E001} notes> <@U1>";
        let s = spans(raw, &NoNames);
        assert_eq!(s[0].span, text("Time to deploy ", false));
        assert_eq!(s[0].highlights, one(8, 14));
        assert_eq!(s[1].span, text("the app", true));
        assert_eq!(s[1].highlights, one(4, 7));
        assert_eq!(s[2].span, text(" & ", false));
        assert!(s[2].highlights.is_empty());
        assert!(matches!(&s[3].span, Span::Link { text, .. } if text == "deploy notes"));
        assert_eq!(s[3].highlights, one(0, 6));
        assert!(matches!(&s[5].span, Span::UserMention { name, .. } if name == "Ann"));
        assert!(s[5].highlights.is_empty());
    }

    #[test]
    fn stamp_is_short_with_ordinal_day() {
        let t = |d: u32, h: u32| chrono::Utc.with_ymd_and_hms(2026, 12, d, h, 28, 0).unwrap();
        assert_eq!(stamp(&t(14, 16)), "Dec 14th at 16:28");
        assert_eq!(stamp(&t(1, 0)), "Dec 1st at 00:28");
        assert_eq!(stamp(&t(2, 12)), "Dec 2nd at 12:28");
        assert_eq!(stamp(&t(3, 9)), "Dec 3rd at 09:28");
        assert_eq!(stamp(&t(11, 9)), "Dec 11th at 09:28");
        assert_eq!(stamp(&t(22, 9)), "Dec 22nd at 09:28");
    }

    #[test]
    fn mpdm_names_list_handles() {
        assert_eq!(mpdm_handles("mpdm-ann--bob--cy-1"), "ann, bob, cy");
        assert_eq!(mpdm_handles("odd"), "odd");
    }
}
