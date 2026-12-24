//! Sidebar sections and the sort pref: loaded with each sync (D1, D3), the stars, and the
//! commands that collapse and sort. The writes are in `section_writes`.

use super::reread::{List, Outcome, trigger};
use super::section_list::{STARS, builtin, listing, place};
use super::{Ctx, SyncError};
use super::{section_layout, sidebar_filter};
use crate::section_rules::{BUILT_INS, all_sections};
use crate::source::SlackSource;
use crate::view_sidebar::Sort;
use slack_api::ChannelSection;
use slack_store::SectionRecord;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// The most `users.channelSections.list` pages one sync reads.
const MAX_PAGES: usize = 50;

/// The pref [`Sort`] comes from.
pub(crate) const SORT_PREF: &str = "channel_sort";

/// A section list as Slack gave it, and where its read started ([`super::reread::Reread`]).
pub(super) struct Fetched {
    started: Option<u64>,
    list: slack_api::Result<Vec<SectionRecord>>,
}

pub(super) async fn fetch_sections<S: SlackSource>(ctx: &Ctx<S>) -> Fetched {
    let started = ctx.rereads.sections.start();
    let list = every_section(&*ctx.source).await;
    Fetched { started, list }
}

/// Every section page, following the cursor until it is empty or repeats. Sections listed
/// twice keep their first place.
async fn every_section<S: SlackSource>(src: &S) -> slack_api::Result<Vec<SectionRecord>> {
    let mut out: Vec<SectionRecord> = Vec::new();
    let mut ids = HashSet::new();
    let mut cursors = HashSet::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let page = src.channel_sections(cursor.as_deref()).await?;
        for s in page.sections {
            if ids.insert(s.id.clone()) {
                out.push(record(s));
            }
        }
        match page.next_cursor.filter(|c| !c.is_empty()) {
            Some(c) if cursors.insert(c.clone()) => cursor = Some(c),
            _ => break,
        }
    }
    Ok(out)
}

pub(crate) fn record(s: ChannelSection) -> SectionRecord {
    SectionRecord {
        kind: s.kind.as_str().to_owned(),
        id: s.id,
        name: s.name,
        emoji: s.emoji,
        next_id: s.next_id,
        channel_ids: s.channel_ids,
    }
}

/// Stores a fetched section list and the boot's sort pref. A failed or empty list keeps the
/// cached sections (fallback mode when there are none); no sort pref, or a sort change since
/// the sync began (`sort_gen`), keeps the current one. A list that crossed a write of ours is
/// dropped and read again.
pub(super) fn apply<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    fetched: Fetched,
    channel_sort: Option<&str>,
    sort_gen: u64,
) -> Result<(), SyncError> {
    let mut sections = fetched.list.ok().filter(|s| !s.is_empty());
    let (sort, collapsed, chosen) = {
        let mut m = ctx.model.lock().unwrap();
        let sort = channel_sort.filter(|_| m.sort_gen == sort_gen);
        if let Some(sort) = sort {
            m.layout.sort = Sort::from_pref(sort);
        }
        let mut collapsed = Vec::new();
        let mut chosen = false;
        if sections.is_some() && !ctx.rereads.sections.unchanged(fetched.started) {
            sections = None;
            tokio::spawn(read_again(ctx.clone()));
        }
        if let Some(list) = &mut sections {
            keep_stars(m.layout.sections.as_deref(), list);
            // Collapsed in fallback mode under a built-in's kind: now under its id.
            for (_, kind) in BUILT_INS {
                let Some(id) = builtin(list, kind) else {
                    continue;
                };
                chosen |= sidebar_filter::follow(&mut m, kind, id);
                if m.layout.collapsed.remove(kind) {
                    m.layout.collapsed.insert(id.to_owned());
                    collapsed.push((kind, id.to_owned()));
                }
            }
            m.layout.sections = Some(list.clone());
        }
        (sort, collapsed, chosen)
    };
    if chosen {
        sidebar_filter::save_sections(ctx);
    }
    section_layout::seen(ctx);
    if sections.is_some() {
        store_list(ctx)?;
    }
    let store = ctx.store.lock().unwrap();
    if let Some(sort) = sort {
        store.set_pref(SORT_PREF, sort)?;
    }
    for (kind, id) in collapsed {
        store.set_collapsed(kind, false)?;
        store.set_collapsed(&id, true)?;
    }
    Ok(())
}

/// Reads the section list once our writes are through.
async fn read_again<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    ctx.rereads.sections.writes_settled().await;
    let fetched = fetch_sections(&ctx).await;
    if !*ctx.stop.borrow() {
        // A cache that cannot be written only has the older list until the next sync.
        let _ = apply(&ctx, fetched, None, 0);
        ctx.publish();
    }
}

/// Slack's list comes back with no channel ids at all (seen live: every section empty,
/// `count` 0, while `stars.list` has the stars). A `stars` section that arrives empty keeps
/// the stars the model has (cache, an optimistic star, [`refresh_starred`]) until
/// [`refresh_starred`] replaces them; a list that does carry ids wins.
fn keep_stars(old: Option<&[SectionRecord]>, list: &mut [SectionRecord]) {
    let kept = old
        .and_then(|o| o.iter().find(|s| s.kind == STARS))
        .map(|s| s.channel_ids.clone())
        .unwrap_or_default();
    if let Some(new) = list.iter_mut().find(|s| s.kind == STARS)
        && new.channel_ids.is_empty()
    {
        new.channel_ids = kept;
    }
}

/// Reads the starred conversations once per launch; after a read that was not applied the next
/// sync tries again, and a dropped one is read again soon.
pub(super) async fn refresh_starred<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    if ctx.starred_fetched.swap(true, Ordering::SeqCst) {
        return;
    }
    let outcome = read_starred(&ctx).await;
    if outcome != Outcome::Applied {
        ctx.starred_fetched.store(false, Ordering::SeqCst);
    }
    if outcome == Outcome::Crossed {
        trigger(&ctx, List::Stars);
    }
}

/// Reads `stars.list`. When every page came, that set is the truth and replaces the `stars`
/// section (the section list does not carry stars, and a star removed in another client must
/// go). Any failure, and a read that overlapped a write of ours or a section event, keeps the
/// stars we have.
pub(super) async fn read_starred<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) -> Outcome {
    let started = ctx.rereads.stars.start();
    let Ok(mut starred) = starred_from_list(ctx).await else {
        return Outcome::Failed;
    };
    starred.sort();
    {
        let mut m = ctx.model.lock().unwrap();
        let known: HashSet<String> = m.convs.iter().map(|c| c.id.clone()).collect();
        let Some(list) = m.layout.sections.as_mut() else {
            return Outcome::Failed;
        };
        let Some(stars) = builtin(list, STARS).map(str::to_owned) else {
            return Outcome::Failed;
        };
        if !ctx.rereads.stars.claim(started) {
            return Outcome::Crossed;
        }
        starred.retain(|id| known.contains(id));
        if let Some(s) = list.iter_mut().find(|s| s.id == stars) {
            s.channel_ids.retain(|id| starred.contains(id));
        }
        for id in &starred {
            if !listing(list, id).contains(&stars) {
                place(list, id, &stars);
            }
        }
    }
    persist(ctx);
    ctx.publish();
    Outcome::Applied
}

/// The starred conversations from `stars.list`, every page; one failed page fails all. A list
/// that never ends (past [`MAX_PAGES`], or a next page that does not advance) is no list: it
/// fails too, so the stars we have stay.
async fn starred_from_list<S: SlackSource>(ctx: &Ctx<S>) -> slack_api::Result<Vec<String>> {
    let mut all = Vec::new();
    let mut page = 1;
    for _ in 0..MAX_PAGES {
        let got = ctx.source.starred_page(page).await?;
        all.extend(got.channels);
        match got.next_page {
            None => return Ok(all),
            Some(next) if next > page => page = next,
            Some(_) => break,
        }
    }
    Err(slack_api::Error::Slack {
        code: "too_many_pages".into(),
    })
}

/// Writes the section list to the cache, and the place of a new section. The next sync
/// rewrites the list, so a failed write only loses the change until then.
pub(super) fn persist<S>(ctx: &Ctx<S>) {
    section_layout::seen(ctx);
    let _ = store_list(ctx);
}

/// Under the model lock, so the newest list is the one kept.
pub(crate) fn store_list<S>(ctx: &Ctx<S>) -> slack_store::Result<()> {
    let m = ctx.model.lock().unwrap();
    match &m.layout.sections {
        Some(list) => ctx.store.lock().unwrap().replace_sections(list),
        None => Ok(()),
    }
}

/// [`crate::Command::SetCollapsed`]: local only (D2).
pub(crate) fn set_collapsed<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    section: String,
    collapsed: bool,
) {
    collapse(ctx, &[section], collapsed);
}

/// [`crate::Command::SetAllCollapsed`]: every section the sidebar can show.
pub(crate) fn set_all_collapsed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, collapsed: bool) {
    let ids = {
        let m = ctx.model.lock().unwrap();
        let mut ids = all_sections(m.layout.sections.as_deref())
            .iter()
            .map(|s| s.id.to_owned())
            .collect::<Vec<_>>();
        if !collapsed {
            ids.extend(m.layout.collapsed.iter().cloned());
        }
        ids
    };
    collapse(ctx, &ids, collapsed);
}

fn collapse<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, ids: &[String], collapsed: bool) {
    let changed: Vec<&String> = {
        let mut m = ctx.model.lock().unwrap();
        let set = &mut m.layout.collapsed;
        ids.iter()
            .filter(|id| {
                if collapsed {
                    set.insert((*id).clone())
                } else {
                    set.remove(*id)
                }
            })
            .collect()
    };
    if changed.is_empty() {
        return;
    }
    {
        let store = ctx.store.lock().unwrap();
        for id in changed {
            // Local only: a failed write loses the state at the next start, no more.
            let _ = store.set_collapsed(id, collapsed);
        }
    }
    ctx.publish();
}

/// [`crate::Command::SetSort`]: the `channel_sort` pref (D3). Works in fallback mode too.
pub(crate) fn set_sort<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, sort: Sort) {
    let old = {
        let mut m = ctx.model.lock().unwrap();
        m.sort_gen += 1;
        std::mem::replace(&mut m.layout.sort, sort)
    };
    if old == sort {
        return;
    }
    let _ = ctx.store.lock().unwrap().set_pref(SORT_PREF, sort.pref());
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let Err(e) = ctx.source.prefs_set(SORT_PREF, sort.pref()).await else {
            return;
        };
        let back = {
            let mut m = ctx.model.lock().unwrap();
            let ours = m.layout.sort == sort;
            if ours {
                m.layout.sort = old;
            }
            ours
        };
        if back {
            let _ = ctx.store.lock().unwrap().set_pref(SORT_PREF, old.pref());
        }
        ctx.write_failed(e, Some("Couldn't change the sort. Try again."));
    });
}
