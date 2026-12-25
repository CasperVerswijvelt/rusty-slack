//! The "Files and links" tab of the open conversation (D1 to D5): its files (`files.list`) and
//! the links of its messages (a `has:link` search) as one list, newest first. In memory only;
//! fetching lives in `sync/channel_files.rs`.

use crate::files::{Entry, FileItem, file_item, step_back};
use crate::link_route::host_and_path;
use crate::model::{Model, Names};
use crate::mrkdwn::{NameLookup, Span, parse_mrkdwn};
use crate::view::ts_num;
use crate::views::ViewStatus;
use crate::workspaces::url_host;
use chrono::TimeZone;
use slack_api::SearchMatch;
use std::sync::Arc;

/// The line under a list whose links cannot be asked for: `in:` cannot name a group DM.
const NO_GROUP_LINKS: &str = "Links are not listed for group messages";
const FILES_FAILED: &str = "Couldn't load files.";
const LINKS_FAILED: &str = "Couldn't load links.";
/// Holds files by their address; never a page.
const FILE_HOST: &str = "files.slack.com";

/// What the pane of the open conversation shows under its header.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChannelTab {
    #[default]
    Messages,
    /// Files and links, in place of the message list and the message box.
    Files,
}

/// A link of a message, ready to draw. [`crate::Command::JumpToMessage`] with its `channel`,
/// `ts` and `thread_ts` goes to the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkItem {
    pub url: String,
    /// The link's label, else the address without its scheme.
    pub title: String,
    pub host: String,
    /// Who sent it; empty while unknown.
    pub sender: String,
    /// When it was sent, such as "Dec 14th at 16:28".
    pub date_label: String,
    pub channel: String,
    pub ts: String,
    pub thread_ts: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChannelFileRow {
    /// [`crate::FilesCommand::Jump`] with the open conversation goes to its message.
    File(FileItem),
    Link(LinkItem),
}

/// The tab's list ([`crate::ViewState::channel_files`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelFilesView {
    /// `Loading` until the first pages answered, `Error` when nothing could be loaded.
    /// [`crate::Command::RetryChannelFiles`] tries again.
    pub status: ViewStatus,
    /// Newest first.
    pub rows: Vec<ChannelFileRow>,
    /// The files (or links) could not be loaded, the others show: offer
    /// [`crate::Command::RetryChannelFiles`] unless `loading_more`. Stays until they answer.
    pub files_error: Option<&'static str>,
    pub links_error: Option<&'static str>,
    /// A line that says why no links are listed.
    pub links_note: Option<&'static str>,
    /// [`crate::Command::LoadMoreChannelFiles`] has something to load, also with no row yet.
    pub more: bool,
    /// More rows, or the files or links that failed, are on their way.
    pub loading_more: bool,
    /// Counts the loads that ended, so a new value means an answer.
    pub answered: u64,
}

/// A place in time: seconds and microseconds.
type At = (i64, u32);

/// An item of a [`Source`].
pub(crate) trait Listed {
    fn at(&self) -> At;
    fn same(&self, other: &Self) -> bool;
}

impl Listed for Entry {
    fn at(&self) -> At {
        (self.created.unwrap_or(0), 0)
    }
    fn same(&self, other: &Self) -> bool {
        self.file.id == other.file.id
    }
}

/// A link of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    pub url: String,
    pub title: String,
    pub user: Option<String>,
    /// The sender's name where the answer says it.
    pub username: Option<String>,
    pub channel: String,
    pub ts: String,
    pub thread_ts: Option<String>,
}

impl Listed for Link {
    fn at(&self) -> At {
        ts_num(&self.ts)
    }
    fn same(&self, other: &Self) -> bool {
        self.ts == other.ts && self.url == other.url
    }
}

/// A page of a [`Source`]. `span`: the oldest and newest time on it, items left out included.
pub(crate) struct Page<T> {
    pub items: Vec<T>,
    pub span: Option<(At, At)>,
    pub next: Option<u32>,
}

/// One of the two paged lists.
pub(crate) struct Source<T> {
    /// As Slack lists them: what page 1 brought, then what the later pages did.
    pub items: Vec<T>,
    /// How many of them are of page 1.
    first: usize,
    /// The oldest and newest time seen.
    span: Option<(At, At)>,
    /// The page to ask next, the failed one after an error; `None` after the last.
    pub next: Option<u32>,
    pub failed: Option<String>,
    /// Page 1 answered.
    pub loaded: bool,
}

/// The oldest and newest of `times`; one without a time says nothing.
pub(crate) fn span_of(times: impl Iterator<Item = At>) -> Option<(At, At)> {
    times.filter(|t| t.0 > 0).fold(None, |s, t| match s {
        Some((a, b)) => Some((t.min(a), t.max(b))),
        None => Some((t, t)),
    })
}

impl<T: Listed> Source<T> {
    /// Nothing asked yet.
    pub fn new() -> Self {
        Source {
            items: Vec::new(),
            first: 0,
            span: None,
            next: Some(1),
            failed: None,
            loaded: false,
        }
    }

    /// Never asked: it holds nothing.
    pub fn none() -> Self {
        Source {
            next: None,
            loaded: true,
            ..Self::new()
        }
    }

    /// Adds page `n`. Page 1 again takes the place of the old one when the two meet, and the
    /// rows of later pages stay; else the list starts over.
    pub fn take(&mut self, n: u32, page: Page<T>) {
        let meets = n == 1 && self.loaded && page.next.is_some() && self.meets(&page);
        if n == 1 && !meets {
            *self = Self::none();
            self.next = page.next;
        } else if self.next == Some(n) {
            self.failed = None;
            self.next = page.next;
        } else if n > 1 {
            // A file was deleted meanwhile: the page before is asked again.
            self.failed = None;
        }
        self.span = match (self.span, page.span) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            (a, b) => a.or(b),
        };
        let mut items: Vec<T> = Vec::new();
        for i in page.items {
            if !items.iter().any(|o| o.same(&i)) {
                items.push(i);
            }
        }
        if n == 1 {
            let old = self.after(&items);
            self.first = items.len();
            items.extend(old);
            self.items = items;
        } else {
            items.retain(|i| !self.items.iter().any(|o| o.same(i)));
            self.items.append(&mut items);
        }
    }

    /// Whether `page`, page 1 again, has a row of the old one, so that nothing between the two
    /// is missed. Without rows on the old one their times say it.
    fn meets(&self, page: &Page<T>) -> bool {
        match (self.first, self.span, page.span) {
            (0, Some((_, newest)), Some((oldest, _))) => newest >= oldest,
            (0, ..) => false,
            (n, ..) => (self.items[..n].iter()).any(|o| page.items.iter().any(|i| i.same(o))),
        }
    }

    /// Takes the rows that follow `new`, page 1 again. A row between two that are still there is
    /// gone; one after them may only have moved to page 2, so it stays.
    fn after(&mut self, new: &[T]) -> Vec<T> {
        let place = |o: &T| new.iter().position(|i| i.same(o));
        let at: Vec<Option<usize>> = self.items.iter().map(place).collect();
        // Rows of page 2 that moved up: the later pages moved with them.
        let up = at[self.first..].iter().take_while(|p| p.is_some()).count();
        if up > 0 {
            step_back(&mut self.next);
        }
        let known = &at[..self.first + up];
        // In another order than before, no place says that a row is gone.
        let gone_before = match known.iter().flatten().is_sorted() {
            true => known.iter().rposition(|p| p.is_some()).unwrap_or(0),
            false => 0,
        };
        let old = std::mem::take(&mut self.items).into_iter().enumerate();
        old.filter(|(i, _)| at[*i].is_none() && *i >= gone_before)
            .map(|(_, o)| o)
            .collect()
    }

    /// Whether it can still bring items. A failed one waits for a retry, holding nothing back.
    fn open(&self) -> bool {
        self.next.is_some() && self.failed.is_none()
    }

    /// The newest time a further page can still bring.
    fn horizon(&self) -> Option<At> {
        self.open().then(|| self.span.map_or(LATEST, |s| s.0))
    }
}

/// Later than any message.
const LATEST: At = (i64::MAX, 0);

impl Source<Entry> {
    /// File `id` was deleted: whether it was here.
    pub fn gone(&mut self, id: &str) -> bool {
        let Some(at) = self.items.iter().position(|e| e.file.id == id) else {
            return false;
        };
        self.items.remove(at);
        self.first -= usize::from(at < self.first);
        step_back(&mut self.next);
        true
    }
}

/// The pages to ask for more rows: of the list that holds the other back, of both when even.
pub(crate) fn ask(files: &Source<Entry>, links: &Source<Link>) -> (Option<u32>, Option<u32>) {
    let (f, l) = (files.horizon(), links.horizon());
    let bound = f.max(l);
    let page = |h: Option<At>, next| if h == bound { next } else { None };
    match bound {
        Some(_) => (page(f, files.next), page(l, links.next)),
        None => (None, None),
    }
}

/// The distinct http(s) links of found message `m`. Links to messages and files of the
/// workspace at `own_host` are left out.
pub(crate) fn links_of(m: &SearchMatch, own_host: &str, names: &impl NameLookup) -> Vec<Link> {
    let (text, _) = crate::search::highlight(&m.text);
    let mut out: Vec<Link> = Vec::new();
    for span in parse_mrkdwn(&text, names) {
        let Span::Link { url, text, .. } = span else {
            continue;
        };
        let Some((host, path, _)) = host_and_path(&url) else {
            continue;
        };
        let own = host.eq_ignore_ascii_case(own_host)
            && (path.starts_with("archives/") || path.starts_with("files/"));
        if own || host.eq_ignore_ascii_case(FILE_HOST) || out.iter().any(|l| l.url == url) {
            continue;
        }
        let title = match text.trim() {
            "" => url_host(&url),
            t if t == url => url_host(&url),
            t => t.to_string(),
        };
        out.push(Link {
            url,
            title,
            user: m.user.clone(),
            username: m.username.clone(),
            channel: m.channel_id.clone(),
            ts: m.ts.clone(),
            thread_ts: m.thread_ts.clone(),
        });
    }
    out
}

/// A row to be.
#[derive(Clone, Copy)]
pub(crate) enum Found<'a> {
    File(&'a Entry),
    Link(&'a Link),
}

impl Found<'_> {
    fn at(&self) -> At {
        match self {
            Found::File(e) => e.at(),
            Found::Link(l) => l.at(),
        }
    }
}

/// Both lists newest first, down to the oldest time neither can still add something above, and
/// at least to `floor`.
fn merge<'a>(
    files: &'a Source<Entry>,
    links: &'a Source<Link>,
    floor: Option<At>,
) -> Vec<Found<'a>> {
    let bound = files.horizon().max(links.horizon());
    let bound = bound.map(|b| floor.map_or(b, |f| b.min(f)));
    let shows = |at: At| bound.is_none_or(|b| at >= b);
    let files = files.items.iter().map(|e| (e.at(), Found::File(e)));
    let links = links.items.iter().map(|l| (l.at(), Found::Link(l)));
    let mut all: Vec<(At, Found)> = files.chain(links).filter(|f| shows(f.0)).collect();
    all.sort_by_key(|f| std::cmp::Reverse(f.0));
    all.into_iter().map(|f| f.1).collect()
}

/// What the tab waits for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Busy {
    #[default]
    Idle,
    /// First pages.
    First,
    More,
}

/// What the built view was made of: names, display and time zone.
type BuiltKey = (u64, (u64, u64), u64, chrono_tz::Tz);

/// The tab of the open conversation, in the model.
pub(crate) struct ChannelFiles {
    pub tab: ChannelTab,
    /// The conversation the lists are of; empty for none.
    pub channel: String,
    pub files: Source<Entry>,
    pub links: Source<Link>,
    /// Links cannot be asked for here.
    pub no_links: bool,
    /// Numbers the lists: an answer for older ones is dropped.
    pub seq: u64,
    /// Counts the loads that ended.
    pub answered: u64,
    pub busy: Busy,
    /// A live change came since page 1 was asked.
    pub stale: bool,
    /// More was asked for while the first pages loaded.
    pub wants_more: bool,
    /// The oldest row that showed when a failed list was asked again: its answer hides none.
    floor: Option<At>,
    generation: u64,
    built: Option<(BuiltKey, Arc<ChannelFilesView>)>,
}

impl Default for ChannelFiles {
    fn default() -> Self {
        ChannelFiles {
            tab: ChannelTab::Messages,
            channel: String::new(),
            files: Source::new(),
            links: Source::new(),
            no_links: false,
            seq: 0,
            answered: 0,
            busy: Busy::Idle,
            stale: false,
            wants_more: false,
            floor: None,
            generation: 0,
            built: None,
        }
    }
}

impl ChannelFiles {
    /// Empties the lists, for `channel`, and shows the messages.
    pub fn reset(&mut self, channel: String, no_links: bool) {
        *self = ChannelFiles {
            channel,
            no_links,
            links: if no_links {
                Source::none()
            } else {
                Source::new()
            },
            seq: self.seq + 1,
            generation: self.generation + 1,
            ..Self::default()
        };
    }

    /// The lists changed: the view is built again.
    pub fn touch(&mut self) {
        self.generation += 1;
    }

    pub fn shows(&self, channel: &str) -> bool {
        self.tab == ChannelTab::Files && self.channel == channel
    }

    /// The rows that show.
    pub fn rows(&self) -> Vec<Found<'_>> {
        merge(&self.files, &self.links, self.floor)
    }

    /// Before a list is asked again: the rows that show stay when it had failed.
    pub fn hold(&mut self) {
        if self.floor.is_some() || self.files.failed.is_some() || self.links.failed.is_some() {
            self.floor = self.rows().last().map(Found::at);
        }
    }

    /// Rows show among which one can still be missing.
    pub fn gaps(&self) -> bool {
        self.floor.is_some() && self.files.horizon().max(self.links.horizon()) > self.floor
    }

    fn status(&self) -> ViewStatus {
        let links_lost = self.no_links || (!self.links.loaded && self.links.failed.is_some());
        match &self.files.failed {
            Some(_) if !self.files.loaded && links_lost && self.busy != Busy::Idle => {
                ViewStatus::Loading
            }
            Some(e) if !self.files.loaded && links_lost => ViewStatus::Error(e.clone()),
            None if !self.files.loaded => ViewStatus::Loading,
            _ if !self.links.loaded && self.links.failed.is_none() => ViewStatus::Loading,
            _ => ViewStatus::Ready,
        }
    }
}

impl Model {
    /// The open conversation goes back to its messages; the lists stay for the next look.
    pub(crate) fn show_messages(&mut self) {
        self.channel_files.tab = ChannelTab::Messages;
    }

    /// Drops file `id`, deleted, from the lists that show it, and notes it for the large view.
    pub(crate) fn file_gone(&mut self, id: &str) {
        Arc::make_mut(&mut self.deleted_files).insert(id.into());
        if self.views.files.gone(id) {
            self.views.touch();
        }
        for s in [&mut self.search, &mut self.search_closed]
            .into_iter()
            .flatten()
        {
            s.file_gone(id);
        }
        if self.channel_files.files.gone(id) {
            self.channel_files.touch();
        }
    }

    /// The tab's list while it shows, built again only when something in it changed.
    pub(crate) fn channel_files_view(
        &mut self,
        tz: chrono_tz::Tz,
    ) -> Option<Arc<ChannelFilesView>> {
        if self.channel_files.tab != ChannelTab::Files {
            return None;
        }
        let key = (
            self.channel_files.generation,
            (self.users.generation, self.channel_names.1),
            self.display_gen,
            tz,
        );
        if let Some((k, view)) = &self.channel_files.built
            && *k == key
        {
            return Some(view.clone());
        }
        let view = Arc::new(self.build_channel_files(tz));
        self.channel_files.built = Some((key, view.clone()));
        Some(view)
    }

    fn build_channel_files(&self, tz: chrono_tz::Tz) -> ChannelFilesView {
        let names = self.names();
        let f = &self.channel_files;
        let row = |found| match found {
            Found::File(e) => ChannelFileRow::File(FileItem {
                // Shared here, also in a conversation the sidebar lacks.
                can_jump: true,
                ..file_item(e, &names, &self.convs, tz)
            }),
            Found::Link(l) => ChannelFileRow::Link(link_item(l, &names, tz)),
        };
        let status = f.status();
        let line = |failed: bool, text| (failed && status == ViewStatus::Ready).then_some(text);
        let files_error = line(f.files.failed.is_some(), FILES_FAILED);
        let links_error = line(f.links.failed.is_some(), LINKS_FAILED);
        let again = f.busy == Busy::First && (files_error.is_some() || links_error.is_some());
        ChannelFilesView {
            files_error,
            links_error,
            links_note: f.no_links.then_some(NO_GROUP_LINKS),
            rows: f.rows().into_iter().map(row).collect(),
            more: f.files.open() || f.links.open(),
            loading_more: f.busy == Busy::More || again,
            answered: f.answered,
            status,
        }
    }
}

fn link_item(l: &Link, names: &Names, tz: chrono_tz::Tz) -> LinkItem {
    let user = l.user.as_deref().and_then(|u| names.user(u));
    let at = tz.timestamp_opt(l.at().0, 0).single();
    LinkItem {
        url: l.url.clone(),
        title: l.title.clone(),
        host: host_and_path(&l.url).map_or_else(String::new, |p| p.0.to_string()),
        sender: user.or_else(|| l.username.clone()).unwrap_or_default(),
        date_label: at.map_or_else(String::new, |t| {
            crate::search_state::stamp(&t, names.clock())
        }),
        channel: l.channel.clone(),
        ts: l.ts.clone(),
        thread_ts: l.thread_ts.clone(),
    }
}

#[cfg(test)]
mod tests;
