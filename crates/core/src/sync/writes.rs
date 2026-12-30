//! Commands that write: post, edit, delete, reactions and read marks.

use super::VIEWED_DELAY;
use super::ctx::api_message;
use super::recording::{Look, look_for, since, unclear};
use super::serve::Ctx;
use super::thread_cards::reply_sent;
use super::users::records;
use crate::compose::{Outgoing, rich_values};
use crate::custom_emoji::CustomEmoji;
use crate::drafts::{self, composer_key};
use crate::emoji_names::send_name;
use crate::model::{Model, Removed};
use crate::outbox;
use crate::pending_edits::Content;
use crate::source::SlackSource;
use crate::take_back::Answer;
use crate::view::ts_num;
use slack_store::ReactionRecord;
use std::sync::Arc;

/// Now as a Slack ts, on Slack's clock: the time label of a message being sent.
pub(crate) fn now_ts<S: SlackSource>(ctx: &Ctx<S>) -> String {
    let now = chrono::Utc::now() + chrono::TimeDelta::seconds(ctx.source.clock_offset());
    format!("{}.{:06}", now.timestamp(), now.timestamp_subsec_micros())
}

/// Why a message was not sent, for its row.
fn send_refused(e: &slack_api::Error) -> String {
    match e {
        slack_api::Error::Slack { code } => crate::refusal::of(code, "send this message", &[]),
        slack_api::Error::InvalidAuth => {
            "Your session has ended. Sign in again, then press Retry.".into()
        }
        slack_api::Error::Http(_)
        | slack_api::Error::Proxy(_)
        | slack_api::Error::RateLimited { .. } => {
            format!(
                "{} This message is not sent again by itself.",
                api_message(e)
            )
        }
        e => api_message(e),
    }
}

const UNCONFIRMED: &str = "Slack did not confirm this message: it may have been sent. Press \
                           Retry to check, and to send it if it is not there.";
const CHECK: &str = "This message may have been sent. Look in the conversation before you press \
                     Retry again.";

/// Whether Slack answered that the conversation is archived.
pub(super) fn is_archived(e: &slack_api::Error) -> bool {
    matches!(e, slack_api::Error::Slack { code } if code == "is_archived")
}

/// Posts local message `id`: its text, or a document's blocks with its `client_msg_id`
/// (D1). Sent, it becomes the posted message in the model and the store, and its composer's
/// draft goes unless edited since its Send ([`Drafts::generation`]); failed, it stays as a
/// failed row (signed out on invalid auth). Refused as archived, it goes back to its composer
/// instead, as a send refused before it went out. One that may be there already is looked for
/// first, and stays failed when that cannot be told.
pub(super) async fn post<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: u64) {
    let Some((channel, thread_ts, text, broadcast, draft, rich, lost)) = ({
        let mut m = ctx.model.lock().unwrap();
        m.local_mut(id).map(|l| {
            (
                l.rec.channel.clone(),
                l.rec.thread_ts.clone(),
                l.rec.text.clone(),
                l.broadcast,
                l.draft,
                l.rich
                    .as_ref()
                    .map(|r| (r.blocks.clone(), r.gifs.clone(), r.client_msg_id.clone())),
                l.lost.then(|| since(ts_num(&l.rec.ts).0)),
            )
        })
    }) else {
        return;
    };
    let thread = thread_ts.as_deref();
    let mut there = None;
    if let Some(since) = lost {
        let ours = |msg: &slack_api::Message| ctx.model.lock().unwrap().is_sent_as(id, msg);
        match look_for(&ctx, &channel, thread, ours, &since).await {
            Look::Found(msg) => there = Some(*msg),
            Look::Nothing if ctx.model.lock().unwrap().local_mut(id).is_some() => {}
            // A page fetched meanwhile had it.
            Look::Nothing => return ctx.publish(),
            // Asking again gives the same: the next Retry posts.
            Look::TooFar => return unsure(&ctx, id, false),
            Look::ThreadOnly | Look::Unknown => return unsure(&ctx, id, true),
        }
    }
    let r = match &rich {
        _ if there.is_some() => Ok(there.unwrap_or_default()),
        Some((blocks, gifs, client_msg_id)) => if gifs.is_empty() {
            ctx.source
                .post_blocks(&channel, blocks, client_msg_id, thread, broadcast)
                .await
        } else {
            ctx.source
                .post_gifs(&channel, blocks, gifs, client_msg_id, thread, broadcast)
                .await
        }
        .map(|p| slack_api::Message {
            ts: p.ts,
            ..p.message
        }),
        None => {
            ctx.source
                .post_message(&channel, &text, thread, broadcast)
                .await
        }
    };
    let msg = match r {
        Ok(msg) => msg,
        Err(e) => {
            let archived = is_archived(&e);
            let mut m = ctx.model.lock().unwrap();
            m.take_back.failed(id);
            // Its echo arrived by text: Slack has it after all. A fallback echo, or one that
            // belongs to another send already posted, may not be this one, so the send fails
            // visibly and that message stays (D29).
            let posted = |ts: &str| m.recent_posts.iter().any(|(c, t)| *c == channel && t == ts);
            let own_echo = m
                .local
                .iter()
                .find(|l| l.id == id)
                .is_some_and(|l| l.echo_by_text && !l.echo.as_deref().is_some_and(posted));
            if own_echo {
                m.drop_local(id);
            } else if archived {
                drop(m);
                outbox::hand_back(&ctx, id);
                return ctx.answered_archived(&channel);
            } else if let Some(l) = m.local_mut(id) {
                l.failed = true;
                l.lost = unclear(&e);
                l.echo = None;
                let why = match l.lost {
                    true => UNCONFIRMED.into(),
                    false => send_refused(&e),
                };
                m.send_errors.insert(id, why);
                ctx.announce_send_failure();
            }
            drop(m);
            return ctx.write_failed(e, None);
        }
    };
    let key = composer_key(&channel, thread_ts.as_deref());
    let gifs = rich.as_ref().is_some_and(|(_, gifs, _)| !gifs.is_empty());
    let root = thread_ts.clone();
    if msg.ts.is_empty() {
        return unnamed(&ctx, id, &key, gifs, draft).await;
    }
    let Some(mut rec) = records(&channel, vec![msg]).pop() else {
        return;
    };
    if rec.thread_ts.is_none() {
        rec.thread_ts = thread_ts;
    }
    if rec.user.is_none() {
        rec.user = ctx.model.lock().unwrap().self_id.clone();
    }
    if let Some((blocks, ..)) = rich.filter(|_| rec.rich_text.is_empty()) {
        rec.rich_text = rich_values(&blocks);
    }
    // Still kept when the outbox could not take them.
    if gifs {
        crate::unsent::keep_gifs(&ctx, &key);
    }
    let ts = rec.ts.clone();
    let (parent, asked) = {
        let mut m = ctx.model.lock().unwrap();
        let asked = m.take_back.posted(id, &rec.ts);
        (m.posted(id, rec.clone()), asked)
    };
    let stored = ctx.store.lock().unwrap().put_messages(
        &channel,
        &[rec].into_iter().chain(parent).collect::<Vec<_>>(),
    );
    // The store guard above is gone: `sent` takes the drafts lock first. It runs when the row
    // did not fit too: the text is on Slack, so it is no draft any more.
    let gone = draft.map_or(Ok(()), |draft| drafts::sent(&ctx, &key, draft));
    match stored.and(gone) {
        // Never shown as sent: it goes at once.
        Ok(()) if asked.is_some() => {}
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e.into()),
    }
    match asked {
        Some(sent) => super::take_back::take(&ctx, sent),
        None => reply_sent(&ctx, &channel, root.as_deref(), &ts),
    }
}

/// Local message `id` may be on Slack: it fails again, not posted. `look`: the next Retry looks
/// for it again.
fn unsure<S: SlackSource + 'static>(ctx: &Ctx<S>, id: u64, look: bool) {
    {
        let mut m = ctx.model.lock().unwrap();
        let Some(l) = m.local_mut(id) else { return };
        (l.failed, l.lost) = (true, look);
        let why = if look { UNCONFIRMED } else { CHECK };
        m.send_errors.insert(id, why.into());
    }
    ctx.announce_send_failure();
    ctx.publish();
}

/// Slack took local message `id` without saying as which message. It is sent, so it is not
/// offered again; its row stays until the echo or a page from Slack shows the message.
async fn unnamed<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    id: u64,
    key: &str,
    gifs: bool,
    draft: Option<u64>,
) {
    if gifs {
        crate::unsent::keep_gifs(ctx, key);
    }
    let sent = {
        let mut m = ctx.model.lock().unwrap();
        // Without its ts there is nothing to delete.
        m.take_back.failed(id);
        let Some(l) = m.local_mut(id) else { return };
        l.unnamed = true;
        let (stored, echoed) = (l.stored.take(), l.echo.is_some());
        let sent = (l.rec.channel.clone(), l.rec.thread_ts.clone(), echoed);
        m.outbox_gone.extend(stored);
        if echoed {
            m.drop_local(id);
        }
        sent
    };
    if let Some(Err(e)) = draft.map(|draft| drafts::sent(ctx, key, draft)) {
        ctx.fail(e.into());
    }
    ctx.publish();
    match sent {
        (_, _, true) => {}
        (channel, Some(root), _) => {
            // Failed, the row waits for the echo.
            let _ = super::history::fetch_thread(ctx, &channel, &root).await;
            ctx.publish();
        }
        (channel, None, _) => {
            super::history::fetch_history(ctx, channel).await;
        }
    }
}

/// Shows the new text at once; stores it once Slack confirms, puts the last confirmed text
/// back if not ([`crate::pending_edits`]) and keeps what was typed ([`crate::failed_edits`]).
/// A document goes as `rich_text` blocks (D1), its mrkdwn shown meanwhile.
pub(super) fn edit<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    out: Outgoing,
) {
    let emoji = ctx.model.lock().unwrap().emoji.clone();
    let Some(text) = out.wire_text(&emoji) else {
        return;
    };
    let blocks = out.doc().map(|d| d.to_blocks(&emoji));
    let rich = blocks.as_deref().map(rich_values).unwrap_or_default();
    let typed = out.doc().cloned();
    let typed = typed.unwrap_or_else(|| crate::Doc::from_mrkdwn(&text));
    let mut before = None;
    let id = {
        let mut m = ctx.model.lock().unwrap();
        m.update(&channel, &ts, |m| {
            before = Some(Content::of(m));
            m.text = text.clone();
            m.edited = true;
            m.rich_text = rich.clone();
        });
        let id = m.failed_edits.sending(&channel, &ts);
        if let Some(before) = before.take() {
            let new = Content::new(text.clone(), true, rich);
            m.pending_edits.sending(&channel, &ts, id, before, new);
            Some(id)
        } else {
            None
        }
    };
    let Some(id) = id else {
        return;
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = match &blocks {
            Some(blocks) => ctx.source.update_blocks(&channel, &ts, blocks).await,
            None => ctx.source.update_message(&channel, &ts, &text).await,
        };
        let mut m = ctx.model.lock().unwrap();
        let answer = m.pending_edits.answered(&channel, &ts, id, r.is_ok());
        let rec = answer.and_then(|a| {
            m.update(&channel, &ts, |row| a.apply(row));
            m.find(&channel, &ts).cloned().map(|row| a.cached(row))
        });
        if r.is_err() {
            m.failed_edits.failed(&channel, &ts, id, typed);
        }
        drop(m);
        // The toast goes out with the reverted row, not after it.
        if let Err(e) = r {
            ctx.write_failed(e, Some("Couldn't save the edit. Try again."));
        }
        ctx.store_message(rec);
    });
}

/// Hides the message at once; deletes it from the store once Slack confirms (D33), puts it
/// back if not. With no copy loaded (a full Threads card pushed it out while you confirmed)
/// only Slack is asked, and its event does the rest.
pub(super) fn delete<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    let hidden = {
        let mut m = ctx.model.lock().unwrap();
        let loaded = m.find(&channel, &ts).is_some();
        loaded.then(|| hide(&mut m, &channel, &ts)).flatten()
    };
    if hidden.is_some() {
        // Now, as the row goes now: a refused delete puts the message back, not the clip.
        crate::media::lose_clip_message(ctx, &channel, &ts);
        ctx.publish();
    }
    let ctx = ctx.clone();
    tokio::spawn(async move { send_delete(&ctx, &channel, &ts, hidden).await });
}

/// What [`Model::remove`] took of a message being deleted; `None` when it was not loaded.
type Hidden = Option<Removed>;

pub(super) fn hide(m: &mut Model, channel: &str, ts: &str) -> Hidden {
    m.pending_edits.deleting(channel, ts);
    m.views.threads.deleting(channel);
    m.remove(channel, ts)
}

/// The delete of a message that [`hide`] took, published either way.
pub(super) async fn send_delete<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    ts: &str,
    mut hidden: Hidden,
) -> Answer {
    let r = ctx.source.delete_message(channel, ts).await;
    let mut m = ctx.model.lock().unwrap();
    let stored = hidden
        .as_mut()
        .and_then(|h| m.pending_edits.delete_answered(&mut h.rec, r.is_err()));
    match r {
        Ok(()) => {
            drop(m);
            // The store guard ends here: `publish` locks the model.
            let deleted = ctx.store.lock().unwrap().delete_message(channel, ts);
            match deleted {
                Ok(()) => ctx.publish(),
                Err(e) => ctx.fail(e.into()),
            }
            Answer::Deleted
        }
        Err(e) => {
            if let Some(hidden) = hidden {
                m.restore(hidden);
            }
            drop(m);
            let answer = match unclear(&e) {
                true => Answer::Lost,
                false => Answer::Refused,
            };
            ctx.write_failed(e, Some("Couldn't delete the message. Try again."));
            ctx.store_message(stored);
            answer
        }
    }
}

/// The name of the reaction that is emoji `name`, one with `user` first: an event or a stored
/// row may carry an alias. None yet: the name to send.
pub(crate) fn spelled(
    reactions: &[ReactionRecord],
    name: &str,
    user: &str,
    custom: &CustomEmoji,
) -> String {
    let name = send_name(name, custom);
    let same = || {
        reactions
            .iter()
            .filter(|r| send_name(&r.name, custom) == name)
    };
    let found = same()
        .find(|r| r.users.iter().any(|u| u == user))
        .or_else(|| same().next());
    found.map_or(name, |r| r.name.clone())
}

/// Adds (`add`) or removes `me` from reaction `name`; a reaction nobody has left goes away.
pub(crate) fn toggle(reactions: &mut Vec<ReactionRecord>, name: &str, me: &str, add: bool) {
    let at = reactions.iter().position(|r| r.name == name);
    match (at, add) {
        (Some(i), true) => {
            let r = &mut reactions[i];
            if !r.users.iter().any(|u| u == me) {
                r.users.push(me.to_string());
                r.count += 1;
            }
        }
        (None, true) => reactions.push(ReactionRecord {
            name: name.to_string(),
            count: 1,
            users: vec![me.to_string()],
        }),
        (Some(i), false) => {
            let r = &mut reactions[i];
            if let Some(u) = r.users.iter().position(|u| u == me) {
                r.users.remove(u);
                r.count = r.count.saturating_sub(1);
            } else if r.count as usize > r.users.len() {
                // `users` may list fewer than `count`: someone unlisted took theirs back.
                r.count -= 1;
            }
            if r.count == 0 {
                reactions.remove(i);
            }
        }
        (None, false) => {}
    }
}

/// Marks `channel` read at `ts` after [`VIEWED_DELAY`], unless another mark replaced this one
/// or the conversation closed meanwhile; then only what is owed goes out
/// ([`Model::pay_mark`](crate::model::Model::pay_mark)). `choice`: `choices_gen` as the wait
/// began.
pub(super) async fn mark_after_delay<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    channel: String,
    ts: String,
    choice: u64,
) {
    tokio::time::sleep(VIEWED_DELAY).await;
    let start = {
        let mut m = ctx.model.lock().unwrap();
        let key = (channel.clone(), ts.clone());
        let waits = m.open.pending_mark.as_ref() == Some(&key) && m.choices_gen == choice;
        if waits {
            m.open.pending_mark = None;
        }
        if waits
            && m.auto_mark_allowed(&channel)
            && m.in_sight(&channel)
            && m.needs_mark(&channel, &ts)
        {
            m.reads.owed.remove(&channel);
            m.auto_marking(&channel, &ts);
            None
        } else {
            let Some(start) = m.pay_mark(&channel, &ts) else {
                return;
            };
            Some(start)
        }
    };
    match start {
        None => mark(&ctx, channel, ts),
        Some(start) => {
            ctx.publish();
            super::read_marks::send_wishes(&ctx, start);
        }
    }
}

/// Marks `channel` read up to `ts` at once, then sends it.
pub(super) fn mark<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    let start = {
        let mut m = ctx.model.lock().unwrap();
        m.mark(&channel, &ts).is_some() && m.wish(&channel, crate::read_state::Wish::Read)
    };
    ctx.publish();
    super::read_marks::send_wishes(ctx, start);
}
