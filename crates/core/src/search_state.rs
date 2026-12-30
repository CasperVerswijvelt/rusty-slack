//! The open search: its tabs, their pages, and result rows ready to draw.
//!
//! [`crate::Command::Search`]: Searches for `query` as typed (modifiers such as `from:@name` included; Channels and
//! People use its plain words only). Page 1 of another query starts every tab over, shows
//! `tab` and loads only that one; so does page 1 of the open tab again, except that after
//! a failed first page it retries that page alone. Page 1 of another tab of the same query
//! shows that tab, which loads the first time only. A later page appends to `tab`, and
//! only follows its last loaded one while [`crate::TabState::has_more`]. A blank query does
//! nothing.

use crate::channels::{BrowserRow, Channels, PersonRow};
use crate::files::{Entry, FileItem};
use crate::model::Model;
use crate::search::Filter;
use crate::search_filters::{Known, PeopleOptions};
use crate::search_tabs::{SearchStatus, SearchTab, TabState};
use crate::source::SlackSource;
use crate::sync::{Ctx, SyncError, load_channel_list, load_known, user_record};
use slack_api::{SearchMatch, SearchSort};
use slack_store::UserRecord;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

pub(crate) mod left_out;
mod refine;
pub(crate) mod rows;

#[cfg(test)]
use crate::mrkdwn::{NameLookup, Span};
#[cfg(test)]
use chrono::TimeZone;
pub(crate) use refine::{left_out_command, only_mine, people_options, refine};
#[cfg(test)]
use rows::spans;
pub(crate) use rows::{Parts, day_label, full_stamp, mpdm_handles, ordinal, stamp};
pub use rows::{SearchRow, SearchSpan};

/// Results asked for per page.
pub(crate) const SEARCH_PAGE: u32 = 20;
/// Asked again beyond what covers the deletes: one for a page built after a delete, one for an
/// event that comes an answer late.
const LATE_DELETE_PAGES: u32 = 2;
/// Shown when a search fails.
const SEARCH_ERROR: &str = "Couldn't search.";

/// What rows read besides their data: generations of what names them, the signed-in user, and
/// [`Model::status_key`] for the rows that show a status.
type RowsKey = (u64, u64, u64, Option<String>, u64, (u64, i64), (u64, bool));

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

/// Lower case name to the id it means, `None` for nobody.
pub(crate) type Pins = HashMap<String, Option<String>>;

/// One tab in the model: raw results, rows built from them on publish.
struct Tab<D, T> {
    /// The request whose answer this tab waits for; 0 for none.
    seq: u64,
    state: TabState,
    data: Vec<D>,
    /// Where the results the last page added begin in `data`.
    added: usize,
    /// Results deleted since a page was asked: the later ones moved up by so many.
    gone: u32,
    /// How many of those the page being asked again makes up for; 0 for a new page.
    covering: u32,
    /// Keys of the results deleted in this search: a lagging index may list them again.
    deleted: HashSet<(String, String)>,
    /// Those deleted while the last page asked was on its way, not counted in `gone`: that page
    /// may have been made before.
    unlisted: HashSet<(String, String)>,
    /// A listed result was deleted since the last page was asked.
    shifted_since: bool,
    /// Rows and what they were built from; `None` once `data` changed.
    rows: Option<(RowsKey, Arc<Vec<T>>)>,
}

impl<D, T> Default for Tab<D, T> {
    fn default() -> Self {
        Tab {
            seq: 0,
            state: TabState::default(),
            data: Vec::new(),
            added: 0,
            gone: 0,
            covering: 0,
            deleted: HashSet::new(),
            unlisted: HashSet::new(),
            shifted_since: false,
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
        // Page 1 asked again merges: the list stays.
        if page == 1 && self.covering == 0 {
            self.data.clear();
            self.gone = 0;
        }
        self.gone -= std::mem::take(&mut self.covering).min(self.gone);
        // Left out below, so the later results moved up. Each counts once.
        for d in &a.data {
            self.gone += u32::from(self.unlisted.remove(&d.key()));
        }
        let mut seen: HashSet<_> = self.data.iter().map(Hit::key).collect();
        let deleted = &self.deleted;
        self.added = self.data.len();
        self.data.extend(
            a.data
                .into_iter()
                .filter(|d| !deleted.contains(&d.key()) && seen.insert(d.key())),
        );
        self.rows = None;
        self.state = TabState {
            status: SearchStatus::Done,
            total: a.total,
            has_more: a.has_more || self.shifted_since,
            page,
            answered: self.seq,
            settled: self.state.settled + 1,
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
    /// The order of Messages and Files.
    sort: SearchSort,
    /// The Channels tab lists only the channels you are in.
    only_mine: bool,
    /// The results of left out channels show, for this query.
    show_left_out: bool,
    /// The last [`crate::Command::SearchPeopleOptions`].
    people_options: Option<PeopleOptions>,
    /// What each name of a `from:` or `in:@` (lower case) meant when first pinned, `None` for
    /// nobody, so users loaded later never make it another person. A refine and the same query
    /// sent again keep the resolved ones while the person still has the name and look again for
    /// the rest, as a retry of a failed first page does unless another tab has a page asked with
    /// them. Another query submitted starts with none.
    pins: Pins,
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
        sort: SearchSort,
    },
}

/// [`crate::Command::Search`] in `m`; `None` when there is nothing to do. Page 1 of another
/// query, or of the open tab again, starts every tab over. Page 1 of another tab shows that
/// tab, which loads when it never did. A failed page keeps the last loaded one, so asking for
/// the page after it retries.
fn begin(m: &mut Model, query: &str, tab: SearchTab, page: u32) -> Option<Load> {
    if page == 0 {
        return None;
    }
    if query.trim().is_empty() {
        return refine::blank_tab(m, tab, page);
    }
    let fresh = m.search.is_none();
    let named = still_named(m);
    let open = m.search.as_mut().filter(|s| s.query == query);
    if page > 1 {
        let s = open?.state(tab, &m.channels);
        let next = s.status != SearchStatus::Loading && s.has_more && page == s.page + 1;
        if !next {
            return None;
        }
        // Deletions moved unseen results onto pages already loaded: those are asked again,
        // as [`crate::files::step_back`] does for the Files list. Only files are deleted.
        let gone = match (tab, m.search.as_ref()) {
            (SearchTab::Files, Some(s)) => s.files.gone,
            _ => 0,
        };
        let back = match gone {
            0 => 0,
            n => n.div_ceil(SEARCH_PAGE) + LATE_DELETE_PAGES,
        };
        let load = start(m, tab, page.saturating_sub(back).max(1));
        if let Some(s) = m.search.as_mut().filter(|_| gone > 0) {
            s.files.covering = gone;
        }
        return load;
    }
    match open {
        Some(s) if s.tab != tab => {
            s.tab = tab;
            if s.state(tab, &m.channels).status != SearchStatus::Idle {
                return Some(Load::Show);
            }
            // Not loaded yet: asked with the names as they are now.
            s.before_retry(tab, named);
        }
        Some(s) if s.state(tab, &m.channels).first_failed() => s.before_retry(tab, named),
        _ => {
            let mut next = SearchState::after(m.search.as_ref(), query, tab);
            // Closed and submitted again: what was shown stays shown.
            let closed = m.search_closed.as_ref().filter(|s| s.query == query);
            next.show_left_out |= m.search.is_none() && closed.is_some_and(|s| s.show_left_out);
            // Sent again unchanged: the same people.
            if m.search.as_ref().is_some_and(|s| s.query == query) {
                next.pins = named;
            }
            m.search = Some(next);
            m.search_closed = None;
            // A new page is a place in history; a new query in the open one is not.
            if fresh {
                m.history.push_search(m.views.side);
            }
        }
    }
    start(m, tab, 1)
}

/// The pins of the open search whose person still has that name.
fn still_named(m: &Model) -> Pins {
    let known = Known::of(m);
    let mut pins = m.search.as_ref().map_or_else(Pins::new, |s| s.pins.clone());
    pins.retain(|name, id| id.as_deref().is_some_and(|id| known.carries(id, name)));
    pins
}

/// Marks page `page` of `tab` as loading.
fn start(m: &mut Model, tab: SearchTab, page: u32) -> Option<Load> {
    pin_names(m);
    let s = m.search.as_mut()?;
    // All cleared: nothing is asked.
    if s.query.is_empty() {
        return Some(Load::Show);
    }
    let sort = s.sort;
    if tab == SearchTab::Files {
        s.files.covering = 0;
        s.files.unlisted.clear();
        s.files.shifted_since = false;
    }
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
            answered: 0,
            settled: 0,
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
        sort,
    })
}

/// Keeps `query` among the recent searches. Cache: a failed write is dropped. The text is
/// private: never logged.
fn remember<S>(ctx: &Ctx<S>, query: &str) {
    let store = ctx.store.lock().unwrap();
    let _ = store.touch_search(query, crate::saved::now_secs() * 1000);
    let list = store.searches();
    drop(store);
    match list {
        Ok(list) => ctx.model.lock().unwrap().searches = list,
        Err(e) => ctx.disk.failed(&e),
    }
}

/// The query for Slack: `from:@name` and `in:@name` become user ids as [`Known::id`] reads them.
pub(crate) fn api_query(m: &Model, query: &str) -> String {
    let q = crate::search::parse(query);
    let known = Known::of(m);
    crate::search::api_query(&q, &|name| known.id(name))
}

/// Pins the names of the open search not pinned yet to what they mean now, loading a person only the
/// cache has so the chip and the rows can name them.
fn pin_names(m: &mut Model) {
    let Some(s) = m.search.as_ref() else { return };
    let filters = crate::search::parse(&s.query).filters;
    let found: Vec<(String, Option<String>, Option<UserRecord>)> = {
        let known = Known::of(m);
        let names = filters.iter().filter_map(|f| match f {
            Filter::From { name, .. } | Filter::With { name } => Some(name.as_str()),
            Filter::In { name, .. } => name.strip_prefix('@'),
            _ => None,
        });
        names
            .map(|n| {
                let id = known.id(n);
                let user = id
                    .as_deref()
                    .filter(|id| !m.users.contains_key(id))
                    .and_then(|id| known.user(id));
                (n.to_ascii_lowercase(), id, user.cloned())
            })
            .collect()
    };
    for (name, id, user) in found {
        if let Some(u) = user {
            m.users.insert(u.id.clone(), u);
        }
        if let Some(s) = m.search.as_mut() {
            s.pins.entry(name).or_insert(id);
        }
    }
}

/// [`crate::Command::SearchTab`]: the open search's `tab` from its first page. It was run or
/// refined already, so it is not remembered again.
pub(crate) fn show_tab<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, tab: SearchTab) {
    let load = { press(&mut ctx.model.lock().unwrap(), tab) };
    run(ctx, load);
}

/// Nothing for the tab already shown unless it has to load: pressed twice before the page
/// showed it, the run goes on as it is.
fn press(m: &mut Model, tab: SearchTab) -> Option<Load> {
    let s = m.search.as_ref()?;
    let state = s.state(tab, &m.channels);
    if s.tab == tab && state.status != SearchStatus::Idle && !state.first_failed() {
        return None;
    }
    let query = s.query.clone();
    begin(m, &query, tab, 1)
}

/// [`crate::Command::Search`]: publishes the loading state, then the answer of the tab's newest
/// request only, then again once unknown authors and DM people are fetched.
pub(crate) fn search<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    query: String,
    tab: SearchTab,
    page: u32,
) {
    if page == 1 {
        // What a name means is settled at page 1: the cached people count too.
        load_known(ctx);
    }
    let load = begin(&mut ctx.model.lock().unwrap(), &query, tab, page);
    if page == 1 && load.is_some() && !query.trim().is_empty() {
        remember(ctx, &query);
    }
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
            sort,
        }) => {
            ctx.publish();
            tokio::spawn(fetch(ctx.clone(), tab, seq, page, query, sort));
        }
    }
}

async fn fetch<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    tab: SearchTab,
    seq: u64,
    page: u32,
    query: String,
    sort: SearchSort,
) {
    match tab {
        SearchTab::Messages => {
            let r = ctx.source.search_sorted(&query, page, sort).await;
            let r = r.map(|p| Answer {
                people: people(&p.matches),
                total: Some(p.total),
                has_more: page < p.pages,
                data: p.matches,
            });
            finish(&ctx, |s| &mut s.messages, seq, page, r).await;
        }
        SearchTab::Files => {
            let r = match sort {
                SearchSort::Relevant => ctx.source.search_files(&query, page).await,
                _ => ctx.source.search_files_sorted(&query, page, sort).await,
            };
            let r = r.map(|p| Answer {
                people: p.files.iter().filter_map(|f| f.user.clone()).collect(),
                total: p.total,
                has_more: p.has_more,
                data: p.files.into_iter().map(found_file).collect(),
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

/// A search row names no conversation, in any order; only some answers say one.
fn found_file(f: slack_api::FileEntry) -> Entry {
    // `places` stays: what leaving a channel out reads.
    Entry {
        channel: None,
        ..Entry::from(f)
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
        .inspect_err(|_| {
            t.state.status = SearchStatus::Error(SEARCH_ERROR.into());
            t.state.settled += 1;
        })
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
    ctx.know_users(ids).await?;
    // Also without a call: users loaded from the cache may have changed the rows.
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
        m.close_right_pane();
        m.open.window.thread_highlight = None;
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

impl SearchState {
    fn new(query: &str, tab: SearchTab) -> SearchState {
        SearchState {
            query: query.into(),
            words: crate::search::plain_words(&crate::search::parse(query)),
            tab,
            sort: SearchSort::default(),
            only_mine: false,
            show_left_out: false,
            people_options: None,
            pins: Pins::new(),
            messages: Tab::default(),
            files: Tab::default(),
            channels: Tab::default(),
            people: Tab::default(),
        }
    }

    /// The search of another query, keeping how the page was set.
    fn after(old: Option<&SearchState>, query: &str, tab: SearchTab) -> SearchState {
        SearchState {
            sort: old.map(|s| s.sort).unwrap_or_default(),
            only_mine: old.is_some_and(|s| s.only_mine),
            show_left_out: old.is_some_and(|s| s.show_left_out && s.query == query),
            ..SearchState::new(query, tab)
        }
    }

    /// Before the first page of `tab` is asked, again after a failure or for the first time: the pins become `named`
    /// ([`still_named`]), so the rest is looked for again, unless Messages or Files has a page
    /// asked with the old ones. A person who lost their name is never kept: those tabs start
    /// over instead.
    fn before_retry(&mut self, tab: SearchTab, named: Pins) {
        let mut pinned = self.pins.iter().filter(|(_, id)| id.is_some());
        if pinned.any(|(name, _)| !named.contains_key(name)) {
            self.messages = Tab::default();
            self.files = Tab::default();
            self.pins = named;
            return;
        }
        let asked = |t, s: &TabState| t != tab && (s.page > 0 || s.status == SearchStatus::Loading);
        if !asked(SearchTab::Messages, &self.messages.state)
            && !asked(SearchTab::Files, &self.files.state)
        {
            self.pins = named;
        }
    }

    /// As typed.
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn pins(&self) -> &Pins {
        &self.pins
    }

    pub fn set_people_options(&mut self, options: PeopleOptions) {
        self.people_options = Some(options);
    }

    /// A loaded match in conversation `channel`.
    pub fn match_in(&self, channel: &str) -> Option<&SearchMatch> {
        self.messages.data.iter().find(|m| m.channel_id == channel)
    }

    /// File `id` among the loaded results.
    pub fn file(&self, id: &str) -> Option<&Entry> {
        self.files.data.iter().find(|e| e.file.id == id)
    }

    /// File `id` was deleted: it leaves the results, and the next load asks again for what
    /// moved up.
    pub fn file_gone(&mut self, id: &str) {
        let t = &mut self.files;
        let key = (id.to_string(), String::new());
        let new = t.deleted.insert(key.clone());
        let before = t.data.len();
        t.data.retain(|e| e.file.id != id);
        if t.data.len() == before {
            if new && t.state.status == SearchStatus::Loading {
                t.unlisted.insert(key);
            }
            return;
        }
        t.rows = None;
        t.gone += 1;
        t.shifted_since = true;
        t.state.has_more = true;
        t.state.total = t.state.total.map(|n| n.saturating_sub(1));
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
        match &c.open.error {
            _ if c.open.loading => self.channels.state.clone(),
            Some(e) => TabState {
                status: SearchStatus::Error(e.clone()),
                ..TabState::default()
            },
            None => TabState {
                status: SearchStatus::Done,
                // Part of the team's channels: how many match is not known.
                total: (!c.open.partial()).then_some(rows as u32),
                has_more: false,
                page: 1,
                answered: 0,
                settled: 0,
                partial: c.open.partial(),
            },
        }
    }
}

#[cfg(test)]
mod name_tests;
#[cfg(test)]
mod tests;
