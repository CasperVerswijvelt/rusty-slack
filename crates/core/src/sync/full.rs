//! The full sync: [`sync`] and what it fetches, run on launch, on refresh and after events.

use super::history::fetch_history;
use super::serve::{Ctx, SyncError, start_realtime};
use super::users::{
    drop_token, fetch_users, has_picture, keep_last_read, merge, peers, user_record,
};
use super::{MEMORY_CACHE, Status};
use super::{activity, closed_dms, later};
use crate::custom_emoji::CustomEmoji;
use crate::presence;
use crate::source::{SlackSource, api_base};
use slack_store::WorkspaceRecord;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// A sync for an event that needs Slack's newer lists (a new or reopened DM): one already
/// running started too early, so another follows it.
pub(crate) async fn sync_fresh<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    // Set before the try: a sync that ends after it sees the flag, else this one runs.
    ctx.sync_again.store(true, Ordering::SeqCst);
    sync(ctx, false).await;
}

pub(crate) async fn sync<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, refetch_selected: bool) {
    sync_run(ctx, refetch_selected, false).await;
}

/// [`sync`] for catch-up: a rate limit that ends it is not reported but returns its
/// `Retry-After`.
pub(crate) async fn sync_or_limit<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) -> Option<Duration> {
    sync_run(ctx, false, true).await
}

async fn sync_run<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    mut refetch_selected: bool,
    quiet_limit: bool,
) -> Option<Duration> {
    loop {
        if ctx.syncing.swap(true, Ordering::SeqCst) {
            return None;
        }
        // This sync answers every ask made before it started.
        ctx.sync_again.store(false, Ordering::SeqCst);
        refetch_selected |= ctx.refetch_again.swap(false, Ordering::SeqCst);
        // Held until the loads that start after a sync are counted themselves: Ready is set
        // before they begin.
        let sync_pending = ctx.pending();
        let r = sync_inner(&ctx).await;
        ctx.sync_ok.store(r.is_ok(), Ordering::SeqCst);
        ctx.syncing.store(false, Ordering::SeqCst);
        if let Err(e) = r {
            let limit = e.retry_after().filter(|_| quiet_limit);
            if limit.is_none() {
                ctx.fail(e);
            }
            // An ask made during the failed run still runs, with its refetch (#30); a
            // failure alone never retries, and a signed out session stops.
            if *ctx.stop.borrow() || !ctx.sync_again.load(Ordering::SeqCst) {
                return limit;
            }
            continue;
        }
        start_realtime(&ctx);
        activity::after_sync(&ctx);
        later::after_sync(&ctx);
        super::scheduled::after_sync(&ctx);
        super::views::load_follows(&ctx);
        drop(sync_pending);
        ctx.publish();
        let selected = ctx.model.lock().unwrap().selected.clone();
        if refetch_selected && let Some(id) = selected {
            fetch_history(&ctx, id).await;
        }
        if !ctx.sync_again.load(Ordering::SeqCst) {
            return None;
        }
        refetch_selected = false;
    }
}

async fn sync_inner<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) -> Result<(), SyncError> {
    let src = &ctx.source;
    let auth = src.auth_test().await?;
    // Later calls go to the team url `auth.test` gives, if it is Slack's.
    let accepted = api_base(&auth.url);
    if let Some(api) = &accepted {
        src.set_api_base(api.clone());
    }
    // Off the critical path: the sidebar does not wait for it, a failed sync does not drop it.
    tokio::spawn(refresh_emoji(ctx.clone()));
    tokio::spawn(super::share::refresh_quick_reactions(ctx.clone()));
    tokio::spawn(super::ac::refresh_groups(ctx.clone()));
    tokio::spawn(super::slash::refresh_commands(ctx.clone()));
    tokio::spawn(super::dnd::refresh(ctx.clone()));
    let (mute_gen, closed_gen, sort_gen, since, notify_gen, member_gen) = {
        let m = ctx.model.lock().unwrap();
        let gens = (
            m.mute_gen,
            m.closed.generation(),
            m.sort_gen,
            m.reads.generation,
        );
        (gens.0, gens.1, gens.2, gens.3, m.notify_gen, m.member_gen)
    };
    // Sections load alongside; their failure never fails the sync.
    let (boot_counts, sections) = tokio::join!(
        async { tokio::try_join!(src.user_boot(), src.counts()) },
        super::sections::fetch_sections(ctx),
    );
    let (boot, counts) = boot_counts?;
    tokio::spawn(super::gifs::refresh_allowed(
        ctx.clone(),
        auth.team_id.clone(),
        boot.enterprise_id.is_some(),
    ));
    let (mut convs, unexplained) = merge(&boot, &counts, &auth.user_id);
    if convs.is_empty() && unexplained {
        return Err(SyncError::Unreadable);
    }
    // The cache's copy; the model's is checked again under the lock that applies it, and
    // rows whose read state changed in between are written again.
    let kept_at = {
        let m = ctx.model.lock().unwrap();
        m.keep_membership(&mut convs, member_gen);
        keep_last_read(&mut convs, &m, since);
        m.reads.generation
    };
    let icon = boot.team.icon.clone().map(drop_token);
    let me = user_record(boot.self_user.clone());
    let written = (|| {
        let store = ctx.store.lock().unwrap();
        let team_url = match accepted {
            Some(_) => auth.url.to_string(),
            None => store.workspace()?.map(|w| w.team_url).unwrap_or_default(),
        };
        store.put_workspace(&WorkspaceRecord {
            team_id: auth.team_id.clone(),
            team_name: auth.team.clone(),
            team_url: team_url.clone(),
            self_user_id: auth.user_id.clone(),
            icon_url: icon.clone(),
        })?;
        store.replace_conversations(&convs)?;
        Ok::<_, SyncError>(team_url)
    })();
    let team_url = match written {
        Ok(url) => url,
        Err(e) => {
            // Slack's newer read cursor stands without the cache: raises apply, nothing else.
            ctx.model.lock().unwrap().apply_raises(&convs);
            return Err(e);
        }
    };
    let peers = peers(&convs).into_iter().collect();
    let (muted, rewrite, lost_row) = {
        let mut m = ctx.model.lock().unwrap();
        m.workspace_name = auth.team;
        m.workspace_url = team_url;
        m.self_id = Some(auth.user_id);
        m.self_admin = boot.self_user.is_admin || boot.self_user.is_owner;
        m.team_id = Some(auth.team_id);
        m.edge_scope = Some(boot.edge_scope_id().to_string());
        m.workspace_icon = icon;
        // Again: a join or leave may have come while the cache was written.
        m.keep_membership(&mut convs, member_gen);
        keep_last_read(&mut convs, &m, since);
        for c in &convs {
            m.read_elsewhere(&c.id, c.last_read.as_deref());
        }
        m.apply_raises(&convs);
        let lost_row = m.take_archived(&convs, &boot.channels, member_gen);
        // A DM reopened since this sync began is newer than boot's list.
        let reopened = closed_dms::reopened(&m, &convs, closed_gen);
        let rewrite: Vec<_> = convs
            .iter()
            .filter(|c| m.reads.touched_since(&c.id, kept_at))
            .chain(&reopened)
            .cloned()
            .collect();
        convs.extend(reopened);
        m.convs = convs;
        m.general = boot
            .channels
            .iter()
            .find(|c| c.is_general == Some(true))
            .map(|c| c.id.clone());
        m.views.set_thread_counts(counts.threads);
        // A prefs read or pref_change since this sync began is newer than boot's (D9).
        if m.notify_gen == notify_gen {
            m.notify = crate::notify_prefs::NotifyPrefs::from_prefs(&boot.notify_prefs);
            if let Some(s) = crate::notify_prefs::DndSchedule::from_prefs(&boot.notify_prefs) {
                m.dnd.schedule = Some(s);
            }
        }
        // A mute pref_change since this sync began is newer than boot's lists.
        let muted = (m.mute_gen == mute_gen).then(|| {
            m.muted = boot
                .muted
                .iter()
                .map(|(pref, ids)| (pref.clone(), ids.iter().cloned().collect()))
                .collect();
            m.muted_ids()
        });
        (muted, rewrite, lost_row)
    };
    closed_dms::synced(ctx, &boot, &counts, closed_gen);
    // Whether you are still in it, and may unarchive it.
    if let Some(open) = lost_row {
        super::details::on_open(ctx, &open);
    }
    if !rewrite.is_empty() {
        ctx.store.lock().unwrap().put_conversations(&rewrite)?;
    }
    if let Some(ids) = muted {
        ctx.store.lock().unwrap().replace_muted(&ids)?;
    }
    super::sidebar_filter::boot(ctx, boot.sidebar_behavior.as_deref());
    super::sections::apply(ctx, sections, boot.channel_sort.as_deref(), sort_gen)?;
    ctx.spawn_pending(super::sections::refresh_starred(ctx.clone()));
    presence::subscribe(ctx);
    // Boot's `self.profile` carries no picture URLs (only `avatar_hash`), so the signed-in
    // user's picture comes from what is known, else from `users.info` below.
    let me_id = me.id.clone();
    ctx.add_users(vec![me])?;
    let me_id = ctx
        .model
        .lock()
        .unwrap()
        .users
        .get(&me_id)
        .is_none_or(|u| !has_picture(u))
        .then_some(me_id);
    let mut missing = ctx.known_users(peers)?;
    missing.extend(me_id);
    // The sidebar shows now with the peers the cache knows; the rest fill in once fetched.
    ctx.publish();
    let fetched = fetch_users(src, missing).await?;
    ctx.add_users(fetched)?;
    // Shown once: "Try again" or the next success clears it.
    ctx.model.lock().unwrap().status = if ctx.in_memory.swap(false, Ordering::SeqCst) {
        Status::Error(MEMORY_CACHE.into())
    } else {
        Status::Ready
    };
    Ok(())
}

/// Fetches `emoji.list` once per launch into the cache and the model. The flag stays set
/// only after a success: a failure keeps what the cache had and tries again at the next sync.
async fn refresh_emoji<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    if ctx.emoji_fetched.swap(true, Ordering::SeqCst) {
        return;
    }
    let Ok(list) = ctx.source.emoji_list().await else {
        ctx.emoji_fetched.store(false, Ordering::SeqCst);
        return;
    };
    let pairs: Vec<(String, String)> = list
        .emoji
        .into_iter()
        .map(|(name, v)| match v {
            slack_api::EmojiValue::Url(url) => (name, drop_token(url)),
            slack_api::EmojiValue::Alias(target) => (name, format!("alias:{target}")),
        })
        .collect();
    // A cache that cannot be written still gives this launch its emoji.
    let _ = ctx.store.lock().unwrap().replace_custom_emoji(&pairs);
    ctx.model
        .lock()
        .unwrap()
        .set_emoji(CustomEmoji::from_pairs(pairs));
    ctx.publish();
}
