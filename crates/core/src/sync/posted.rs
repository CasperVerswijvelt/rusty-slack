//! The message a send with files made: shown at once, and fetched again while Slack has not
//! finished its files.

use super::serve::{Ctx, SyncError};
use super::{THREAD_CAP, THREAD_PAGE, records};
use crate::source::SlackSource;
use crate::uploads::is_stub;
use std::sync::Arc;
use std::time::Duration;

/// A posted message whose files Slack has not finished is fetched again after these waits,
/// unless a file event came first (CL: 7.5 s doubling to 30 s).
const STUB_RETRIES: [Duration; 3] = [
    Duration::from_millis(7500),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// Shows the message Slack posted (its echo may have come first), and fetches it again while
/// its files are unfinished.
pub(super) fn show_posted<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    msg: slack_api::Message,
) -> Result<(), SyncError> {
    let root = msg.thread_ts.clone();
    let known = ctx.model.lock().unwrap().find(channel, &msg.ts).is_some();
    if known {
        crate::realtime_messages::on_changed(ctx, channel, msg.clone())?;
    }
    let Some(rec) = records(channel, vec![msg]).pop() else {
        return Ok(());
    };
    let unfinished = rec.files.is_empty() || rec.files.iter().any(is_stub);
    if !known {
        let parent = ctx.model.lock().unwrap().confirmed(rec.clone());
        let recs: Vec<_> = [rec.clone()].into_iter().chain(parent).collect();
        ctx.store.lock().unwrap().put_messages(channel, &recs)?;
    }
    super::thread_cards::reply_sent(ctx, channel, root.as_deref(), &rec.ts);
    if unfinished {
        tokio::spawn(settle(ctx.clone(), channel.to_string(), rec.ts, root));
    }
    Ok(())
}

/// Fetches message `ts` again after each of [`STUB_RETRIES`] until its files are finished.
async fn settle<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    channel: String,
    ts: String,
    root: Option<String>,
) {
    for wait in STUB_RETRIES {
        tokio::time::sleep(wait).await;
        if !refetch(&ctx, &channel, &ts, root.as_deref()).await {
            return;
        }
    }
}

/// Fetches message `ts` (a reply of `root`) and applies it; true while a file of it is still
/// unfinished.
async fn refetch<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    ts: &str,
    root: Option<&str>,
) -> bool {
    let Some(msg) = fetch(ctx, channel, ts, root).await else {
        return false;
    };
    let stub = msg.files.as_ref().is_none_or(|files| {
        files
            .iter()
            .any(|f| f.size.unwrap_or(0) == 0 && f.mimetype.as_deref().unwrap_or("").is_empty())
    });
    match crate::realtime_messages::on_changed(ctx, channel, msg) {
        Ok(true) => ctx.publish(),
        Ok(false) => {}
        Err(e) => ctx.fail(e),
    }
    stub
}

/// Message `ts` as Slack has it, loaded here or not. A reply neither loaded nor cached is not
/// found.
pub(super) async fn read<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
) -> Option<slack_api::Message> {
    let loaded = ctx.model.lock().unwrap().find(channel, ts).cloned();
    let row = loaded.or_else(|| {
        let store = ctx.store.lock().unwrap();
        store.message(channel, ts).ok().flatten()
    });
    let root = row.and_then(|r| r.thread_ts);
    fetch(ctx, channel, ts, root.as_deref()).await
}

/// Message `ts` (a reply of `root`) from Slack.
async fn fetch<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
    root: Option<&str>,
) -> Option<slack_api::Message> {
    if let Some(root) = root.filter(|r| *r != ts) {
        return find_reply(ctx, channel, root, ts).await;
    }
    let source = &ctx.source;
    let page = source.history_range(channel, Some(ts), Some(ts), true, 1);
    let messages = page.await.ok()?.messages;
    messages.into_iter().find(|m| m.ts == ts)
}

/// Reply `ts` of thread `root`. Slack's first page holds the newest replies and each cursor
/// goes older, so a new upload is found at once; an older reply pages back, at most
/// [`THREAD_CAP`] replies deep.
async fn find_reply<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    root: &str,
    ts: &str,
) -> Option<slack_api::Message> {
    let mut cursor: Option<String> = None;
    for _ in 0..THREAD_CAP.div_ceil(THREAD_PAGE as usize) {
        let page = ctx
            .source
            .replies(channel, root, THREAD_PAGE, cursor.as_deref())
            .await
            .ok()?;
        let older = page.next_cursor.filter(|_| page.has_more);
        if let Some(m) = page.messages.into_iter().find(|m| m.ts == ts) {
            return Some(m);
        }
        cursor = Some(older?);
    }
    None
}

/// `file_shared` or `file_change` of `file_id`: a loaded message showing it unfinished is
/// fetched again.
pub(crate) fn file_event<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, file_id: &str) {
    let found = {
        let m = ctx.model.lock().unwrap();
        let has =
            |r: &&slack_store::MessageRecord| r.files.iter().any(|f| f.id == file_id && is_stub(f));
        let channel = m.open.selected.as_ref().and_then(|c| {
            m.open
                .messages
                .iter()
                .find(has)
                .map(|r| (c.clone(), r.clone()))
        });
        let thread = || {
            let t = m.open.thread.as_ref()?;
            let r = t.messages.iter().find(has)?;
            Some((t.channel.clone(), r.clone()))
        };
        let listed = || {
            let r = m.views.threads.records().find(has)?;
            Some((r.channel.clone(), r.clone()))
        };
        channel.or_else(thread).or_else(listed)
    };
    let Some((channel, rec)) = found else {
        return;
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        refetch(&ctx, &channel, &rec.ts, rec.thread_ts.as_deref()).await;
    });
}
