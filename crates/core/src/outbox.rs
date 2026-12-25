//! Messages sent that Slack has not confirmed, kept in the cache's `outbox` table (kept over a
//! version change, like drafts): what is typed next, a quit or a restart never loses one. One
//! left at start shows as a failed row.

use crate::compose::{Outgoing, edit_doc_of, edit_text};
use crate::drafts::{self, composer_key};
use crate::model::{Local, Model, RichSend};
use crate::richtext::Doc;
use crate::sync::Ctx;
use crate::uploads::merge_restore_doc;
use slack_store::{OutboxRecord, Store};

/// Stores local message `id`, sent from the composer whose draft has generation `draft`; the
/// outbox holds the text then, so that draft goes. When a write fails the draft stays, until
/// the post succeeds.
pub(crate) fn keep<S>(ctx: &Ctx<S>, id: u64, draft: Option<u64>) {
    let rec = ctx
        .model
        .lock()
        .unwrap()
        .local_mut(id)
        .and_then(|l| record(l));
    let Some(rec) = rec else { return };
    let Ok(row) = ctx.store.lock().unwrap().put_outbox(&rec) else {
        return;
    };
    let key = composer_key(&rec.channel, rec.thread_ts.as_deref());
    let gone = draft.is_some_and(|draft| drafts::sent(ctx, &key, draft).is_ok());
    if let Some(l) = ctx.model.lock().unwrap().local_mut(id) {
        l.stored = Some(row);
        if gone {
            l.draft = None;
        }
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
        rich,
    })
}

/// The messages an earlier run left, as failed rows of `m`, whose conversations and drafts are
/// loaded. One whose conversation is not known has no row to show in: its text joins the
/// drafts, which list it.
pub(crate) fn load(store: &Store, m: &mut Model) {
    for (row, o) in store.outbox().unwrap_or_default() {
        // One that cannot be read is sent as its text.
        let rich: Option<RichSend> = o.rich.and_then(|r| serde_json::from_str(&r).ok());
        let out = match &rich {
            Some(r) => Outgoing::Doc(edit_doc_of(&r.blocks, &o.text)),
            None => Outgoing::Text(edit_text(&o.text)),
        };
        let known = m.convs.is_empty() || m.convs.iter().any(|c| c.id == o.channel);
        if !known && !o.text.is_empty() {
            let key = composer_key(&o.channel, o.thread_ts.as_deref());
            let draft = m
                .drafts
                .get(&key)
                .map_or_else(Doc::default, |d| Doc::from_draft(d));
            let text = merge_restore_doc(&draft, &Doc::from_draft(&out.typed())).to_draft();
            let at = crate::view::ts_num(&o.ts).0 * 1000;
            if store.save_draft(&key, &text, at).is_ok() {
                let _ = store.delete_outbox(row);
                m.load_drafts(store.drafts_timed().unwrap_or_default());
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

    /// Slack listed `msgs` of `channel`: a failed row among them was sent after all.
    pub(crate) fn fetched(&mut self, channel: &str, msgs: &[slack_api::Message]) {
        self.follows.seen(channel, msgs);
        while let Some(at) = self.local.iter().position(|l| {
            let id = l.rich.as_ref().map(|r| r.client_msg_id.as_str());
            l.failed
                && l.rec.channel == channel
                && id.is_some()
                && msgs.iter().any(|m| m.client_msg_id.as_deref() == id)
        }) {
            self.take_local(at);
        }
    }
}
