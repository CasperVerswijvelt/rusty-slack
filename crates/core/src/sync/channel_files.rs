//! Loads the "Files and links" tab: page by page from `files.list` and a `has:link` search, and
//! page 1 again after a live change.

use super::Command;
use super::files::resolve;
use super::serve::{Ctx, SyncError, user_message};
use super::views::after;
use crate::channel_files::{Busy, ChannelTab, Listed, Page, ask, links_of, span_of};
use crate::files::{Entry, FILES_PAGE};
use crate::model::Model;
use crate::source::SlackSource;
use crate::view::ts_num;
use slack_api::{FilesQuery, SearchSort};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

/// A load goes on until it has shown this many new rows,
const ROWS: usize = 10;
/// or has asked this many times.
const PAGES: u32 = 5;
/// Live changes this close together share one reload.
const JOIN: Duration = Duration::from_secs(3);

/// The pages to ask of the files and of the links.
type Pages = (Option<u32>, Option<u32>);

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    let asked = {
        let mut m = ctx.model.lock().unwrap();
        match cmd {
            Command::SetChannelTab(ChannelTab::Files) => open(&mut m),
            Command::SetChannelTab(ChannelTab::Messages) => {
                m.show_messages();
                None
            }
            Command::LoadMoreChannelFiles => more(&mut m),
            Command::RetryChannelFiles => retry(&mut m),
            _ => None,
        }
    };
    ctx.publish();
    if let Some((seq, pages, fill)) = asked {
        tokio::spawn(run(ctx.clone(), seq, pages, fill));
    }
}

/// Shows the tab: the lists it had, with page 1 again, or new ones.
fn open(m: &mut Model) -> Option<(u64, Pages, bool)> {
    let channel = m.open.selected.clone()?;
    if m.open.channel_files.shows(&channel) {
        return None;
    }
    if m.open.channel_files.channel != channel {
        let no_links = links_query(m).is_none();
        let seq = m.seqs.next();
        m.open.channel_files.reset(channel, no_links, seq);
    }
    // The messages are not seen: no mark waits for them.
    m.open.pending_mark = None;
    m.open.open_mark = None;
    m.open.viewed = None;
    m.open.channel_files.tab = ChannelTab::Files;
    first(m)
}

/// Asks page 1 of both, unless something loads.
fn first(m: &mut Model) -> Option<(u64, Pages, bool)> {
    let f = &mut m.open.channel_files;
    if f.busy != Busy::Idle {
        return None;
    }
    f.busy = Busy::First;
    f.stale = false;
    f.hold();
    f.touch();
    // The first look fills the list; a reload keeps it as long as it is.
    let fill = !(f.files.loaded && f.links.loaded);
    Some((f.seq, (Some(1), (!f.no_links).then_some(1)), fill))
}

fn more(m: &mut Model) -> Option<(u64, Pages, bool)> {
    let f = &mut m.open.channel_files;
    if f.tab != ChannelTab::Files {
        return None;
    }
    if f.busy == Busy::First {
        f.wants_more = true;
        return None;
    }
    let pages = ask(&f.files, &f.links);
    if f.busy != Busy::Idle || pages == (None, None) {
        return None;
    }
    f.busy = Busy::More;
    f.touch();
    Some((f.seq, pages, true))
}

/// Asks again for the pages that failed.
fn retry(m: &mut Model) -> Option<(u64, Pages, bool)> {
    let f = &mut m.open.channel_files;
    if f.busy != Busy::Idle {
        return None;
    }
    // Each stays failed until it answers, so it holds the other back only then.
    let files = f.files.next.filter(|_| f.files.failed.is_some());
    let links = f.links.next.filter(|_| f.links.failed.is_some());
    if (files, links) == (None, None) {
        return None;
    }
    f.busy = Busy::More;
    f.hold();
    f.touch();
    Some((f.seq, (files, links), true))
}

/// The search for the links of the open conversation; `None` where `in:` cannot name it.
fn links_query(m: &Model) -> Option<String> {
    let id = m.open.selected.as_deref()?;
    let conv = m
        .convs
        .iter()
        .chain(&m.open.window.visiting)
        .find(|c| c.id == id)?;
    let names = m.names();
    let row = crate::view_sidebar::channel_row(conv, &names);
    let scope = crate::search_ui::prefill_of(&super::jump_item(&row));
    let scope = scope.trim();
    (!scope.is_empty()).then(|| crate::search_state::api_query(m, &format!("has:link {scope}")))
}

/// Asks `pages` for the lists of `seq`. With `fill` it goes on until enough new rows show.
async fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, seq: u64, mut pages: Pages, fill: bool) {
    let mut before = None;
    let mut asks = 0;
    loop {
        asks += 1;
        let (channel, query, own) = {
            let m = ctx.model.lock().unwrap();
            let f = &m.open.channel_files;
            if f.seq != seq {
                return;
            }
            before.get_or_insert_with(|| f.rows().len());
            let own = crate::workspaces::url_host(&m.workspace_url);
            (f.channel.clone(), links_query(&m), own)
        };
        let (files, links) = tokio::join!(
            async {
                match pages.0 {
                    Some(n) => Some((n, files_page(&ctx, &channel, n).await)),
                    None => None,
                }
            },
            async {
                match (pages.1, &query) {
                    (Some(n), Some(q)) => Some((n, links_page(&ctx, &channel, q, &own, n).await)),
                    _ => None,
                }
            }
        );
        let mut people = BTreeSet::new();
        if let Some((_, Ok(p))) = &files {
            people.extend(p.items.iter().filter_map(|e| e.user.clone()));
        }
        if let Some((_, Ok(p))) = &links {
            people.extend(p.items.iter().filter_map(|l| l.user.clone()));
        }
        // Rows without a name are better than none.
        let named = resolve(&ctx, people).await;
        let mut lost = named.err().filter(signed_out);
        let next = {
            let mut m = ctx.model.lock().unwrap();
            let f = &mut m.open.channel_files;
            if f.seq != seq {
                return;
            }
            let failed = [
                files.and_then(|(n, r)| put(&mut f.files, n, r)),
                links.and_then(|(n, r)| put(&mut f.links, n, r)),
            ];
            lost = lost.or(failed.into_iter().flatten().find(signed_out));
            let gained = f.rows().len().saturating_sub(before.unwrap_or(0));
            let next = ask(&f.files, &f.links);
            let wants = fill && (gained < ROWS || f.gaps());
            let go_on = wants && lost.is_none() && asks < PAGES && next != (None, None);
            f.busy = if go_on { Busy::More } else { Busy::Idle };
            f.answered += u64::from(!go_on);
            f.touch();
            go_on.then_some(next)
        };
        after(&ctx, lost);
        match next {
            Some(n) => pages = n,
            None => break,
        }
    }
    ended(&ctx, seq);
}

fn signed_out(e: &SyncError) -> bool {
    matches!(e, SyncError::Api(slack_api::Error::InvalidAuth))
}

/// Adds the answer for page `n` to `to`; returns its error. A failed reload keeps the rows.
fn put<T: Listed>(
    to: &mut crate::channel_files::Source<T>,
    n: u32,
    answer: Result<Page<T>, SyncError>,
) -> Option<SyncError> {
    match answer {
        Ok(page) => {
            to.take(n, page);
            None
        }
        Err(e) => {
            if n > 1 || to.next == Some(1) {
                to.failed = Some(user_message(&e));
            }
            Some(e)
        }
    }
}

/// A load ended: what waited for it starts.
fn ended<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, seq: u64) {
    let (stale, wants_more) = {
        let mut m = ctx.model.lock().unwrap();
        let f = &mut m.open.channel_files;
        if f.seq != seq {
            return;
        }
        (f.stale, std::mem::take(&mut f.wants_more))
    };
    if wants_more {
        handle(ctx, Command::LoadMoreChannelFiles);
    }
    if stale {
        reload(ctx, seq);
    }
}

/// Something with a file or link happened in `channel`: each open tab of it reads page 1 again.
pub(crate) fn changed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    for window in ctx.showing(channel) {
        stale(&window, channel);
    }
}

fn stale<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let f = &mut m.open.channel_files;
        if !f.shows(channel) || std::mem::replace(&mut f.stale, true) || f.busy != Busy::Idle {
            return;
        }
        f.seq
    };
    reload(ctx, seq);
}

fn reload<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, seq: u64) {
    let ctx = ctx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(JOIN).await;
        let asked = {
            let mut m = ctx.model.lock().unwrap();
            let f = &mut m.open.channel_files;
            // A load meanwhile starts this again when it ends.
            if f.seq != seq || !f.stale || f.busy != Busy::Idle {
                return;
            }
            if f.tab != ChannelTab::Files {
                // The next look reads it.
                f.stale = false;
                return;
            }
            first(&mut m)
        };
        if let Some((seq, pages, fill)) = asked {
            run(ctx, seq, pages, fill).await;
        }
    });
}

async fn files_page<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    page: u32,
) -> Result<Page<Entry>, SyncError> {
    let query = FilesQuery {
        channel: Some(channel.into()),
        page,
        count: FILES_PAGE,
        ..FilesQuery::default()
    };
    let got = ctx.source.files_list(&query).await?;
    let items: Vec<Entry> = got.files.into_iter().map(Entry::from).collect();
    Ok(Page {
        span: span_of(items.iter().map(Listed::at)),
        next: (page < got.pages).then_some(page + 1),
        items,
    })
}

async fn links_page<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    query: &str,
    own_host: &str,
    page: u32,
) -> Result<Page<crate::channel_files::Link>, SyncError> {
    let source = &ctx.source;
    let got = source
        .search_sorted(query, page, SearchSort::Newest)
        .await?;
    let m = ctx.model.lock().unwrap();
    let names = m.names();
    // `in:` goes by name: another conversation of that name is not this one.
    let here = got.matches.iter().filter(|f| f.channel_id == channel);
    Ok(Page {
        items: here.flat_map(|f| links_of(f, own_host, &names)).collect(),
        span: span_of(got.matches.iter().map(|f| ts_num(&f.ts))),
        next: (page < got.pages).then_some(page + 1),
    })
}
