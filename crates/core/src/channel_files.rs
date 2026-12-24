//! The "Files and links" tab of the open conversation (D1 to D5): its files (`files.list`) and
//! the links of its messages (a `has:link` search) as one list, newest first. In memory only;
//! fetching lives in `sync/channel_files.rs`.

use crate::files::{Entry, FileItem, file_item};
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
    /// [`crate::Command::RetryChannelFiles`].
    pub files_error: Option<&'static str>,
    pub links_error: Option<&'static str>,
    /// A line that says why no links are listed.
    pub links_note: Option<&'static str>,
    /// [`crate::Command::LoadMoreChannelFiles`] has something to load, also with no row yet.
    pub more: bool,
    pub loading_more: bool,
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
    pub items: Vec<T>,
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

    /// Adds page `n`. Page 1 again brings the newest: rows older than it stay when it reaches
    /// them, else the list starts over.
    pub fn take(&mut self, n: u32, page: Page<T>) {
        let (next, items, span) = (page.next, page.items, page.span);
        let oldest = span.map(|s| s.0);
        let reaches = match (self.span, oldest) {
            (Some((_, newest)), Some(oldest)) => next.is_some() && newest >= oldest,
            _ => false,
        };
        self.failed = None;
        self.loaded = true;
        if n == 1 && !reaches {
            *self = Source {
                items: Vec::new(),
                span: None,
                next,
                ..Self::none()
            };
        } else if n == 1 {
            self.items.retain(|i| Some(i.at()) < oldest);
            if self.next == Some(1) {
                self.next = next;
            }
        } else {
            self.next = next;
        }
        for i in items {
            if !self.items.iter().any(|o| o.same(&i)) {
                self.items.push(i);
            }
        }
        // Stable: the links of one message keep their order.
        self.items.sort_by_key(|i| std::cmp::Reverse(i.at()));
        self.span = match (self.span, span) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            (a, b) => a.or(b),
        };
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
    /// File `id` was deleted: whether it was here. The files of later pages moved up by one, so
    /// the last page is asked again.
    pub fn gone(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|e| e.file.id != id);
        let gone = self.items.len() < before;
        if gone && let Some(n) = &mut self.next {
            *n = (*n - 1).max(1);
        }
        gone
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

/// Both lists newest first, down to the oldest time neither can still add something above.
pub(crate) fn merge<'a>(files: &'a Source<Entry>, links: &'a Source<Link>) -> Vec<Found<'a>> {
    let bound = files.horizon().max(links.horizon());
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
    pub busy: Busy,
    /// A live change came since page 1 was asked.
    pub stale: bool,
    /// More was asked for while the first pages loaded.
    pub wants_more: bool,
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
            busy: Busy::Idle,
            stale: false,
            wants_more: false,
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

    fn status(&self) -> ViewStatus {
        let links_lost = self.no_links || (!self.links.loaded && self.links.failed.is_some());
        match &self.files.failed {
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

    /// Drops file `id`, deleted, from the lists that show it: whether one did.
    pub(crate) fn file_gone(&mut self, id: &str) -> bool {
        let f = &mut self.views.files;
        let before = f.entries.len();
        f.entries.retain(|e| e.file.id != id);
        let mut gone = f.entries.len() < before;
        if gone {
            self.views.touch();
        }
        if self.channel_files.files.gone(id) {
            self.channel_files.touch();
            gone = true;
        }
        gone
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
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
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
        ChannelFilesView {
            files_error: line(f.files.failed.is_some(), FILES_FAILED),
            links_error: line(f.links.failed.is_some(), LINKS_FAILED),
            links_note: f.no_links.then_some(NO_GROUP_LINKS),
            rows: merge(&f.files, &f.links).into_iter().map(row).collect(),
            more: f.files.open() || f.links.open(),
            loading_more: f.busy == Busy::More,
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
