//! Previous and next in the large view: the pictures and videos of the list the viewer was
//! opened from, in listed order. Items are found by channel, ts and id (a file's, or a
//! [`picture_key`]), never by place, so the place follows the shown one as the list changes.
//! [`Gallery::update`] rebuilds from a [`ViewState`]: call it when the view changes, not per
//! frame.

use crate::search_tabs::{SearchStatus, SearchTab};
use crate::view::{MessageRow, ts_num};
use crate::{
    ClipKind, Command, FileItem, FilesCommand, ImageViewer, MediaKey, SendState, ViewState,
    ViewerKind,
};
use std::collections::HashMap;
use std::sync::Arc;

/// The most pages one press asks for before it gives up.
const PAGE_LIMIT: u8 = 5;

/// The id of picture `id` of message `ts` in the viewer: `id` is [`attachment_picture_id`] or
/// one of [`BlockPictureIds`].
pub fn picture_key(ts: &str, id: &str) -> String {
    format!("pic-{ts}-{id}")
}

/// The picture id of attachment `id`.
pub fn attachment_picture_id(id: i64) -> String {
    format!("a{id}")
}

/// The picture ids of the image blocks of one list of blocks, asked in order: a picture is
/// named by its URL and how many of the same came before, not by its place, so its fold
/// survives blocks coming and going around it.
#[derive(Debug, Default)]
pub struct BlockPictureIds(HashMap<String, usize>);

impl BlockPictureIds {
    pub fn id(&mut self, url: &str) -> String {
        let n = self.0.entry(url.to_string()).or_default();
        let id = match *n {
            0 => format!("b{url}"),
            n => format!("b{url}#{n}"),
        };
        *n += 1;
        id
    }
}

/// How the paging of the open conversation stands, in one direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageState {
    pub loading: bool,
    /// The last page asked for did not arrive.
    pub failed: bool,
    /// Counts the requests that ended, so a new value means an answer.
    pub answered: u64,
}

/// The list the viewer was opened from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryList {
    /// A message of the open conversation.
    Conversation,
    /// A message of the open thread.
    Thread,
    /// The Files view.
    FilesView,
    /// The open conversation's "Files and links" tab.
    ChannelFiles,
    /// The files tab of the search.
    SearchFiles,
}

/// A direction: up or down the list as it is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
    Previous,
    Next,
}

/// How the button of a direction stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryButton {
    Disabled,
    Enabled,
    /// Enabled and waiting for the page the press asked for.
    Loading,
}

/// What a press or a view change asks of the app.
#[derive(Debug, Clone, PartialEq)]
pub enum GalleryStep {
    Stay,
    /// Show this in the viewer and announce [`Gallery::announcement`].
    Show(Box<ImageViewer>),
    /// Send this: it loads the next page to look in.
    Load(Command),
}

/// [`GalleryList`] with what tells whether the view still holds it.
#[derive(Debug, Clone)]
enum Home {
    Conversation(String),
    Thread(String, String),
    FilesView,
    ChannelFiles(Option<String>),
    Search(String),
}

/// How one direction can get more.
#[derive(Debug, Clone)]
struct Paging {
    /// There may be more, also after a failure.
    more: bool,
    at: PageState,
    load: Command,
}

#[derive(Debug, Clone, Copy)]
struct Wait {
    toward: Toward,
    asked: u8,
    answered: u64,
}

/// The sequence around the shown item. Dropping it (the viewer closed) cancels a wait.
#[derive(Debug, Clone)]
pub struct Gallery {
    home: Home,
    /// Pictures of link previews are items: they are drawn.
    link_previews: bool,
    /// Listed order; the shown one is always among them, also once deleted.
    items: Vec<ImageViewer>,
    at: usize,
    /// The shown item left the list: it goes once the view steps off it.
    left: bool,
    previous: Option<Paging>,
    next: Option<Paging>,
    wait: Option<Wait>,
}

impl Gallery {
    /// The sequence of `list` around `shown`, the viewer just opened. `None` when `shown` is
    /// no picture or video of it. `link_previews` is the setting: what it hides is no item.
    pub fn open(
        list: GalleryList,
        shown: &ImageViewer,
        view: &ViewState,
        link_previews: bool,
    ) -> Option<Gallery> {
        if !matches!(shown.kind, ViewerKind::Picture | ViewerKind::Video) {
            return None;
        }
        let channel = shown.channel.clone();
        let home = match list {
            GalleryList::Conversation => Home::Conversation(channel),
            GalleryList::Thread => Home::Thread(channel, view.thread.as_ref()?.root_ts.clone()),
            GalleryList::FilesView => Home::FilesView,
            GalleryList::ChannelFiles => Home::ChannelFiles(view.selected.clone()),
            GalleryList::SearchFiles => Home::Search(view.search.as_ref()?.query.clone()),
        };
        let (items, previous, next) = listing(&home, view, link_previews)?;
        let at = items.iter().position(|v| same(v, shown))?;
        Some(Gallery {
            home,
            link_previews,
            items,
            at,
            left: false,
            previous,
            next,
            wait: None,
        })
    }

    /// Takes a changed view: the sequence, and what a waiting press does now.
    pub fn update(&mut self, view: &ViewState) -> GalleryStep {
        match listing(&self.home, view, self.link_previews) {
            Some((items, previous, next)) => {
                self.take(items);
                (self.previous, self.next) = (previous, next);
            }
            // The list is not there now: what is known stays.
            None => (self.previous, self.next) = (None, None),
        }
        self.resume()
    }

    fn resume(&mut self) -> GalleryStep {
        let Some(mut wait) = self.wait.take() else {
            return GalleryStep::Stay;
        };
        if let Some(i) = self.neighbour(wait.toward) {
            return self.show(i);
        }
        let Some(p) = self.paging(wait.toward) else {
            return GalleryStep::Stay;
        };
        let (more, at) = (p.more, p.at);
        if at.answered == wait.answered {
            if more || at.loading {
                self.wait = Some(wait);
            }
            return GalleryStep::Stay;
        }
        if at.failed || !more {
            return GalleryStep::Stay;
        }
        wait.answered = at.answered;
        // Another request runs already: its answer is looked at first.
        if at.loading {
            self.wait = Some(wait);
            return GalleryStep::Stay;
        }
        if wait.asked >= PAGE_LIMIT {
            return GalleryStep::Stay;
        }
        wait.asked += 1;
        let load = p.load.clone();
        self.wait = Some(wait);
        GalleryStep::Load(load)
    }

    /// The button or key of `toward`. Another press than the waiting one ends that wait.
    pub fn press(&mut self, toward: Toward) -> GalleryStep {
        if self.wait.is_some_and(|w| w.toward == toward) {
            return GalleryStep::Stay;
        }
        self.wait = None;
        if let Some(i) = self.neighbour(toward) {
            return self.show(i);
        }
        let Some(p) = self.paging(toward).filter(|p| p.more || p.at.loading) else {
            return GalleryStep::Stay;
        };
        let (at, load) = (p.at, p.load.clone());
        self.wait = Some(Wait {
            toward,
            asked: 1,
            answered: at.answered,
        });
        match at.loading {
            true => GalleryStep::Stay,
            false => GalleryStep::Load(load),
        }
    }

    /// Gives up a waiting press: its page no longer steps.
    pub fn cancel_wait(&mut self) {
        self.wait = None;
    }

    /// The shown item's file is about to be deleted by you: steps to the next loaded one, or the
    /// previous without one, and drops the file. `None` when it stood alone: close the viewer.
    pub fn step_off(&mut self) -> Option<ImageViewer> {
        let file = self.shown().file_id.clone();
        let stays = |v: &&ImageViewer| v.file_id != file;
        let after = self.items[self.at..].iter().find(stays);
        let to = after.or_else(|| self.items[..self.at].iter().rfind(stays));
        let to = to?.clone();
        self.items.retain(|v| v.file_id != file);
        self.at = self.items.iter().position(|v| same(v, &to))?;
        (self.left, self.wait) = (false, None);
        Some(to)
    }

    /// The shown item.
    pub fn shown(&self) -> &ImageViewer {
        &self.items[self.at]
    }

    /// The shown item's place from 1, and how many are loaded.
    pub fn place(&self) -> (usize, usize) {
        (self.at + 1, self.items.len())
    }

    /// The loaded neighbour, if there is one.
    pub fn peek(&self, toward: Toward) -> Option<&ImageViewer> {
        self.neighbour(toward).map(|i| &self.items[i])
    }

    pub fn button(&self, toward: Toward) -> GalleryButton {
        let paging = || self.paging(toward).is_some_and(|p| p.more || p.at.loading);
        match self.wait {
            Some(w) if w.toward == toward => GalleryButton::Loading,
            _ if self.neighbour(toward).is_some() || paging() => GalleryButton::Enabled,
            _ => GalleryButton::Disabled,
        }
    }

    /// There is something to step to: the buttons and the count show.
    pub fn steps(&self) -> bool {
        let off = |t| self.button(t) == GalleryButton::Disabled;
        self.items.len() > 1 || !off(Toward::Previous) || !off(Toward::Next)
    }

    /// "3 of 7", for the header.
    pub fn count_label(&self) -> Option<String> {
        let (n, of) = self.place();
        self.steps().then(|| format!("{n} of {of}"))
    }

    /// "cat.png, 3 of 7", for a screen reader after a step.
    pub fn announcement(&self) -> String {
        let (n, of) = self.place();
        format!("{}, {n} of {of}", self.shown().spoken_name())
    }

    /// The images to load ahead: each neighbour's at display size (a video's still), never an
    /// original.
    pub fn fetch_ahead(&self) -> Vec<MediaKey> {
        [Toward::Previous, Toward::Next]
            .into_iter()
            .filter_map(|t| self.peek(t))
            .map(|v| v.key.clone())
            .filter(|k| !k.0.is_empty())
            .collect()
    }

    fn neighbour(&self, toward: Toward) -> Option<usize> {
        match toward {
            Toward::Previous => self.at.checked_sub(1),
            Toward::Next => Some(self.at + 1).filter(|i| *i < self.items.len()),
        }
    }

    fn paging(&self, toward: Toward) -> Option<&Paging> {
        match toward {
            Toward::Previous => self.previous.as_ref(),
            Toward::Next => self.next.as_ref(),
        }
    }

    fn show(&mut self, mut i: usize) -> GalleryStep {
        if std::mem::take(&mut self.left) {
            self.items.remove(self.at);
            i -= usize::from(i > self.at);
        }
        self.at = i;
        GalleryStep::Show(Box::new(self.items[i].clone()))
    }

    /// Takes the list as it is now. A shown item that left it stays beside what stood beside
    /// it.
    fn take(&mut self, mut items: Vec<ImageViewer>) {
        let at = {
            let places: HashMap<_, _> = items.iter().enumerate().map(|(i, v)| (id(v), i)).collect();
            let shown = &self.items[self.at];
            match places.get(&id(shown)) {
                Some(&i) => Ok(i),
                None => {
                    let place = |v: &ImageViewer| places.get(&id(v)).copied();
                    let after = self.items[..self.at].iter().rev().find_map(place);
                    let before = || self.items[self.at + 1..].iter().find_map(place);
                    // Nothing that stood beside it is left: by time, at the top of a file
                    // list.
                    let by_time = || {
                        let when = ts_num(&shown.ts);
                        match shown.ts.is_empty() {
                            true => 0,
                            false => items.partition_point(|v| ts_num(&v.ts) <= when),
                        }
                    };
                    Err(after.map(|i| i + 1).or_else(before).unwrap_or_else(by_time))
                }
            }
        };
        self.left = at.is_err();
        self.at = match at {
            Ok(i) => i,
            Err(i) => {
                items.insert(i, self.items.swap_remove(self.at));
                i
            }
        };
        self.items = items;
    }
}

fn id(v: &ImageViewer) -> (&str, &str, &str) {
    (&v.channel, &v.ts, &v.file_id)
}

fn same(a: &ImageViewer, b: &ImageViewer) -> bool {
    id(a) == id(b)
}

type Listing = (Vec<ImageViewer>, Option<Paging>, Option<Paging>);

/// What `home` lists now, without deleted files; `None` when the view does not hold it.
fn listing(home: &Home, view: &ViewState, link_previews: bool) -> Option<Listing> {
    let (mut items, previous, next) = match home {
        Home::Conversation(channel) => {
            view.selected.as_ref().filter(|s| *s == channel)?;
            let older = Paging {
                more: view.has_older || view.older.failed,
                at: view.older,
                load: Command::LoadOlder,
            };
            let newer = Paging {
                more: view.has_newer,
                at: view.newer,
                load: Command::LoadNewer {
                    channel: channel.clone(),
                },
            };
            let items = of_rows(channel, &view.messages, link_previews);
            (items, Some(older), Some(newer))
        }
        Home::Thread(channel, root) => {
            let thread = view.thread.as_ref();
            let thread = thread.filter(|t| t.channel == *channel && t.root_ts == *root)?;
            (of_rows(channel, &thread.rows, link_previews), None, None)
        }
        Home::FilesView => {
            let files = view.files_of(GalleryList::FilesView)?;
            let bar = &view.files_bar;
            let more = Paging {
                more: bar.has_more,
                at: PageState {
                    loading: bar.loading_more,
                    failed: bar.more_error.is_some(),
                    answered: bar.answered,
                },
                load: Command::Files(FilesCommand::LoadMore),
            };
            (of_files(files), None, Some(more))
        }
        Home::ChannelFiles(channel) => {
            let tab = view.channel_files.as_ref();
            let tab = tab.filter(|_| view.selected == *channel)?;
            let failed = tab.files_error.is_some();
            let more = Paging {
                more: tab.more || failed,
                at: PageState {
                    loading: tab.loading_more,
                    failed,
                    answered: tab.answered,
                },
                load: match failed {
                    true => Command::RetryChannelFiles,
                    false => Command::LoadMoreChannelFiles,
                },
            };
            let files = view.files_of(GalleryList::ChannelFiles)?;
            (of_files(files), None, Some(more))
        }
        Home::Search(query) => {
            let search = view.search.as_ref().filter(|s| s.query == *query)?;
            let state = &search.tabs.files.state;
            let more = Paging {
                more: state.has_more,
                at: PageState {
                    loading: state.status == SearchStatus::Loading,
                    failed: matches!(state.status, SearchStatus::Error(_)),
                    answered: state.settled,
                },
                load: Command::Search {
                    query: query.clone(),
                    tab: SearchTab::Files,
                    page: state.page + 1,
                },
            };
            let files = view.files_of(GalleryList::SearchFiles)?;
            (of_files(files), None, Some(more))
        }
    };
    items.retain(|v| !view.deleted_files.contains(&v.file_id));
    Some((items, previous, next))
}

fn of_files<'a>(files: impl IntoIterator<Item = &'a FileItem>) -> Vec<ImageViewer> {
    files
        .into_iter()
        .filter_map(ImageViewer::for_item)
        .filter(|v| v.kind == ViewerKind::Picture)
        .collect()
}

/// The pictures and videos of `rows` that open, each message's in the order it draws them:
/// image blocks, picture attachments, then files.
fn of_rows(channel: &str, rows: &[Arc<MessageRow>], link_previews: bool) -> Vec<ImageViewer> {
    let mut out = Vec::new();
    let channel = Some(channel);
    for m in rows {
        let sent = m.send_state == SendState::Sent;
        let mut ids = BlockPictureIds::default();
        let blocks = m.blocks.iter().filter_map(|b| b.picture());
        let blocks = blocks.map(|p| (ids.id(&p.preview.key.0), p));
        let drawn = m.attachments.iter().filter(|a| a.drawn(link_previews));
        let attached = drawn.filter_map(|a| {
            let p = a.picture.clone()?;
            Some((attachment_picture_id(a.id), p))
        });
        let pictures = blocks.chain(attached).filter_map(|(id, p)| {
            let key = picture_key(&m.ts, &id);
            ImageViewer::for_picture(channel, &m.ts, &m.author, sent, &key, &p)
        });
        let files = m.files.iter().filter_map(|f| match &f.clip {
            Some(c) if c.kind == ClipKind::Video => {
                ImageViewer::for_clip(channel, &m.ts, &m.author, sent, f)
            }
            Some(_) => None,
            // Without a preview it is a card, which does not open as a picture.
            None => f
                .preview
                .as_ref()
                .and_then(|_| ImageViewer::open(channel, &m.ts, &m.author, sent, f)),
        });
        out.extend(pictures.chain(files).map(|v| v.from_message(m)));
    }
    out
}

#[cfg(test)]
mod tests;
