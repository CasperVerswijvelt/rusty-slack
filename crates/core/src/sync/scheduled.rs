//! Scheduled messages (D21, D23): the list, scheduling, deleting, sending now and
//! rescheduling and editing (#41). A message is never deleted before its replacement exists, and a composer is
//! cleared only after Slack accepted the schedule.

use super::serve::{Ctx, SyncError, user_message};
use super::{Command, views};
use crate::compose::{Outgoing, new_client_msg_id};
use crate::drafts::{self, composer_key};
use crate::saved::now_secs;
use crate::schedule::{Purpose, sentence, validate_custom, when_label};
use crate::source::SlackSource;
use crate::views::{ViewKind, ViewStatus};
use slack_api::ScheduledMessage;
use std::sync::Arc;

/// Most `chat.scheduledMessages.list` pages one load reads.
const PAGES: usize = 20;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    let ctx = ctx.clone();
    match cmd {
        Command::Schedule {
            channel,
            thread_ts,
            text,
            post_at,
        } => {
            tokio::spawn(schedule(
                ctx,
                channel,
                thread_ts,
                Outgoing::Text(text),
                post_at,
            ));
        }
        Command::ScheduleDoc {
            conversation,
            thread,
            doc,
            post_at,
        } => {
            tokio::spawn(schedule(
                ctx,
                conversation,
                thread,
                Outgoing::Doc(doc),
                post_at,
            ));
        }
        Command::LoadScheduled => start(&ctx),
        Command::DeleteScheduled { channel, id } => {
            tokio::spawn(delete(ctx, channel, id));
        }
        Command::SendScheduledNow { channel, id } => {
            tokio::spawn(send_now(ctx, channel, id));
        }
        Command::Reschedule {
            channel,
            id,
            post_at,
        } => {
            tokio::spawn(reschedule(ctx, channel, id, post_at));
        }
        Command::EditScheduled { id, doc } => {
            tokio::spawn(edit(ctx, id, doc));
        }
        _ => {}
    }
}

/// Once per run, after a sync: the counts. A failure changes nothing.
pub(super) fn after_sync<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    if std::mem::replace(&mut ctx.model.lock().unwrap().scheduled.started, true) {
        return;
    }
    begin(ctx, true);
}

/// The Scheduled view opened or [`Command::LoadScheduled`]: loads again; the list shown stays
/// meanwhile.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    {
        let mut m = ctx.model.lock().unwrap();
        m.scheduled.started = true;
        if matches!(m.scheduled.status, ViewStatus::Error(_)) {
            m.scheduled.status = ViewStatus::Loading;
            m.views.touch();
        }
    }
    begin(ctx, false);
}

/// Starts a load. `quiet`: a failure changes nothing.
fn begin<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, quiet: bool) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        m.scheduled.seq += 1;
        m.scheduled.seq
    };
    tokio::spawn(load(ctx.clone(), seq, quiet));
}

/// Every page of the list. An answer older than a local change is dropped.
async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, seq: u64, quiet: bool) {
    let r = async {
        let mut items = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..PAGES {
            let (page, next) = ctx.source.chat_scheduled_list(cursor.as_deref()).await?;
            items.extend(page);
            cursor = next;
            if cursor.is_none() {
                break;
            }
        }
        Ok::<_, SyncError>(items)
    }
    .await;
    let (err, live) = {
        let mut m = ctx.model.lock().unwrap();
        if m.scheduled.seq != seq {
            return;
        }
        let err = match r {
            Ok(items) => {
                m.scheduled.set(items);
                m.scheduled.status = ViewStatus::Ready;
                None
            }
            Err(e) => {
                if !quiet {
                    m.scheduled.status = ViewStatus::Error(user_message(&e));
                }
                Some(e)
            }
        };
        m.views.touch();
        // The list can lag a fresh schedule: its thread stays for a grace window.
        let live = m.scheduled.thread_keep(now_secs());
        (err, live)
    };
    if err.is_none() {
        let _ = ctx.store.lock().unwrap().retain_scheduled_threads(&live);
    }
    views::after(&ctx, err);
}

/// Why Slack refused a schedule, in plain words.
fn refusal(e: &slack_api::Error) -> &'static str {
    refusal_or(e, "Could not schedule the message.")
}

/// As [`refusal`], with `other` for a reason that has no words of its own.
fn refusal_or(e: &slack_api::Error, other: &'static str) -> &'static str {
    match e {
        slack_api::Error::Slack { code } => match code.as_str() {
            "time_in_past" => "That time has passed.",
            "time_too_far" => "Pick a time within 120 days.",
            "restricted_too_many" => "Too many scheduled messages in this conversation.",
            _ => other,
        },
        _ => other,
    }
}

async fn schedule<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    channel: String,
    thread_ts: Option<String>,
    out: Outgoing,
    post_at: i64,
) {
    let Some(encoded) = out.wire_text() else {
        return;
    };
    if let Err(why) = validate_custom(post_at, now_secs(), Purpose::Schedule) {
        return ctx.toast(why, None);
    }
    let key = composer_key(&channel, thread_ts.as_deref());
    let draft = ctx.drafts.lock().unwrap().generation(&key);
    let r = match out.doc() {
        Some(doc) => {
            let emoji = ctx.model.lock().unwrap().emoji.clone();
            let blocks = doc.to_blocks(&emoji);
            let thread = thread_ts.as_deref();
            ctx.source
                .schedule_blocks(&channel, post_at, &blocks, thread)
                .await
        }
        None => {
            ctx.source
                .chat_schedule_message(&channel, post_at, &encoded, thread_ts.as_deref())
                .await
        }
    };
    let item = match r {
        // Slack may answer blocks without its text: the list shows the mrkdwn until reloaded.
        Ok(mut item) => {
            if item.text.is_empty() {
                item.text = encoded;
            }
            if item.blocks.is_empty()
                && let Some(doc) = out.doc()
            {
                let emoji = ctx.model.lock().unwrap().emoji.clone();
                item.blocks = doc.to_blocks(&emoji);
            }
            item
        }
        Err(e) => {
            let why = refusal(&e);
            return ctx.write_failed(e, Some(why));
        }
    };
    let when = when_label(now_secs(), item.post_at, ctx.tz());
    remember(&ctx, &channel, &item.id, thread_ts.as_deref());
    {
        let mut m = ctx.model.lock().unwrap();
        m.scheduled.scheduled_here(&item.id, now_secs());
        m.scheduled.add(item);
        m.scheduled.clear_composer(key.clone(), &out);
        m.views.touch();
    }
    // The composer's own edits since the send keep their draft.
    let _ = drafts::sent(&ctx, &key, draft);
    ctx.toast_action(
        format!("Message scheduled for {}", sentence(when)),
        "See all",
        Some(Command::OpenView(ViewKind::Scheduled)),
    );
    begin(&ctx, true);
}

async fn delete<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, channel: String, id: String) {
    match ctx.source.chat_delete_scheduled(&channel, &id).await {
        Ok(()) => {
            {
                let mut m = ctx.model.lock().unwrap();
                m.scheduled.remove(&id);
                m.views.touch();
            }
            forget(&ctx, &id);
            ctx.toast("Scheduled message deleted", None);
            begin(&ctx, true);
        }
        Err(e) => ctx.write_failed(e, Some("Could not delete the scheduled message.")),
    }
}

/// Stores the thread of reply `id` (the list does not return it), so it survives a restart.
fn remember<S>(ctx: &Ctx<S>, channel: &str, id: &str, thread: Option<&str>) {
    if let Some(t) = thread {
        let _ = ctx
            .store
            .lock()
            .unwrap()
            .put_scheduled_thread(id, channel, t);
    }
}

fn forget<S>(ctx: &Ctx<S>, id: &str) {
    let _ = ctx.store.lock().unwrap().delete_scheduled_thread(id);
}

/// The scheduled message `id` and the thread it replies in.
fn find<S>(ctx: &Ctx<S>, id: &str) -> Option<(ScheduledMessage, Option<String>)> {
    let m = ctx.model.lock().unwrap();
    let item = m.scheduled.find(id)?.clone();
    drop(m);
    let thread = ctx
        .store
        .lock()
        .unwrap()
        .scheduled_thread(id)
        .ok()
        .flatten();
    Some((item, thread))
}

async fn send_now<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, channel: String, id: String) {
    let Some((item, thread)) = find(&ctx, &id) else {
        return;
    };
    // Posted first: a failure sends nothing and the schedule stays.
    let r = if item.blocks.is_empty() {
        ctx.source
            .post_message(&channel, &item.text, thread.as_deref(), false)
            .await
            .map(|_| ())
    } else {
        ctx.source
            .post_blocks(
                &channel,
                &item.blocks,
                &new_client_msg_id(),
                thread.as_deref(),
                false,
            )
            .await
            .map(|_| ())
    };
    if let Err(e) = r {
        return ctx.write_failed(e, Some("Could not send the message now."));
    }
    let open = ctx.model.lock().unwrap().selected.as_deref() == Some(channel.as_str());
    if open {
        super::history::fetch_history(&ctx, channel.clone()).await;
    }
    match ctx.source.chat_delete_scheduled(&channel, &id).await {
        Ok(()) => {
            {
                let mut m = ctx.model.lock().unwrap();
                m.scheduled.remove(&id);
                m.views.touch();
            }
            forget(&ctx, &id);
            ctx.toast("Message sent", None);
        }
        Err(e) => ctx.write_failed(
            e,
            Some("Sent, but the scheduled message is still there. Delete it to avoid a repeat."),
        ),
    }
    begin(&ctx, true);
}

async fn reschedule<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    channel: String,
    id: String,
    post_at: i64,
) {
    let Some((old, thread)) = find(&ctx, &id) else {
        return;
    };
    if let Err(why) = validate_custom(post_at, now_secs(), Purpose::Schedule) {
        return ctx.toast(why, None);
    }
    // The new one first: the old one goes only once it exists.
    let r = if old.blocks.is_empty() {
        ctx.source
            .chat_schedule_message(&channel, post_at, &old.text, thread.as_deref())
            .await
    } else {
        ctx.source
            .schedule_blocks(&channel, post_at, &old.blocks, thread.as_deref())
            .await
    };
    let new = match r {
        Ok(mut new) => {
            if new.text.is_empty() {
                new.text = old.text.clone();
            }
            if new.blocks.is_empty() {
                new.blocks = old.blocks.clone();
            }
            new
        }
        Err(e) => {
            let why = refusal(&e);
            return ctx.write_failed(e, Some(why));
        }
    };
    let when = when_label(now_secs(), new.post_at, ctx.tz());
    remember(&ctx, &channel, &new.id, thread.as_deref());
    {
        let mut m = ctx.model.lock().unwrap();
        m.scheduled.scheduled_here(&new.id, now_secs());
        m.scheduled.add(new);
        m.views.touch();
    }
    match ctx.source.chat_delete_scheduled(&channel, &id).await {
        Ok(()) => {
            {
                let mut m = ctx.model.lock().unwrap();
                m.scheduled.remove(&id);
                m.views.touch();
            }
            forget(&ctx, &id);
            ctx.toast(format!("Message rescheduled for {}", sentence(when)), None);
        }
        Err(e) => ctx.write_failed(
            e,
            Some("Rescheduled, but the earlier scheduled message is still there."),
        ),
    }
    begin(&ctx, true);
}

async fn edit<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String, doc: crate::Doc) {
    let Some((old, thread)) = find(&ctx, &id) else {
        return;
    };
    if doc.is_empty() {
        return;
    }
    let channel = old.channel.clone();
    let blocks = {
        let emoji = ctx.model.lock().unwrap().emoji.clone();
        doc.to_blocks(&emoji)
    };
    // The new one first, at the same time: the old one goes only once it exists.
    let r = ctx
        .source
        .schedule_blocks(&channel, old.post_at, &blocks, thread.as_deref())
        .await;
    let new = match r {
        // Slack may answer blocks without its text: the list shows the mrkdwn until reloaded.
        Ok(mut new) => {
            if new.text.is_empty() {
                new.text = doc.to_mrkdwn();
            }
            if new.blocks.is_empty() {
                new.blocks = blocks;
            }
            new
        }
        Err(e) => {
            let why = refusal_or(&e, "Could not edit the scheduled message.");
            return ctx.write_failed(e, Some(why));
        }
    };
    remember(&ctx, &channel, &new.id, thread.as_deref());
    {
        let mut m = ctx.model.lock().unwrap();
        m.scheduled.scheduled_here(&new.id, now_secs());
        m.scheduled.add(new);
        m.views.touch();
    }
    match ctx.source.chat_delete_scheduled(&channel, &id).await {
        Ok(()) => {
            {
                let mut m = ctx.model.lock().unwrap();
                m.scheduled.remove(&id);
                m.views.touch();
            }
            forget(&ctx, &id);
            ctx.toast("Scheduled message updated", None);
        }
        Err(e) => ctx.write_failed(
            e,
            Some("Saved, but the earlier version is still scheduled. Delete it to avoid sending both."),
        ),
    }
    begin(&ctx, true);
}
