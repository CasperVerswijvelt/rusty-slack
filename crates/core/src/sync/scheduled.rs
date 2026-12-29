//! Scheduled messages (D21, D23): the list, scheduling, deleting, sending now, rescheduling
//! and editing. A message is never deleted before its replacement exists, and a composer is
//! cleared only after Slack accepted the schedule.
//! The rules of each command are on [`ScheduledCommand`].

use super::recording::unclear;
use super::serve::{Ctx, SyncError, user_message};
use super::{Command, ScheduledCommand, views};
use crate::compose::{Outgoing, new_client_msg_id};
use crate::drafts::{self, composer_key};
use crate::saved::now_secs;
use crate::schedule::{Purpose, sentence, validate_custom, when_label};
use crate::scheduled::{EditOutcome, THREAD_UNKNOWN};
use crate::source::SlackSource;
use crate::views::{ViewKind, ViewStatus};
use slack_api::ScheduledMessage;
use std::sync::Arc;

/// Most `chat.scheduledMessages.list` pages one load reads.
const PAGES: usize = 20;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: ScheduledCommand) {
    let ctx = ctx.clone();
    match cmd {
        ScheduledCommand::Schedule { channel, .. }
        | ScheduledCommand::SendScheduledNow { channel, .. }
            if ctx.refused_send(&channel) => {}
        ScheduledCommand::ScheduleDoc { conversation, .. } if ctx.refused_send(&conversation) => {}
        ScheduledCommand::Schedule {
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
        ScheduledCommand::ScheduleDoc {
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
        ScheduledCommand::LoadScheduled => start(&ctx),
        ScheduledCommand::DeleteScheduled { channel, id } => {
            tokio::spawn(delete(ctx, channel, id));
        }
        ScheduledCommand::SendScheduledNow { channel, id } => {
            tokio::spawn(send_now(ctx, channel, id));
        }
        ScheduledCommand::Reschedule {
            channel,
            id,
            post_at,
        } => {
            tokio::spawn(reschedule(ctx, channel, id, post_at));
        }
        ScheduledCommand::EditScheduled { id, doc } => {
            tokio::spawn(edit(ctx, id, doc));
        }
    }
}

/// Slack refuses `chat.scheduleMessage` and `chat.scheduledMessages.list` for a session token
/// (`not_allowed_token_type`, #70). Off: no load runs on its own and the UI shows scheduling
/// disabled. The code stays for a `drafts.*` route.
pub const SCHEDULING_AVAILABLE: bool = false;

/// Once per run, after a sync: the counts. A failure changes nothing.
pub(super) fn after_sync<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    if !SCHEDULING_AVAILABLE {
        return;
    }
    if std::mem::replace(&mut ctx.model.lock().unwrap().scheduled.started, true) {
        return;
    }
    begin(ctx, true);
}

/// The Scheduled view opened or [`ScheduledCommand::LoadScheduled`]: loads again; the list shown stays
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
    ctx.spawn_pending(load(ctx.clone(), seq, quiet));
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
        let store = ctx.store.lock().unwrap();
        let known = items
            .iter()
            .filter(|i| matches!(store.scheduled_thread(&i.id), Ok(Some(_))))
            .map(|i| i.id.clone())
            .collect();
        Ok::<_, SyncError>((items, known))
    }
    .await;
    let (err, live) = {
        let mut m = ctx.model.lock().unwrap();
        if m.scheduled.seq != seq {
            return;
        }
        let err = match r {
            Ok((items, known)) => {
                m.scheduled.set(items);
                m.scheduled.loaded_known(known);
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
fn refusal(e: &slack_api::Error) -> String {
    refusal_or(e, "Couldn't schedule the message. Try again.")
}

/// As [`refusal`], with `other` for a reason that has no words of its own.
fn refusal_or(e: &slack_api::Error, other: &str) -> String {
    let over = [
        ("time_in_past", "That time has passed."),
        ("time_too_far", "Pick a time within 120 days."),
        (
            "restricted_too_many",
            "Too many scheduled messages in this conversation.",
        ),
    ];
    crate::refusal::why(e, "schedule messages here", &over, other)
}

async fn schedule<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    channel: String,
    thread_ts: Option<String>,
    out: Outgoing,
    post_at: i64,
) {
    let custom = ctx.model.lock().unwrap().emoji.clone();
    let Some(encoded) = out.wire_text(&custom) else {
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
        Err(e) if unclear(&e) => return unsure(&ctx, MAYBE_SCHEDULED),
        Err(e) => {
            let why = refusal(&e);
            return ctx.write_failed(e, Some(&why));
        }
    };
    let when = when_label(now_secs(), item.post_at, ctx.tz(), ctx.clock());
    // One without an id is only in the list loaded below.
    let named = !item.id.is_empty();
    if named {
        remember(&ctx, &channel, &item.id, thread_ts.as_deref());
    }
    {
        let mut m = ctx.model.lock().unwrap();
        if named {
            m.scheduled.scheduled_here(&item.id, now_secs());
            m.scheduled.add(item);
        }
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
        Err(e) => ctx.write_failed(e, Some("Couldn't delete the scheduled message. Try again.")),
    }
}

/// Stores where message `id` goes (the list does not return it), so it survives a restart:
/// its thread, or `""` for top level.
fn remember<S>(ctx: &Ctx<S>, channel: &str, id: &str, thread: Option<&str>) {
    let stored =
        ctx.store
            .lock()
            .unwrap()
            .put_scheduled_thread(id, channel, thread.unwrap_or(TOP_LEVEL));
    if stored.is_ok() {
        ctx.model
            .lock()
            .unwrap()
            .scheduled
            .known
            .insert(id.to_string());
    }
}

fn forget<S>(ctx: &Ctx<S>, id: &str) {
    let _ = ctx.store.lock().unwrap().delete_scheduled_thread(id);
    ctx.model.lock().unwrap().scheduled.known.remove(id);
}

/// The stored thread of a top-level message.
const TOP_LEVEL: &str = "";

/// The scheduled message `id` and where it goes: `Some(None)` top level, `Some(Some(ts))` a
/// reply in thread `ts`, `None` unknown (scheduled elsewhere, or the cache was dropped).
type Found = (ScheduledMessage, Option<Option<String>>);

/// The scheduled message `id` and where it goes, when it is listed.
fn find<S>(ctx: &Ctx<S>, id: &str) -> Option<Found> {
    let m = ctx.model.lock().unwrap();
    let item = m.scheduled.find(id)?.clone();
    drop(m);
    let stored = ctx.store.lock().unwrap().scheduled_thread(id);
    let thread = match stored {
        Ok(Some(t)) if t == TOP_LEVEL => Some(None),
        Ok(Some(t)) => Some(Some(t)),
        _ => None,
    };
    Some((item, thread))
}

const MAYBE_SCHEDULED: &str = "Slack did not confirm it: it may be scheduled. Check the scheduled messages before you try again.";
const MAYBE_CHANGED: &str = "Slack did not confirm the change: it may be scheduled twice. Check \
                             the scheduled messages before you try again.";
const MAYBE_SENT: &str =
    "Slack did not confirm it: it may have been sent. Check the conversation before you try again.";

/// Slack's answer was lost: the list is read again and `words` say what to look at.
fn unsure<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, words: &str) {
    begin(ctx, true);
    ctx.toast(words, None);
}

async fn send_now<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, channel: String, id: String) {
    let Some((item, thread)) = find(&ctx, &id) else {
        return;
    };
    let Some(thread) = thread else {
        return ctx.toast(THREAD_UNKNOWN, None);
    };
    // Posted first: a failure sends nothing and the schedule stays.
    let r = if item.blocks.is_empty() {
        ctx.source
            .post_message(&channel, &item.text, thread.as_deref(), false)
            .await
            .map(|_| ())
    } else {
        let client_msg_id = {
            let mut m = ctx.model.lock().unwrap();
            let posting = m.scheduled.posting.entry(id.clone());
            posting.or_insert_with(new_client_msg_id).clone()
        };
        ctx.source
            .post_blocks(
                &channel,
                &item.blocks,
                &client_msg_id,
                thread.as_deref(),
                false,
            )
            .await
            .map(|_| ())
    };
    match r {
        Ok(()) => {}
        Err(e) if unclear(&e) => return unsure(&ctx, MAYBE_SENT),
        Err(e) => return ctx.write_failed(e, Some("Couldn't send the message now. Try again.")),
    }
    super::used::message(&ctx, &item.text);
    let open = ctx.model.lock().unwrap().open.selected.as_deref() == Some(channel.as_str());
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
    let Some(thread) = thread else {
        return ctx.toast(THREAD_UNKNOWN, None);
    };
    if let Err(why) = validate_custom(post_at, now_secs(), Purpose::Schedule) {
        return ctx.toast(why, None);
    }
    let mut want = old;
    (want.channel, want.post_at) = (channel, post_at);
    replace(ctx, &id, want, thread, false).await;
}

async fn edit<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String, doc: crate::Doc) {
    let Some((old, thread)) = find(&ctx, &id) else {
        return;
    };
    if doc.is_empty() {
        return;
    }
    let (text, blocks) = {
        let mut m = ctx.model.lock().unwrap();
        m.scheduled.edit_reached(&id, EditOutcome::Saving);
        m.views.touch();
        let text = doc.with_slack_names(&m.emoji).to_mrkdwn();
        (text, doc.to_blocks(&m.emoji))
    };
    // Refused as an attempt that failed, so the editor keeps the text and stops saving.
    let Some(thread) = thread else {
        {
            let mut m = ctx.model.lock().unwrap();
            m.scheduled.edit_reached(&id, EditOutcome::Failed);
            m.views.touch();
        }
        return ctx.toast(THREAD_UNKNOWN, None);
    };
    // At the same time, in the same thread.
    let mut want = old;
    (want.text, want.blocks) = (text, blocks);
    replace(ctx, &id, want, thread, true).await;
}

/// Schedules `want` in place of message `id`: the new one first, the old one deleted only once
/// it exists. `edit` picks the words and tells the editor how it went.
async fn replace<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    id: &str,
    want: ScheduledMessage,
    thread: Option<String>,
    edit: bool,
) {
    let (channel, thread) = (want.channel.as_str(), thread.as_deref());
    if ctx.refused_send(channel) {
        if edit {
            let mut m = ctx.model.lock().unwrap();
            m.scheduled.edit_reached(id, EditOutcome::Failed);
            m.views.touch();
            drop(m);
            ctx.publish();
        }
        return;
    }
    let (src, at) = (&ctx.source, want.post_at);
    let r = if want.blocks.is_empty() {
        src.chat_schedule_message(channel, at, &want.text, thread)
            .await
    } else {
        src.schedule_blocks(channel, at, &want.blocks, thread).await
    };
    let mut new = match r {
        Ok(new) => new,
        Err(e) => {
            if edit {
                let mut m = ctx.model.lock().unwrap();
                m.scheduled.edit_reached(id, EditOutcome::Failed);
                m.views.touch();
            }
            if unclear(&e) {
                return unsure(&ctx, MAYBE_CHANGED);
            }
            let why = match edit {
                true => refusal_or(&e, "Couldn't edit the scheduled message. Try again."),
                false => refusal(&e),
            };
            return ctx.write_failed(e, Some(&why));
        }
    };
    // Slack may answer blocks without its text: the list shows the mrkdwn until reloaded.
    if new.text.is_empty() {
        new.text = want.text.clone();
    }
    if new.blocks.is_empty() {
        new.blocks = want.blocks.clone();
    }
    let (done, kept) = if edit {
        let kept =
            "Saved, but the earlier version is still scheduled. Delete it to avoid sending both.";
        ("Scheduled message updated".to_string(), kept)
    } else {
        let when = sentence(when_label(now_secs(), new.post_at, ctx.tz(), ctx.clock()));
        let kept = "Rescheduled, but the earlier scheduled message is still there.";
        (format!("Message rescheduled for {when}"), kept)
    };
    // One without an id is only in the list loaded below.
    let named = !new.id.is_empty();
    if named {
        remember(&ctx, channel, &new.id, thread);
    }
    {
        let mut m = ctx.model.lock().unwrap();
        if named {
            m.scheduled.scheduled_here(&new.id, now_secs());
            m.scheduled.add(new);
        }
        if edit {
            m.scheduled.edit_reached(id, EditOutcome::Replaced);
        }
        m.views.touch();
    }
    match ctx.source.chat_delete_scheduled(channel, id).await {
        Ok(()) => {
            {
                let mut m = ctx.model.lock().unwrap();
                m.scheduled.remove(id);
                m.views.touch();
            }
            forget(&ctx, id);
            ctx.toast(done, None);
        }
        Err(e) => ctx.write_failed(e, Some(kept)),
    }
    begin(&ctx, true);
}
