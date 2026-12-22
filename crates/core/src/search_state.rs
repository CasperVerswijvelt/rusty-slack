//! Message search: the open search, its pages, and result rows ready to draw.

use crate::media::MediaKey;
use crate::model::{Model, Names};
use crate::mrkdwn::{NameLookup, Span, parse_mrkdwn};
use crate::source::SlackSource;
use crate::sync::{Ctx, SyncError, fetch_users};
use crate::view::{conversation_name, ts_num};
use chrono::TimeZone;
use slack_api::{SearchMatch, SearchPage};
use slack_store::{ConversationKind, ConversationRecord};
use std::collections::{BTreeSet, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// Results asked for per page.
pub(crate) const SEARCH_PAGE: u32 = 20;
/// Shown when a search fails.
const SEARCH_ERROR: &str = "Couldn't search. Try again.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchStatus {
    Loading,
    Done,
    /// Plain words for the user.
    Error(String),
}

/// The open search.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchView {
    /// As typed.
    pub query: String,
    pub status: SearchStatus,
    /// Matches on Slack, all pages.
    pub total: u32,
    /// Another page exists: [`crate::Command::Search`] with the next page appends it.
    pub has_more: bool,
    /// The last page loaded, 0 before the first. The next page, and the retry of a failed
    /// one, is `page + 1`.
    pub page: u32,
    /// Loaded results, page order. Shared until they change.
    pub rows: Arc<Vec<SearchRow>>,
}

impl SearchView {
    /// "1 result", "1,469 results".
    pub fn count_label(&self) -> String {
        match self.total {
            1 => "1 result".into(),
            n => format!("{} results", grouped(n)),
        }
    }

    /// What the header says next to the query: "Searching…" before the first page, the count
    /// once there is one, nothing after a failure.
    pub fn header_label(&self) -> String {
        match &self.status {
            SearchStatus::Loading if self.page == 0 => "Searching\u{2026}".into(),
            SearchStatus::Error(_) => String::new(),
            _ => self.count_label(),
        }
    }

    /// The header title: `Search results for "query"`.
    pub fn title(&self) -> String {
        format!("Search results for \"{}\"", self.query)
    }

    /// The footer under the last result while a page loads.
    pub fn loading_more_label(&self) -> &'static str {
        "Loading more\u{2026}"
    }

    /// The list shows its end (`at_end`) with more results out there and the next page not
    /// asked for yet (`asked`, the page last asked for): ask for it. A failed page is not
    /// asked again here; the retry button does.
    pub fn wants_more(&self, at_end: bool, asked: Option<u32>) -> bool {
        at_end && self.status == SearchStatus::Done && self.has_more && asked != Some(self.page + 1)
    }
}

/// The title bar field's placeholder: "Search Acme", or "Search" without a workspace name.
pub fn search_placeholder(workspace: &str) -> String {
    format!("Search {workspace}").trim_end().to_owned()
}

/// `n` with thousands separated by commas (en-US).
fn grouped(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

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

/// What result rows are built from: generations of the matches, users, channel names, emoji,
/// and the signed-in user.
type RowsKey = (u64, u64, u64, u64, Option<String>);

/// What rows read besides the matches: generations of users, channel names and emoji, and
/// the signed-in user.
pub(crate) type NamesKey = (u64, u64, u64, Option<String>);

/// The search in the model: raw matches, rows built from them on publish.
pub(crate) struct SearchState {
    query: String,
    /// The request whose answer this search waits for.
    seq: u64,
    status: SearchStatus,
    total: u32,
    has_more: bool,
    /// The last page loaded; 0 before the first.
    page: u32,
    matches: Vec<SearchMatch>,
    /// Bumped when `matches` change.
    matches_gen: u64,
    /// Rows and what they were built from.
    rows: Option<(RowsKey, Arc<Vec<SearchRow>>)>,
}

/// Starts request `page` of `query` in `m`: page 1 replaces the search, a later page needs the
/// same query, not loading, with more to load. A failed page keeps the last loaded one, so
/// asking again retries it. Returns the request's sequence number, else `None`.
fn begin(m: &mut Model, query: &str, page: u32) -> Option<u64> {
    if query.trim().is_empty() || page == 0 {
        return None;
    }
    m.search_seq += 1;
    let seq = m.search_seq;
    if page == 1 {
        m.search = Some(SearchState {
            query: query.into(),
            seq,
            status: SearchStatus::Loading,
            total: 0,
            has_more: false,
            page: 0,
            matches: Vec::new(),
            matches_gen: 0,
            rows: None,
        });
        return Some(seq);
    }
    let s = m.search.as_mut()?;
    if s.query != query || s.status == SearchStatus::Loading || !s.has_more || page != s.page + 1 {
        return None;
    }
    s.seq = seq;
    s.status = SearchStatus::Loading;
    Some(seq)
}

/// Keeps `query` among the recent searches. Cache: a failed write is dropped. The text is
/// private: never logged.
fn remember<S>(ctx: &Ctx<S>, query: &str) {
    let store = ctx.store.lock().unwrap();
    let _ = store.touch_search(query, crate::saved::now_secs() * 1000);
    let list = store.searches().unwrap_or_default();
    drop(store);
    ctx.model.lock().unwrap().searches = list;
}

/// The query for Slack: `from:@name` and `in:@name` become user ids when a known user has
/// that handle, display name or real name.
fn api_query(m: &Model, query: &str) -> String {
    let q = crate::search::parse(query);
    crate::search::api_query(&q, &|name| m.users.find_by_name(name))
}

/// [`crate::Command::Search`]: publishes the loading state, then the answer of the newest
/// request only, then again once unknown authors and DM people are fetched.
pub(crate) fn search<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, query: String, page: u32) {
    let (seq, api) = {
        let mut m = ctx.model.lock().unwrap();
        let Some(seq) = begin(&mut m, &query, page) else {
            return;
        };
        (seq, api_query(&m, &query))
    };
    if page == 1 {
        remember(ctx, &query);
    }
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = ctx.source.search(&api, page).await;
        let users = {
            let mut m = ctx.model.lock().unwrap();
            let Some(s) = m.search.as_mut().filter(|s| s.seq == seq) else {
                return;
            };
            match r {
                Ok(p) => {
                    let users = people(&p.matches);
                    s.answered(p, page);
                    users
                }
                Err(e) => {
                    s.status = SearchStatus::Error(SEARCH_ERROR.into());
                    drop(m);
                    if matches!(e, slack_api::Error::InvalidAuth) {
                        return ctx.fail(e.into());
                    }
                    return ctx.publish();
                }
            }
        };
        ctx.publish();
        if let Err(e) = resolve(&ctx, users).await {
            ctx.fail(e);
        }
    });
}

/// Fetches the people among `ids` not known yet, then publishes when any arrived.
async fn resolve<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    ids: BTreeSet<String>,
) -> Result<(), SyncError> {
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

/// [`crate::Command::CloseSearch`]: an answer still on its way is dropped.
pub(crate) fn close(m: &mut Model) {
    m.search = None;
    m.search_seq += 1;
}

impl SearchState {
    /// A loaded match in conversation `channel`.
    pub fn match_in(&self, channel: &str) -> Option<&SearchMatch> {
        self.matches.iter().find(|m| m.channel_id == channel)
    }

    fn answered(&mut self, p: SearchPage, page: u32) {
        if page == 1 {
            self.matches.clear();
        }
        let seen: HashSet<(String, String)> = self
            .matches
            .iter()
            .map(|m| (m.channel_id.clone(), m.ts.clone()))
            .collect();
        self.matches.extend(
            p.matches
                .into_iter()
                .filter(|m| !seen.contains(&(m.channel_id.clone(), m.ts.clone()))),
        );
        self.page = page;
        self.total = p.total;
        self.has_more = page < p.pages;
        self.status = SearchStatus::Done;
        self.matches_gen += 1;
    }

    /// The view; rows build again only when their matches or `names_key` changed.
    pub fn view(
        &mut self,
        names: &Names,
        convs: &[ConversationRecord],
        names_key: NamesKey,
        tz: chrono_tz::Tz,
    ) -> SearchView {
        let (users, channels, emoji, me) = names_key;
        let key = (self.matches_gen, users, channels, emoji, me);
        let rows = match &self.rows {
            Some((k, rows)) if *k == key => rows.clone(),
            _ => {
                let rows: Arc<Vec<SearchRow>> = Arc::new(
                    self.matches
                        .iter()
                        .map(|m| row(m, names, convs, tz))
                        .collect(),
                );
                self.rows = Some((key, rows.clone()));
                rows
            }
        };
        SearchView {
            query: self.query.clone(),
            status: self.status.clone(),
            total: self.total,
            has_more: self.has_more,
            page: self.page,
            rows,
        }
    }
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
    fn counts_group_thousands() {
        let v = |total| SearchView {
            query: String::new(),
            status: SearchStatus::Done,
            total,
            has_more: false,
            page: 1,
            rows: Arc::default(),
        };
        assert_eq!(v(1).count_label(), "1 result");
        assert_eq!(v(42).count_label(), "42 results");
        assert_eq!(v(1000).count_label(), "1,000 results");
        assert_eq!(v(1469).count_label(), "1,469 results");
        assert_eq!(v(1_234_567).count_label(), "1,234,567 results");
    }

    #[test]
    fn header_says_what_is_going_on() {
        let mut v = SearchView {
            query: "x".into(),
            status: SearchStatus::Loading,
            total: 0,
            has_more: false,
            page: 0,
            rows: Arc::default(),
        };
        assert_eq!(v.header_label(), "Searching\u{2026}");
        v.page = 1;
        v.total = 40;
        assert_eq!(v.header_label(), "40 results");
        v.status = SearchStatus::Error("no".into());
        assert_eq!(v.header_label(), "");
    }

    #[test]
    fn wants_more_asks_once_at_the_end() {
        let mut v = SearchView {
            query: "x".into(),
            status: SearchStatus::Done,
            total: 40,
            has_more: true,
            page: 1,
            rows: Arc::default(),
        };
        assert!(v.wants_more(true, None));
        assert!(!v.wants_more(false, None), "not at the end");
        assert!(!v.wants_more(true, Some(2)), "page 2 already asked");
        assert!(v.wants_more(true, Some(1)));
        v.status = SearchStatus::Loading;
        assert!(!v.wants_more(true, None));
        v.status = SearchStatus::Error("no".into());
        assert!(!v.wants_more(true, Some(1)), "retry is the button's");
        v.status = SearchStatus::Done;
        v.has_more = false;
        assert!(!v.wants_more(true, None));
    }

    #[test]
    fn title_and_placeholder() {
        let v = SearchView {
            query: "in:#dev ship".into(),
            status: SearchStatus::Done,
            total: 0,
            has_more: false,
            page: 1,
            rows: Arc::default(),
        };
        assert_eq!(v.title(), "Search results for \"in:#dev ship\"");
        assert_eq!(search_placeholder("Acme"), "Search Acme");
        assert_eq!(search_placeholder(""), "Search");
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
