//! Activity commands and fetches (D8): the feed per filter, bodies from `messages.list`,
//! mark read and unread, clear, and opening an item. Nothing here is cached.

use super::Command;
use super::serve::{Ctx, SyncError, open_recorded, open_thread_pane, user_message};
use super::users::{authors, fetch_users, records};
use super::views::{after, jump_to};
use crate::activity::{
    ACTIVITY_PAGE, ACTIVITY_REFRESH, ACTIVITY_SETTLE, ActivityKind, Entry, kind_of,
};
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

/// Loads the first page of `filter`; loaded items stay shown meanwhile.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, filter: ActivityFilter) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let f = m.views.activity.feeds.entry(filter).or_default();
        f.seq += 1;
        f.loading_more = false;
        if f.entries.is_empty() {
            f.state = ViewStatus::Loading;
        }
        f.seq
    };
    tokio::spawn(load(ctx.clone(), filter, seq, None, false));
}

/// Once per run, after a sync: page 1 of All in the background, for the badge. A failure
/// stays quiet.
pub(super) fn after_sync<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let a = &mut m.views.activity;
        if std::mem::replace(&mut a.badge_started, true) {
            return;
        }
        let f = a.feeds.entry(ActivityFilter::All).or_default();
        f.seq += 1;
        f.seq
    };
    tokio::spawn(load(ctx.clone(), ActivityFilter::All, seq, None, true));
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
        let seq = {
            let mut m = ctx.model.lock().unwrap();
            let a = &mut m.views.activity;
            // Triggers until now are in this reload.
            a.refresh_again = false;
            a.refresh_last = Some(tokio::time::Instant::now());
            a.badge_seq += 1;
            a.badge_seq
        };
        refresh(&ctx, seq).await;
        let mut m = ctx.model.lock().unwrap();
        let a = &mut m.views.activity;
        if !a.refresh_again {
            a.refresh_running = false;
            return;
        }
    }
}

/// One badge reload: page 1 of All merged into the loaded feed. A failure stays quiet.
async fn refresh<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, seq: u64) {
    let filter = ActivityFilter::All;
    let r = async {
        let page = ctx
            .source
            .activity_feed(filter.types(), None, ACTIVITY_PAGE)
            .await?;
        let entries = hydrate(ctx, page.items).await?;
        Ok::<_, SyncError>((entries, page.next_cursor))
    }
    .await;
    let Ok((entries, next)) = r else { return };
    {
        let mut m = ctx.model.lock().unwrap();
        let a = &mut m.views.activity;
        if a.badge_seq != seq {
            return;
        }
        a.feeds
            .entry(filter)
            .or_default()
            .refresh_first(entries, next);
        m.views.touch();
    }
    ctx.publish();
}

/// [`Command::LoadMoreActivity`]: the shown filter's next page, one at a time.
fn load_more<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let next = {
        let mut m = ctx.model.lock().unwrap();
        let Some(ViewKind::Activity(filter)) = m.views.side else {
            return;
        };
        let Some(f) = m.views.activity.feeds.get_mut(&filter) else {
            return;
        };
        if f.loading_more || f.state != ViewStatus::Ready {
            return;
        }
        let Some(cursor) = f.cursor.clone() else {
            return;
        };
        f.loading_more = true;
        let next = (filter, f.seq, cursor);
        m.views.touch();
        next
    };
    ctx.publish();
    tokio::spawn(load(ctx.clone(), next.0, next.1, Some(next.2), false));
}

/// One page of `filter`: the first (`cursor` `None`) replaces the list. `quiet`: a failure
/// changes nothing.
async fn load<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    filter: ActivityFilter,
    seq: u64,
    cursor: Option<String>,
    quiet: bool,
) {
    let r = async {
        let page = ctx
            .source
            .activity_feed(filter.types(), cursor.as_deref(), ACTIVITY_PAGE)
            .await?;
        let entries = hydrate(&ctx, page.items).await?;
        Ok::<_, SyncError>((entries, page.next_cursor))
    }
    .await;
    let err = {
        let mut m = ctx.model.lock().unwrap();
        let Some(f) = m.views.activity.feeds.get_mut(&filter) else {
            return;
        };
        if f.seq != seq {
            return;
        }
        f.loading_more = false;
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
            Err(_) if quiet => None,
            Err(e) => {
                if cursor.is_none() {
                    f.state = ViewStatus::Error(user_message(&e));
                }
                Some(e)
            }
        };
        m.views.touch();
        err
    };
    after(&ctx, err);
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

/// Sets `key` to `read` at once; returns its mark entry and whether it was unread before,
/// `None` when no feed has it or it already is.
fn set_read<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    key: &str,
    read: bool,
) -> Option<(ActivityEntry, bool)> {
    let mut m = ctx.model.lock().unwrap();
    let a = &mut m.views.activity;
    let entry = a.entry(key)?.item.entry();
    let before = a.set_unread(key, !read)?;
    if before == !read {
        return None;
    }
    m.views.touch();
    Some((entry, before))
}

/// Sends a mark; a failure puts back `before` (and shows `key` again when `unhide`).
fn send<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    entry: ActivityEntry,
    read: bool,
    before: bool,
    unhide: bool,
) {
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = ctx
            .source
            .activity_mark(std::slice::from_ref(&entry), read)
            .await;
        let Err(e) = r else { return };
        {
            let mut m = ctx.model.lock().unwrap();
            m.views.activity.set_unread(&entry.key, before);
            if unhide {
                m.views.activity.hidden.remove(&entry.key);
            }
            m.views.touch();
        }
        let text = if read {
            "Could not mark as read."
        } else {
            "Could not mark as unread."
        };
        ctx.write_failed(e, Some(text));
    });
}

/// [`Command::ActivityMarkRead`].
fn mark<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: String, read: bool) {
    let changed = set_read(ctx, &key, read);
    ctx.publish();
    if let Some((entry, before)) = changed {
        send(ctx, entry, read, before, false);
    }
}

/// [`Command::ActivityClear`] (D8): read, and hidden for this run.
fn clear<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: String) {
    let changed = set_read(ctx, &key, true);
    {
        let mut m = ctx.model.lock().unwrap();
        if m.views.activity.hidden.insert(key) {
            m.views.touch();
        }
    }
    ctx.publish();
    if let Some((entry, before)) = changed {
        send(ctx, entry, true, before, true);
    }
}

/// [`Command::OpenActivityItem`]: marks it read and opens it. A thread opens in its pane,
/// anything else jumps to the message.
fn open_item<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: String) {
    let target = {
        let m = ctx.model.lock().unwrap();
        m.views.activity.entry(&key).and_then(|e| {
            let i = &e.item;
            let ts =
                i.ts.clone()
                    .or_else(|| e.msg.as_ref().map(|m| m.ts.clone()))?;
            let thread_ts = i
                .thread_ts
                .clone()
                .or_else(|| e.msg.as_ref().and_then(|m| m.thread_ts.clone()));
            Some((e.kind, i.channel.clone()?, ts, thread_ts))
        })
    };
    let Some((kind, channel, ts, thread_ts)) = target else {
        return;
    };
    if let Some((entry, before)) = set_read(ctx, &key, true) {
        send(ctx, entry, true, before, false);
    }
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
