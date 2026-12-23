//! Sidebar sections and the sort pref: loaded with each sync (D1, D3), and the section
//! commands (D2, D5). Each write changes model and cache at once, then calls Slack; a failed
//! call puts back what it changed, unless something newer changed it since, and toasts.

use super::reread::{List, Outcome, trigger};
use super::sidebar_filter;
use super::{Ctx, SyncError};
use crate::model::{Model, Names};
use crate::mrkdwn::NameLookup;
use crate::source::SlackSource;
use crate::view::title;
use crate::view_sidebar::{Sort, channel_row, list_order};
use slack_api::ChannelSection;
use slack_store::{ConversationKind, ConversationRecord, SectionRecord};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The most `users.channelSections.list` pages one sync reads.
const MAX_PAGES: usize = 50;

/// The pref [`Sort`] comes from.
pub(crate) const SORT_PREF: &str = "channel_sort";

/// Every section page, following the cursor until it is empty or repeats. Sections listed
/// twice keep their first place.
pub(super) async fn fetch_sections<S: SlackSource>(
    src: &S,
) -> slack_api::Result<Vec<SectionRecord>> {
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
/// the sync began (`sort_gen`), keeps the current one. Sections still being created stay.
pub(super) fn apply<S: SlackSource>(
    ctx: &Ctx<S>,
    sections: slack_api::Result<Vec<SectionRecord>>,
    channel_sort: Option<&str>,
    sort_gen: u64,
) -> Result<(), SyncError> {
    let mut sections = sections.ok().filter(|s| !s.is_empty());
    let (sort, collapsed, chosen) = {
        let mut m = ctx.model.lock().unwrap();
        let sort = channel_sort.filter(|_| m.sort_gen == sort_gen);
        if let Some(sort) = sort {
            m.layout.sort = Sort::from_pref(sort);
        }
        let mut collapsed = Vec::new();
        let mut chosen = false;
        if let Some(list) = &mut sections {
            keep_pending(m.layout.sections.as_deref(), list);
            keep_stars(m.layout.sections.as_deref(), list);
            // Collapsed in fallback mode under a built-in's kind: now under its id.
            for kind in [CHANNELS, DIRECT_MESSAGES] {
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
    let store = ctx.store.lock().unwrap();
    if let Some(list) = &sections {
        store.replace_sections(list)?;
    }
    if let Some(sort) = sort {
        store.set_pref(SORT_PREF, sort)?;
    }
    for (kind, id) in collapsed {
        store.set_collapsed(kind, false)?;
        store.set_collapsed(&id, true)?;
    }
    Ok(())
}

/// The sections of `old` still waiting for their id go into the fetched `list`, with their
/// channels, so the create's answer still finds them.
fn keep_pending(old: Option<&[SectionRecord]>, list: &mut Vec<SectionRecord>) {
    for p in old.unwrap_or_default() {
        if !p.id.starts_with(PENDING) {
            continue;
        }
        let channels = builtin(list, CHANNELS).map(str::to_owned);
        let rec = SectionRecord {
            channel_ids: Vec::new(),
            ..p.clone()
        };
        insert_section(list, rec, channels.as_deref());
        for c in &p.channel_ids {
            place(list, c, &p.id);
        }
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

/// Wire types of the sections commands treat specially.
const STARS: &str = "stars";
const CUSTOM: &str = "standard";
const CHANNELS: &str = "channels";
const DIRECT_MESSAGES: &str = "direct_messages";
const RECENT_APPS: &str = "recent_apps";
/// Id prefix of a section being created, until Slack gives its id. Slack's ids start with `L`.
const PENDING: &str = "pending:";

static NEXT_PENDING: AtomicU64 = AtomicU64::new(1);

// The section list: pure edits, shared with the section events (`realtime_sections`).

/// The built-in section a conversation falls into when no section lists it.
/// `bot` is a direct message with a bot or app: it falls into Apps when the list has one.
fn default_section<'a>(
    list: &'a [SectionRecord],
    c: &ConversationRecord,
    bot: bool,
) -> Option<&'a str> {
    match c.kind {
        ConversationKind::Channel => builtin(list, CHANNELS),
        _ if bot => builtin(list, RECENT_APPS).or_else(|| builtin(list, DIRECT_MESSAGES)),
        _ => builtin(list, DIRECT_MESSAGES),
    }
}

/// Whether `c` is a direct message with a bot or app, as the sidebar decides it.
fn bot_dm(m: &Model, c: &ConversationRecord) -> bool {
    let names = Names::new(&m.users, &m.convs, &m.emoji, m.self_id.as_deref());
    c.kind == ConversationKind::Im && c.dm_peer.as_deref().is_some_and(|p| names.is_bot(p))
}

fn builtin<'a>(list: &'a [SectionRecord], kind: &str) -> Option<&'a str> {
    list.iter().find(|s| s.kind == kind).map(|s| s.id.as_str())
}

/// The section `c` shows in, as [`crate::view_sidebar::sidebar`] places it: the first in
/// sidebar order that lists it, else the built-in for its kind.
fn shown_in(list: &[SectionRecord], c: &ConversationRecord, bot: bool) -> Option<String> {
    list_order(list)
        .into_iter()
        .find(|s| s.channel_ids.contains(&c.id))
        .map(|s| s.id.as_str())
        .or_else(|| default_section(list, c, bot))
        .map(str::to_owned)
}

/// The conversations the `stars` section lists, sorted.
pub(crate) fn starred(list: &[SectionRecord]) -> Vec<String> {
    let stars = list.iter().find(|s| s.kind == STARS);
    let mut ids = stars.map(|s| s.channel_ids.clone()).unwrap_or_default();
    ids.sort();
    ids
}

/// The sections listing `channel`, in list position.
fn listing(list: &[SectionRecord], channel: &str) -> Vec<String> {
    list.iter()
        .filter(|s| s.channel_ids.iter().any(|c| c == channel))
        .map(|s| s.id.clone())
        .collect()
}

/// Lists `channel` in section `to` only; returns the sections that listed it before.
pub(crate) fn place(list: &mut [SectionRecord], channel: &str, to: &str) -> Vec<String> {
    let before = listing(list, channel);
    restore(list, channel, &[to.to_owned()]);
    before
}

/// Lists `channel` in exactly the sections `ids`.
fn restore(list: &mut [SectionRecord], channel: &str, ids: &[String]) {
    for s in list.iter_mut() {
        let wanted = ids.contains(&s.id);
        let has = s.channel_ids.iter().any(|c| c == channel);
        if has && !wanted {
            s.channel_ids.retain(|c| c != channel);
        } else if wanted && !has {
            s.channel_ids.push(channel.to_owned());
        }
    }
}

/// A removed section: where it was, so a failed delete can put it back.
struct Removed {
    index: usize,
    rec: SectionRecord,
    /// The section that pointed to it.
    prev: Option<String>,
}

/// Takes section `id` out of the list; the one before it points past it. Its channels fall
/// back to the built-in sections.
pub(crate) fn remove_section(list: &mut Vec<SectionRecord>, id: &str) -> bool {
    take_section(list, id).is_some()
}

fn take_section(list: &mut Vec<SectionRecord>, id: &str) -> Option<Removed> {
    let index = list.iter().position(|s| s.id == id)?;
    let rec = list.remove(index);
    let prev = list
        .iter_mut()
        .find(|s| s.next_id.as_deref() == Some(id))
        .map(|p| {
            p.next_id = rec.next_id.clone();
            p.id.clone()
        });
    Some(Removed { index, rec, prev })
}

fn put_back(list: &mut Vec<SectionRecord>, r: Removed) {
    if let Some(p) = r
        .prev
        .and_then(|prev| list.iter_mut().find(|s| s.id == prev))
        .filter(|p| p.next_id == r.rec.next_id)
    {
        p.next_id = Some(r.rec.id.clone());
    }
    list.insert(r.index.min(list.len()), r.rec);
}

/// Adds `rec` (not in the list) before section `before`, or after the last section when
/// `before` is `None` or unknown.
pub(crate) fn insert_section(
    list: &mut Vec<SectionRecord>,
    mut rec: SectionRecord,
    before: Option<&str>,
) {
    let at = before.and_then(|b| list.iter().position(|s| s.id == b));
    match at {
        Some(i) => {
            let next = list[i].id.clone();
            if let Some(p) = list
                .iter_mut()
                .find(|s| s.next_id.as_deref() == Some(next.as_str()))
            {
                p.next_id = Some(rec.id.clone());
            }
            rec.next_id = Some(next);
            list.insert(i, rec);
        }
        None => {
            let tail = list_order(list).last().map(|s| s.id.clone());
            if let Some(t) = tail.and_then(|t| list.iter_mut().find(|s| s.id == t)) {
                t.next_id = Some(rec.id.clone());
            }
            rec.next_id = None;
            list.push(rec);
        }
    }
}

/// Every section id the sidebar can show, the built-ins it adds included.
fn all_ids(list: Option<&[SectionRecord]>) -> Vec<String> {
    let mut ids: Vec<String> = list
        .unwrap_or_default()
        .iter()
        .map(|s| s.id.clone())
        .collect();
    for kind in [CHANNELS, DIRECT_MESSAGES] {
        if builtin(list.unwrap_or_default(), kind).is_none() {
            ids.push(kind.to_owned());
        }
    }
    ids
}

// Commands.

/// "#name" for a channel, the names for a DM.
fn label(m: &Model, c: &ConversationRecord) -> String {
    let names = Names::new(&m.users, &m.convs, &m.emoji, m.self_id.as_deref());
    title(&channel_row(c, &names))
}

/// Writes the section list to the cache. The next sync rewrites it, so a failed write only
/// loses the change until then.
fn persist<S>(ctx: &Ctx<S>) {
    let list = ctx.model.lock().unwrap().layout.sections.clone();
    if let Some(list) = list {
        let _ = ctx.store.lock().unwrap().replace_sections(&list);
    }
}

/// A refused section write: `revert` puts back what it changed where nothing newer did, the
/// list is stored, then a dead session signs out or `text` shows.
fn failed<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    e: slack_api::Error,
    text: &str,
    revert: impl FnOnce(&mut Vec<SectionRecord>),
) {
    if let Some(list) = ctx.model.lock().unwrap().layout.sections.as_mut() {
        revert(list);
    }
    persist(ctx);
    ctx.write_failed(e, Some(text));
}

/// [`crate::Command::MoveToSection`]: `channel` into `section`, out of every other section
/// listing it.
pub(crate) fn move_to<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    section: String,
) {
    move_with(ctx, channel, section, None);
}

/// [`crate::Command::SetStarred`]: into the `stars` section, or out of it into the built-in
/// for its kind (D5).
pub(crate) fn set_starred<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    starred: bool,
) {
    let target = {
        let m = ctx.model.lock().unwrap();
        let (Some(list), Some(c)) = (&m.layout.sections, m.convs.iter().find(|c| c.id == channel))
        else {
            return;
        };
        let stars = builtin(list, STARS);
        let bot = bot_dm(&m, c);
        if starred {
            stars.map(str::to_owned)
        } else if stars.is_some() && shown_in(list, c, bot).as_deref() == stars {
            default_section(list, c, bot).map(str::to_owned)
        } else {
            None
        }
    };
    if let Some(target) = target {
        move_with(ctx, channel, target, Some(starred));
    }
}

/// Moves `channel` into section `to` at once, then asks Slack (`star`: see `send_move`).
fn move_with<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    to: String,
    star: Option<bool>,
) {
    let plan = {
        let mut m = ctx.model.lock().unwrap();
        let Some(c) = m.convs.iter().find(|c| c.id == channel).cloned() else {
            return;
        };
        let label = label(&m, &c);
        let bot = bot_dm(&m, &c);
        let Some(list) = m.layout.sections.as_mut() else {
            return;
        };
        let from = shown_in(list, &c, bot);
        // Already shown in `to` and listed nowhere else: nothing to do.
        let only_to = listing(list, &channel).iter().all(|s| *s == to);
        if to.starts_with(PENDING)
            || !list.iter().any(|s| s.id == to)
            || (from.as_deref() == Some(&*to) && only_to)
        {
            return;
        }
        let before = place(list, &channel, &to);
        (from, before, label)
    };
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    // Any move can take a channel into or out of the stars.
    let write = ctx.rereads.stars.write();
    tokio::spawn(async move {
        let _write = write;
        let (from, before, label) = plan;
        send_move(&ctx, channel, to, from, before, &label, star).await;
    });
}

/// Sends a move made in the model; rolls it back and toasts on failure. A star (`star` set)
/// is `stars.add` or `stars.remove`; any other move is a bulkUpdate that removes the channel
/// from every section that listed it (`before`), else from the built-in it showed in (`from`).
async fn send_move<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    to: String,
    from: Option<String>,
    before: Vec<String>,
    label: &str,
    star: Option<bool>,
) {
    let verb = match star {
        Some(true) => "star",
        Some(false) => "unstar",
        None => "move",
    };
    let result = match star {
        Some(on) => ctx.source.set_star(&channel, on).await,
        None => bulk_update(ctx, &channel, &to, from, &before).await,
    };
    let Err(e) = result else {
        return;
    };
    let text = format!("Couldn't {verb} {label}. Try again.");
    failed(ctx, e, &text, |list| {
        if listing(list, &channel) == [to] {
            restore(list, &channel, &before);
        }
    });
}

async fn bulk_update<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    to: &str,
    from: Option<String>,
    before: &[String],
) -> slack_api::Result<()> {
    let (channel, to) = (channel.to_owned(), to.to_owned());
    let insert = [(to.clone(), vec![channel.clone()])];
    let sources = if before.is_empty() {
        from.into_iter().collect()
    } else {
        before
            .iter()
            .filter(|s| **s != to && !s.starts_with(PENDING))
            .cloned()
            .collect::<Vec<_>>()
    };
    let remove: Vec<_> = sources
        .into_iter()
        .map(|s| (s, vec![channel.clone()]))
        .collect();
    ctx.source.move_channels(&insert, &remove).await
}

/// [`crate::Command::CreateSection`]: shown at once before Channels under a pending id, then
/// created; `with_channel` moves into it once Slack gave the id.
pub(crate) fn create<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    name: String,
    with_channel: Option<String>,
) {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return;
    }
    let pending = format!("{PENDING}{}", NEXT_PENDING.fetch_add(1, Ordering::Relaxed));
    let moved = {
        let mut m = ctx.model.lock().unwrap();
        let conv = with_channel
            .as_ref()
            .and_then(|id| m.convs.iter().find(|c| c.id == *id).cloned());
        let label = conv.as_ref().map(|c| label(&m, c));
        let bot = conv.as_ref().is_some_and(|c| bot_dm(&m, c));
        let Some(list) = m.layout.sections.as_mut() else {
            return;
        };
        let channels = builtin(list, CHANNELS).map(str::to_owned);
        let rec = SectionRecord {
            id: pending.clone(),
            name: name.clone(),
            emoji: String::new(),
            kind: CUSTOM.into(),
            next_id: None,
            channel_ids: Vec::new(),
        };
        insert_section(list, rec, channels.as_deref());
        conv.zip(label).map(|(c, label)| {
            let from = shown_in(list, &c, bot);
            let before = place(list, &c.id, &pending);
            (c.id, from, before, label)
        })
    };
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    let write = moved.is_some().then(|| ctx.rereads.stars.write());
    tokio::spawn(async move {
        let _write = write;
        let id = match ctx.source.create_section(&name).await {
            Ok(id) => id,
            Err(e) => {
                let text = "Couldn't create the section. Try again.";
                return failed(&ctx, e, text, |list| {
                    remove_section(list, &pending);
                    if let Some((channel, _, before, _)) = &moved
                        && listing(list, channel).is_empty()
                    {
                        restore(list, channel, before);
                    }
                });
            }
        };
        let chosen = {
            let mut m = ctx.model.lock().unwrap();
            if let Some(list) = m.layout.sections.as_mut() {
                settle_pending(list, &pending, &id);
            }
            sidebar_filter::follow(&mut m, &pending, &id)
        };
        if chosen {
            sidebar_filter::save_sections(&ctx);
        }
        persist(&ctx);
        ctx.publish();
        if let Some((channel, from, before, label)) = moved {
            send_move(&ctx, channel, id, from, before, &label, None).await;
        }
    });
}

/// The pending section becomes section `id`. When Slack's event added `id` first, the
/// pending one goes and its channels move over.
fn settle_pending(list: &mut Vec<SectionRecord>, pending: &str, id: &str) {
    if list.iter().any(|s| s.id == id) {
        let channels = take_section(list, pending)
            .map(|r| r.rec.channel_ids)
            .unwrap_or_default();
        for c in channels {
            place(list, &c, id);
        }
        return;
    }
    for s in list.iter_mut() {
        if s.id == pending {
            s.id = id.to_owned();
        }
        if s.next_id.as_deref() == Some(pending) {
            s.next_id = Some(id.to_owned());
        }
    }
}

/// A custom section the user can change: not built in, not waiting for its id.
fn custom(list: &[SectionRecord], id: &str) -> bool {
    !id.starts_with(PENDING) && list.iter().any(|s| s.id == id && s.kind == CUSTOM)
}

/// [`crate::Command::RenameSection`]: custom sections only.
pub(crate) fn rename<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String, name: String) {
    let name = name.trim().to_owned();
    let (old, emoji) = {
        let mut m = ctx.model.lock().unwrap();
        let Some(list) = m.layout.sections.as_mut().filter(|l| custom(l, &id)) else {
            return;
        };
        let s = list.iter_mut().find(|s| s.id == id).expect("custom");
        if name.is_empty() || s.name == name {
            return;
        }
        (
            std::mem::replace(&mut s.name, name.clone()),
            s.emoji.clone(),
        )
    };
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let Err(e) = ctx.source.rename_section(&id, &name, &emoji).await else {
            return;
        };
        failed(&ctx, e, "Couldn't rename the section. Try again.", |list| {
            if let Some(s) = list.iter_mut().find(|s| s.id == id && s.name == name) {
                s.name = old;
            }
        });
    });
}

/// [`crate::Command::DeleteSection`]: custom sections only; its channels return to the
/// built-in sections.
pub(crate) fn delete<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    let removed = {
        let mut m = ctx.model.lock().unwrap();
        let Some(list) = m.layout.sections.as_mut().filter(|l| custom(l, &id)) else {
            return;
        };
        take_section(list, &id).expect("custom")
    };
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let Err(e) = ctx.source.delete_section(&id).await else {
            return;
        };
        failed(&ctx, e, "Couldn't delete the section. Try again.", |list| {
            if !list.iter().any(|s| s.id == id) {
                put_back(list, removed);
            }
        });
    });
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
        let mut ids = all_ids(m.layout.sections.as_deref());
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
