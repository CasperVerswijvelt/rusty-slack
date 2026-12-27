//! Activity commands and fetches (D8): the feed per filter, bodies from `messages.list`,
//! mark read and unread, clear, and opening an item. Nothing here is cached.

use super::Command;
use super::channel_admin::refusal;
use super::in_turn::{Change, change};
use super::serve::{Ctx, SyncError, open_recorded, open_thread_pane, user_message};
use super::users::{authors, fetch_users, records};
use super::views::{after, jump_to};
use crate::activity::{
    ACTIVITY_PAGE, ACTIVITY_REFRESH, ACTIVITY_SETTLE, ActivityKind, Entry, PAGES_IN_A_ROW, kind_of,
};
use crate::in_turn::InTurn;
use crate::model::Model;
use crate::source::SlackSource;
use crate::views::{ActivityFilter, ViewKind, ViewStatus};
use slack_api::ActivityEntry;
use std::collections::HashMap;
use std::sync::Arc;

/// The Activity commands; others are not sent here.
pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::LoadMoreActivity => load_more(ctx),
        Command::ActivityMarkRead { key, read } => mark(ctx, key, read),
        Command::ActivityClear { key } => clear(ctx, key),
        Command::OpenActivityItem { key } => open_item(ctx, key),
        _ => {}
    }
}

/// One page to load.
struct Page {
    filter: ActivityFilter,
    /// The feed's number of its first-page load.
    seq: u64,
    /// `None` for the first page, which replaces the list.
    cursor: Option<String>,
    /// Marks after this one may be missing in Slack's answer.
    since: u64,
    /// A failure changes nothing.
    quiet: bool,
}

/// Numbers a new first page of `filter`; the older pages on their way are dropped.
fn first_page(m: &mut Model, filter: ActivityFilter, quiet: bool) -> Page {
    let a = &mut m.views.activity;
    let f = a.feeds.entry(filter).or_default();
    f.seq += 1;
    f.loading_first = true;
    Page {
        filter,
        seq: f.seq,
        cursor: None,
        since: a.mark_seq,
        quiet,
    }
}

/// The shown filter's next page, when it is wanted ([`crate::activity::Feed::take_next`]).
fn next_page(m: &mut Model) -> Option<Page> {
    let Some(ViewKind::Activity(filter)) = m.views.side else {
        return None;
    };
    let a = &mut m.views.activity;
    let f = a.feeds.get_mut(&filter)?;
    let cursor = f.take_next(filter, m.side_choices, &a.hidden, &m.vip)?;
    let page = Page {
        filter,
        seq: f.seq,
        cursor: Some(cursor),
        since: a.mark_seq,
        quiet: false,
    };
    m.views.touch();
    Some(page)
}

/// Loads the first page of `filter`; loaded items stay shown meanwhile.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, filter: ActivityFilter) {
    let page = {
        let mut m = ctx.model.lock().unwrap();
        let f = m.views.activity.feeds.entry(filter).or_default();
        f.loading_more = false;
        f.wanted = false;
        f.budget = PAGES_IN_A_ROW;
        if f.entries.is_empty() {
            f.state = ViewStatus::Loading;
        }
        first_page(&mut m, filter, false)
    };
    ctx.spawn_pending(load(ctx.clone(), page));
}

/// A filter of the list changed: the shown tab may need older pages.
pub(super) fn choice_changed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let page = {
        let mut m = ctx.model.lock().unwrap();
        for f in m.views.activity.feeds.values_mut() {
            f.budget = PAGES_IN_A_ROW;
        }
        next_page(&mut m)
    };
    if let Some(page) = page {
        ctx.spawn_pending(load(ctx.clone(), page));
    }
}

/// Once per run, after a sync: page 1 of All in the background, for the badge. A failure
/// stays quiet.
pub(super) fn after_sync<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let page = {
        let mut m = ctx.model.lock().unwrap();
        if std::mem::replace(&mut m.views.activity.badge_started, true) {
            return;
        }
        first_page(&mut m, ActivityFilter::All, true)
    };
    ctx.spawn_pending(load(ctx.clone(), page));
}

/// A live event may have changed the Activity feed (#32): page 1 of All again for the badge.
/// One reload at a time, at most one per [`ACTIVITY_REFRESH`]; a trigger while one runs asks
/// for one more after it.
pub(crate) fn refresh_badge<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    {
        let mut m = ctx.model.lock().unwrap();
        let a = &mut m.views.activity;
        if a.refresh_running {
            a.refresh_again = true;
            return;
        }
        a.refresh_running = true;
    }
    tokio::spawn(refresh_loop(ctx.clone()));
}

async fn refresh_loop<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    loop {
        let at = {
            let m = ctx.model.lock().unwrap();
            let settle = tokio::time::Instant::now() + ACTIVITY_SETTLE;
            let last = m.views.activity.refresh_last;
            last.map_or(settle, |l| (l + ACTIVITY_REFRESH).max(settle))
        };
        tokio::time::sleep_until(at).await;
        {
            let mut m = ctx.model.lock().unwrap();
            let a = &mut m.views.activity;
            // Triggers until now are in this reload.
            a.refresh_again = false;
            a.refresh_last = Some(tokio::time::Instant::now());
        }
        refresh(&ctx).await;
        let mut m = ctx.model.lock().unwrap();
        let a = &mut m.views.activity;
        if !a.refresh_again {
            a.refresh_running = false;
            return;
        }
    }
}

/// One badge reload: page 1 of All merged into the loaded feed. A failure stays quiet.
async fn refresh<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let filter = ActivityFilter::All;
    let since = ctx.model.lock().unwrap().views.activity.mark_seq;
    let r = async {
        let page = ctx
            .source
            .activity_feed(filter.types(), None, ACTIVITY_PAGE)
            .await?;
        let entries = hydrate(ctx, page.items).await?;
        Ok::<_, SyncError>((entries, page.next_cursor))
    }
    .await;
    let Ok((mut entries, next)) = r else { return };
    let older = {
        let mut m = ctx.model.lock().unwrap();
        let a = &mut m.views.activity;
        a.keep_marks(&mut entries, since);
        let f = a.feeds.entry(filter).or_default();
        f.refresh_first(entries, next);
        m.views.touch();
        next_page(&mut m)
    };
    ctx.publish();
    if let Some(page) = older {
        ctx.spawn_pending(load(ctx.clone(), page));
    }
}

/// [`Command::LoadMoreActivity`]: the shown filter's next page, one at a time, and more while a
/// filter hides items. After a failed first page it reads that one again, then pages on.
fn load_more<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let next = {
        let mut m = ctx.model.lock().unwrap();
        let Some(ViewKind::Activity(filter)) = m.views.side else {
            return;
        };
        let Some(f) = m.views.activity.feeds.get_mut(&filter) else {
            return;
        };
        let retry = matches!(f.state, ViewStatus::Error(_));
        let none_left = f.state != ViewStatus::Ready || f.cursor.is_none();
        if f.loading_more || (retry && f.loading_first) || (!retry && none_left) {
            return;
        }
        f.budget = PAGES_IN_A_ROW;
        f.wanted = true;
        if retry {
            f.state = match f.entries.is_empty() {
                true => ViewStatus::Loading,
                false => ViewStatus::Ready,
            };
            Some(first_page(&mut m, filter, false))
        } else {
            next_page(&mut m)
        }
    };
    ctx.publish();
    if let Some(next) = next {
        ctx.spawn_pending(load(ctx.clone(), next));
    }
}

/// Loads `page`, then the older ones that are wanted.
async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, page: Page) {
    let mut next = Some(page);
    while let Some(page) = next {
        next = load_page(&ctx, page).await;
    }
}

/// Loads one page and returns the next one to load.
async fn load_page<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, page: Page) -> Option<Page> {
    let Page { filter, cursor, .. } = page;
    let r = async {
        let page = ctx
            .source
            .activity_feed(filter.types(), cursor.as_deref(), ACTIVITY_PAGE)
            .await?;
        let entries = hydrate(ctx, page.items).await?;
        Ok::<_, SyncError>((entries, page.next_cursor))
    }
    .await;
    let (err, next) = {
        let mut m = ctx.model.lock().unwrap();
        let a = &mut m.views.activity;
        if a.feeds.get(&filter)?.seq != page.seq {
            return None;
        }
        let r = r.map(|(mut entries, next)| {
            a.keep_marks(&mut entries, page.since);
            (entries, next)
        });
        let f = a.feeds.get_mut(&filter)?;
        f.loading_more = false;
        f.loading_first = false;
        let err = match r {
            Ok((entries, next)) => {
                if cursor.is_none() {
                    f.entries.clear();
                }
                f.add(entries);
                f.cursor = next;
                f.state = ViewStatus::Ready;
                None
            }
            Err(_) if page.quiet => None,
            Err(e) => {
                f.wanted = false;
                if cursor.is_none() {
                    f.state = ViewStatus::Error(user_message(&e));
                }
                Some(e)
            }
        };
        m.views.touch();
        let next = match err {
            None => next_page(&mut m),
            Some(_) => None,
        };
        (err, next)
    };
    after(ctx, err);
    next
}

/// Entries for the feed items this view draws, with their messages and the people they
/// name. Bodies Slack does not give (or a failed `messages.list`) leave the entry without.
async fn hydrate<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    items: Vec<slack_api::ActivityItem>,
) -> Result<Vec<Entry>, SyncError> {
    let items: Vec<_> = items
        .into_iter()
        .filter_map(|i| Some((kind_of(&i.kind)?, i)))
        .collect();
    let mut ids: Vec<(String, Vec<String>)> = Vec::new();
    for (_, i) in &items {
        let (Some(channel), Some(ts)) = (&i.channel, &i.ts) else {
            continue;
        };
        match ids.iter_mut().find(|(c, _)| c == channel) {
            Some((_, list)) if !list.contains(ts) => list.push(ts.clone()),
            Some(_) => {}
            None => ids.push((channel.clone(), vec![ts.clone()])),
        }
    }
    let found = match ids.is_empty() {
        true => HashMap::new(),
        false => match ctx.source.messages_list(&ids).await {
            Ok(found) => found,
            Err(e @ slack_api::Error::InvalidAuth) => return Err(e.into()),
            Err(_) => HashMap::new(),
        },
    };
    let recs: Vec<_> = found
        .into_iter()
        .flat_map(|(channel, msgs)| records(&channel, msgs))
        .collect();
    let mut people = authors(&recs);
    people.extend(
        items
            .iter()
            .filter_map(|(_, i)| i.reactor.clone().or_else(|| i.author.clone())),
    );
    let missing = ctx.known_users(people)?;
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)?;
    Ok(items
        .into_iter()
        .map(|(kind, item)| {
            let msg = recs
                .iter()
                .find(|r| {
                    Some(&r.channel) == item.channel.as_ref() && Some(&r.ts) == item.ts.as_ref()
                })
                .cloned();
            Entry { item, kind, msg }
        })
        .collect())
}

impl<S: SlackSource + 'static> Change<S> for ActivityEntry {
    /// Unread.
    type Value = bool;

    fn turns(m: &mut Model) -> &mut InTurn<Self, bool> {
        &mut m.views.activity.turns
    }

    /// One feed may be older than another: unread in any counts.
    fn now(&self, m: &Model) -> Option<bool> {
        let feeds = m.views.activity.feeds.values();
        let items = feeds.flat_map(|f| &f.entries).map(|e| &e.item);
        let states = items.filter(|i| i.key == self.key).map(|i| i.is_unread);
        states.reduce(|a, b| a || b)
    }

    /// A cleared item shows again when it stays unread.
    fn show(&self, _: &Ctx<S>, m: &mut Model, unread: &bool) {
        m.views.activity.mark(&self.key, *unread);
        m.views.touch();
    }

    async fn send(&self, ctx: &Arc<Ctx<S>>, _: &bool, unread: &bool) -> slack_api::Result<()> {
        let entry = std::slice::from_ref(self);
        ctx.source.activity_mark(entry, !unread).await
    }

    async fn read(&self, ctx: &Arc<Ctx<S>>, _: &bool, _: &bool) -> Option<bool> {
        let items = async {
            let types = ActivityFilter::All.types();
            let page = ctx.source.activity_feed(types, None, ACTIVITY_PAGE);
            Some(page.await.ok()?.items)
        };
        let items = ctx.rereads.activity_read.read((), items).await?;
        let item = items.iter().find(|i| i.key == self.key)?;
        Some(item.is_unread)
    }

    fn words(&self, e: &slack_api::Error, _: &bool, unread: &bool) -> String {
        let state = if *unread { "unread" } else { "read" };
        let other = format!("Couldn't mark as {state}. Try again.");
        refusal(e, &format!("mark this as {state}"), &other)
    }
}

/// Marks `key` at once; the caller publishes.
fn set_read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &str, read: bool) {
    let entry = {
        let m = ctx.model.lock().unwrap();
        m.views.activity.entry(key).map(|e| e.item.entry())
    };
    if let Some(entry) = entry {
        change(ctx, entry, |unread| (*unread == read).then_some(!read));
    }
}

/// [`Command::ActivityMarkRead`].
fn mark<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: String, read: bool) {
    set_read(ctx, &key, read);
    ctx.publish();
}

/// [`Command::ActivityClear`] (D8): read, and hidden for this run.
fn clear<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: String) {
    {
        let mut m = ctx.model.lock().unwrap();
        if m.views.activity.hidden.insert(key.clone()) {
            m.views.touch();
        }
    }
    set_read(ctx, &key, true);
    ctx.publish();
}

/// [`Command::OpenActivityItem`]: marks it read and opens it. A thread opens in its pane,
/// anything else jumps to the message.
fn open_item<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: String) {
    let target = {
        let m = ctx.model.lock().unwrap();
        m.views.activity.entry(&key).and_then(|e| {
            let i = &e.item;
            let (channel, ts) = e.place()?;
            let thread_ts = i
                .thread_ts
                .clone()
                .or_else(|| e.msg.as_ref().and_then(|m| m.thread_ts.clone()));
            Some((e.kind, channel.to_string(), ts.to_string(), thread_ts))
        })
    };
    let Some((kind, channel, ts, thread_ts)) = target else {
        return;
    };
    set_read(ctx, &key, true);
    match (kind, thread_ts) {
        (ActivityKind::Thread, Some(root)) => {
            if open_recorded(ctx, channel.clone()) {
                open_thread_pane(ctx, channel, root);
            } else {
                jump_to(ctx, channel, ts, Some(root));
            }
        }
        (_, thread_ts) => jump_to(ctx, channel, ts, thread_ts),
    }
}
