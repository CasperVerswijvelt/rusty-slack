//! Messages sent that Slack has not confirmed, kept in the cache's `outbox` table (kept over a
//! version change, like drafts): what is typed next, a quit or a restart never loses one. One
//! left at start shows as a failed row.

use crate::compose::{Outgoing, edit_doc_of, edit_text};
use crate::drafts::{self, composer_key};
use crate::model::{Local, Model, RichSend, unlinked};
use crate::source::SlackSource;
use crate::sync::{Ctx, now_ts};
use crate::unsent;
use crate::uploads::NEW_MESSAGE_KEY;
use crate::view::ts_num;
use slack_store::{OutboxRecord, Store};
use std::collections::HashSet;

/// What held a message's text before the outbox does.
#[derive(Clone, Copy)]
pub(crate) enum Held {
    /// The draft of this generation, or nothing.
    Draft(Option<u64>),
    /// The kept New message ([`crate::unsent`]).
    NewMessage,
    /// The composer's kept GIFs, beside the draft of this generation.
    Gifs(u64),
}

impl From<Option<u64>> for Held {
    fn from(draft: Option<u64>) -> Held {
        Held::Draft(draft)
    }
}

impl Held {
    pub(crate) fn draft(self) -> Option<u64> {
        match self {
            Held::Draft(draft) => draft,
            Held::NewMessage => None,
            Held::Gifs(draft) => Some(draft),
        }
    }

    /// What of `unsent` goes with it, for composer `key`.
    fn kept(self, key: &str) -> Option<String> {
        match self {
            Held::Draft(_) => None,
            Held::NewMessage => Some(unsent::NEW_MESSAGE.into()),
            Held::Gifs(_) => Some(unsent::gifs_name(key)),
        }
    }
}

/// Stores local message `id`; the outbox holds the text then, so what `held` it goes. When a
/// write fails that stays, until the post succeeds or [`keep_again`] could write.
pub(crate) fn keep<S>(ctx: &Ctx<S>, id: u64, held: Held) {
    let rec = ctx
        .model
        .lock()
        .unwrap()
        .local_mut(id)
        .and_then(|l| record(l));
    let Some(rec) = rec else { return };
    let key = composer_key(&rec.channel, rec.thread_ts.as_deref());
    let kept: Vec<String> = held.kept(&key).into_iter().collect();
    let row = put(ctx, &rec, &kept);
    // The kept New message is dropped by whoever sent it: the next try would take a newer one.
    let again = match held {
        Held::NewMessage => Held::Draft(None),
        held => held,
    };
    if let Some(l) = ctx.model.lock().unwrap().local_mut(id) {
        l.unkept = row.is_none().then_some(again);
    }
    let Some(row) = row else { return };
    let draft = held.draft();
    let gone = draft.is_some_and(|draft| drafts::sent(ctx, &key, draft).is_ok());
    if let Some(l) = ctx.model.lock().unwrap().local_mut(id) {
        l.stored = Some(row);
        if gone {
            l.draft = None;
        }
    }
}

/// `None` when the file did not take it.
fn put<S>(ctx: &Ctx<S>, rec: &OutboxRecord, kept: &[String]) -> Option<i64> {
    let row = {
        let store = ctx.store.lock().unwrap();
        unsent::moving(&store, kept, || store.put_outbox(rec))
    };
    row.inspect_err(|e| ctx.disk.failed(e)).ok()
}

/// Whether a message is in memory only.
pub(crate) fn unkept<S>(ctx: &Ctx<S>) -> bool {
    let m = ctx.model.lock().unwrap();
    let mut sends = m.uploads.composers.values().filter_map(|c| c.send.as_ref());
    sends.any(|j| j.unkept) || m.local.iter().any(|l| l.unkept.is_some() && !l.unnamed)
}

/// How many of those have text the user typed that its composer's draft does not hold: a draft
/// on disk gives it back at the next start, and one that waits is counted itself.
pub(crate) fn unkept_texts<S>(ctx: &Ctx<S>) -> usize {
    // Each with its composer and the draft generation it went from.
    let unkept: Vec<(String, Option<u64>, String)> = {
        let m = ctx.model.lock().unwrap();
        let typed = |text: &str| !text.trim().is_empty();
        let sends = m.uploads.composers.values().filter_map(|c| c.send.as_ref());
        let sends = sends.filter(|j| j.unkept && typed(&j.out.typed()));
        let sends = sends.map(|j| {
            let key = composer_key(&j.channel, j.thread_ts.as_deref());
            (key, j.draft, j.out.typed())
        });
        let local = m.local.iter().filter(|l| !l.unnamed && typed(&l.rec.text));
        let local = local.filter_map(|l| {
            let key = composer_key(&l.rec.channel, l.rec.thread_ts.as_deref());
            let text = (l.out.as_ref()).map_or_else(|| l.rec.text.clone(), Outgoing::typed);
            Some((key, l.unkept?.draft(), text))
        });
        sends.chain(local).collect()
    };
    // Lock order: drafts before the model.
    let drafts = ctx.drafts.lock().unwrap();
    // A draft gives one message back.
    let mut used = HashSet::new();
    let mut in_draft = |(key, draft, text): &(String, Option<u64>, String)| {
        draft.is_some_and(|d| drafts.generation(key) == d)
            && ctx.unsaved().holds(key, text)
            && used.insert(key.clone())
    };
    unkept.iter().filter(|u| !in_draft(u)).count()
}

/// The cache was rebuilt: the messages in memory that it lost wait for [`keep_again`].
pub(crate) fn rewrite(m: &mut Model, store: &Store) {
    let Ok(rows) = store.outbox() else {
        return;
    };
    let lost = |stored: &mut Option<i64>| {
        let gone = stored.is_some_and(|row| !rows.iter().any(|(id, _)| *id == row));
        gone && stored.take().is_some()
    };
    for l in &mut m.local {
        if lost(&mut l.stored) {
            l.unkept = Some(Held::Draft(None));
        }
    }
    for job in (m.uploads.composers.values_mut()).filter_map(|c| c.send.as_mut()) {
        job.unkept |= lost(&mut job.stored);
    }
}

/// [`rewrite`] for a core without a session, which writes them at once.
pub(crate) fn put_lost(m: &mut Model, store: &Store) {
    rewrite(m, store);
    for l in m.local.iter_mut().filter(|l| l.unkept.is_some()) {
        l.stored = record(l).and_then(|rec| store.put_outbox(&rec).ok());
        l.unkept = l.unkept.filter(|_| l.stored.is_none());
    }
}

/// Tries to store them again.
pub(crate) fn keep_again<S: SlackSource>(ctx: &Ctx<S>) {
    let (local, sends) = {
        let m = ctx.model.lock().unwrap();
        // One without a name is sent.
        let local = m.local.iter().filter(|l| !l.unnamed);
        let local = local.filter_map(|l| Some((l.id, l.unkept?)));
        let sends = m.uploads.composers.iter();
        let sends = sends.filter(|(_, c)| c.send.as_ref().is_some_and(|j| j.unkept));
        let keys: Vec<String> = sends.map(|(key, _)| key.clone()).collect();
        (local.collect::<Vec<_>>(), keys)
    };
    for (id, held) in local {
        keep(ctx, id, held);
    }
    for key in sends {
        keep_files(ctx, &key, false);
    }
}

/// `None` when its document cannot be written.
fn record(l: &Local) -> Option<OutboxRecord> {
    let rich = match &l.rich {
        Some(rich) => Some(serde_json::to_string(rich).ok()?),
        None => None,
    };
    Some(OutboxRecord {
        channel: l.rec.channel.clone(),
        thread_ts: l.rec.thread_ts.clone(),
        user: l.rec.user.clone(),
        ts: l.rec.ts.clone(),
        text: l.rec.text.clone(),
        broadcast: l.broadcast,
        files: false,
        rich,
    })
}

/// [`keep`] for the text of the Send that composer `key` just began with its files; `kept`:
/// the text is the kept New message's. The files go with it out of `unsent`.
pub(crate) fn keep_files<S: SlackSource>(ctx: &Ctx<S>, key: &str, kept: bool) {
    let found = {
        let m = ctx.model.lock().unwrap();
        let composer = m.uploads.composers.get(key);
        let job = composer.and_then(|c| Some((c, c.send.as_ref()?)));
        job.map(|(c, j)| {
            let rec = OutboxRecord {
                channel: j.channel.clone(),
                thread_ts: j.thread_ts.clone(),
                user: None,
                ts: now_ts(ctx),
                text: j.out.typed(),
                broadcast: j.broadcast,
                files: true,
                rich: unsent::files::json(
                    c.files.iter().filter(|f| !j.posting.contains(&f.local_id)),
                ),
            };
            (rec, j.draft)
        })
    };
    let Some((rec, draft)) = found.filter(|(rec, _)| !rec.text.trim().is_empty()) else {
        return;
    };
    let mut from = vec![unsent::files::name(key)];
    if kept {
        from.push(unsent::NEW_MESSAGE.into());
        from.push(unsent::files::name(NEW_MESSAGE_KEY));
    }
    let row = put(ctx, &rec, &from);
    if let Some(job) =
        (ctx.model.lock().unwrap().uploads.composers.get_mut(key)).and_then(|c| c.send.as_mut())
    {
        job.unkept = row.is_none();
    }
    let Some(row) = row else { return };
    let gone = draft.is_some_and(|draft| drafts::sent(ctx, key, draft).is_ok());
    let mut m = ctx.model.lock().unwrap();
    let composer = m.uploads.composers.get_mut(key);
    match composer.and_then(|c| c.send.as_mut()) {
        Some(job) => {
            job.stored = Some(row);
            if gone {
                job.draft = None;
            }
        }
        // It ended meanwhile.
        None => m.outbox_gone.push(row),
    }
}

/// Stores the text of `sent`, whose message is about to be deleted: after a quit it joins the
/// draft at the next start.
pub(crate) fn keep_text<S: SlackSource>(
    ctx: &Ctx<S>,
    sent: &crate::take_back::Sent,
) -> slack_store::Result<i64> {
    let rec = OutboxRecord {
        channel: sent.channel.clone(),
        thread_ts: sent.thread.clone(),
        user: None,
        ts: now_ts(ctx),
        text: sent.out.typed(),
        broadcast: false,
        files: true,
        rich: None,
    };
    ctx.store.lock().unwrap().put_outbox(&rec)
}

/// Composer `key` gets back `out`, a Send with files that did not go; `stored` is its row.
pub(crate) fn give_back<S>(ctx: &Ctx<S>, key: &str, out: Outgoing, stored: Option<i64>) {
    unsent::files::keep(ctx, &[key], stored);
    let gone = in_draft(ctx, key, &out, stored);
    let mut m = ctx.model.lock().unwrap();
    m.uploads.restore(key, out);
    m.outbox_gone.extend(gone);
}

/// The text of composer `key`'s running send joins the draft, and its row goes: for a send
/// that ends without that text.
pub(crate) fn keep_sent_text<S>(ctx: &Ctx<S>, key: &str) {
    let found = {
        let mut m = ctx.model.lock().unwrap();
        let composer = m.uploads.composers.get_mut(key);
        let job = composer.and_then(|c| c.send.as_mut());
        job.and_then(|j| j.stored.take().map(|row| (j.out.clone(), row)))
    };
    if let Some((out, row)) = found {
        let gone = in_draft(ctx, key, &out, Some(row));
        ctx.model.lock().unwrap().outbox_gone.extend(gone);
    }
}

/// [`Model::hand_back`] of local message `id`.
pub(crate) fn hand_back<S>(ctx: &Ctx<S>, id: u64) {
    let found = ctx.model.lock().unwrap().local_mut(id).map(|l| {
        let key = composer_key(&l.rec.channel, l.rec.thread_ts.as_deref());
        (key, l.out.clone(), l.stored)
    });
    let Some((key, out, stored)) = found else {
        return;
    };
    let gone = match out {
        Some(out) => in_draft(ctx, &key, &out, stored),
        None => stored,
    };
    let mut m = ctx.model.lock().unwrap();
    if let Some(l) = m.local_mut(id) {
        l.stored = gone;
    }
    m.hand_back(id);
    drop(m);
    unsent::keep_gifs(ctx, &key);
}

/// The text a box gets back is in memory until the app saves the box, so it joins the stored
/// draft first. The row that may go then: none when that write failed.
pub(crate) fn in_draft<S>(
    ctx: &Ctx<S>,
    key: &str,
    out: &Outgoing,
    stored: Option<i64>,
) -> Option<i64> {
    let text = out.typed();
    stored.filter(|_| text.trim().is_empty() || drafts::restored(ctx, key, &text).is_ok())
}

/// The messages an earlier run left, as failed rows of `m`, whose conversations and drafts are
/// loaded. The text of one that waited for files, or whose conversation is not known, joins the
/// drafts instead; not when a GIF would be lost. The files go back to `unsent`, unless they were
/// being posted.
pub(crate) fn load(store: &Store, m: &mut Model) {
    for (row, o) in store.loaded(store.outbox()) {
        // One that cannot be read is sent as its text.
        let files = o.rich.as_deref().filter(|_| o.files);
        let rich = o.rich.as_deref().filter(|_| !o.files);
        let rich: Option<RichSend> = rich.and_then(|r| serde_json::from_str(r).ok());
        let out = match &rich {
            Some(r) => Outgoing::Doc(edit_doc_of(&r.blocks, &o.text)),
            None => Outgoing::Text(edit_text(&o.text)),
        };
        let known = m.convs.is_empty() || m.convs.iter().any(|c| c.id == o.channel);
        let gifs = rich.as_ref().is_some_and(|r| !r.gifs.is_empty());
        if o.files || (!known && !gifs && !o.text.is_empty()) {
            let key = composer_key(&o.channel, o.thread_ts.as_deref());
            let held = m.drafts.get(&key).map_or("", String::as_str);
            let back = if o.files { o.text.clone() } else { out.typed() };
            let text = drafts::joined(held, &back);
            let at = ts_num(&o.ts).0 * 1000;
            let moved = store.in_one_write(|| {
                store.save_draft(&key, &text, at)?;
                if let Some(files) = files {
                    unsent::files::put_back(store, &key, files)?;
                }
                store.delete_outbox(row)
            });
            if moved.is_ok() {
                m.load_drafts(store.loaded(store.drafts_timed()));
                continue;
            }
            // Never sent without its files: tried again at the next start.
            if o.files {
                continue;
            }
        }
        let id = m.add_local(
            o.channel,
            o.thread_ts,
            o.text,
            o.broadcast,
            o.ts,
            None,
            rich,
        );
        if let Some(l) = m.local_mut(id) {
            l.failed = true;
            l.lost = true;
            l.rec.user = o.user;
            l.stored = Some(row);
            l.out = Some(out);
        }
    }
}

/// Deletes the rows of the messages that are sent, handed back or deleted by now. One that
/// fails is tried again at the next publish. The caller holds the model.
pub(crate) fn clear(m: &mut Model, store: &std::sync::Mutex<Store>) {
    if m.outbox_gone.is_empty() {
        return;
    }
    let store = store.lock().unwrap();
    m.outbox_gone
        .retain(|row| store.delete_outbox(*row).is_err());
}

impl Model {
    /// Local message `at` leaves the list, and its stored copy the outbox.
    pub(crate) fn take_local(&mut self, at: usize) -> Local {
        let l = self.local.remove(at);
        self.outbox_gone.extend(l.stored);
        l
    }

    /// Slack listed `msgs` of `channel`: a failed row, or one being looked for, among them was sent after all,
    /// and one Slack did not name is found.
    pub(crate) fn fetched(&mut self, channel: &str, msgs: &[slack_api::Message]) {
        self.follows.seen(channel, msgs);
        while let Some(at) = self.local.iter().position(|l| {
            let id = l.rich.as_ref().map(|r| r.client_msg_id.as_str());
            (l.failed || l.unnamed || l.lost)
                && l.rec.channel == channel
                && id.is_some()
                && msgs.iter().any(|m| m.client_msg_id.as_deref() == id)
        }) {
            self.take_local(at);
        }
        while let Some((at, ts)) = self.found_by_text(channel, msgs) {
            self.take_local(at);
            self.note_post(channel, &ts);
        }
    }

    /// A row Slack did not name and that has no id either, and the ts of the message it is: the
    /// first own one of `msgs` since the send with its text, unless that is another send's.
    fn found_by_text(&self, channel: &str, msgs: &[slack_api::Message]) -> Option<(usize, String)> {
        self.local.iter().enumerate().find_map(|(at, l)| {
            if !l.unnamed || l.rich.is_some() || l.rec.channel != channel {
                return None;
            }
            let is = |m: &&slack_api::Message| self.has_text_of(l, m);
            let first = msgs.iter().filter(is).min_by_key(|m| ts_num(&m.ts))?;
            Some((at, first.ts.clone()))
        })
    }

    /// Whether `msg` of its conversation is an own message since `l` with its text that no other
    /// send is known to have made.
    fn has_text_of(&self, l: &Local, msg: &slack_api::Message) -> bool {
        self.self_id.is_some()
            && msg.user == self.self_id
            && msg.thread_ts.as_deref().filter(|t| *t != msg.ts) == l.rec.thread_ts.as_deref()
            && ts_num(&msg.ts).0 + slack_api::CLOCK_TOLERANCE >= ts_num(&l.rec.ts).0
            && unlinked(&msg.text) == unlinked(&l.rec.text)
            && !self.is_recent_post(&l.rec.channel, &msg.ts)
    }

    /// Whether `msg` of `channel` is a send that has no answer yet.
    pub(crate) fn still_sending(&self, channel: &str, msg: &slack_api::Message) -> bool {
        let mut waiting = (self.local.iter()).filter(|l| l.echo.is_none() && !l.failed);
        waiting.any(|l| l.rec.channel == channel && self.is_sent_as(l.id, msg))
    }

    /// Whether `msg` of its conversation is local message `id`: by its id, else by its text.
    pub(crate) fn is_sent_as(&self, id: u64, msg: &slack_api::Message) -> bool {
        let local = self.local.iter().find(|l| l.id == id);
        local.is_some_and(|l| match &l.rich {
            Some(rich) => msg.client_msg_id.as_ref() == Some(&rich.client_msg_id),
            None => self.has_text_of(l, msg),
        })
    }
}
