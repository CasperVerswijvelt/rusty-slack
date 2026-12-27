//! Message edits not saved, kept in the cache's `edits` table (kept over a version change, like
//! drafts). They go the way of a draft ([`crate::drafts`]) under a key of their own, so with the
//! same pause and the same write at quit. Private: never log the texts.

use crate::custom_emoji::CustomEmoji;
use crate::drafts;
use crate::richtext::Doc;
use crate::sync::{Command, Ctx};
use serde::{Deserialize, Serialize};
use slack_api::RichTextBlock;
use slack_store::Store;
use std::sync::Arc;

/// Before `<channel>:<ts>`. No [`crate::composer_key`] starts with it.
const PREFIX: &str = "edit:";

/// An edit of message `ts` that was open when the app quit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptEdit {
    pub channel: String,
    pub ts: String,
    /// It was open in the thread pane.
    pub in_thread: bool,
    pub doc: Doc,
}

/// Blocks and not a draft's text, which loses underlines and the elements not edited here.
#[derive(Serialize, Deserialize)]
struct Saved {
    in_thread: bool,
    blocks: Vec<RichTextBlock>,
}

pub(crate) fn key(channel: &str, ts: &str) -> String {
    format!("{PREFIX}{channel}:{ts}")
}

/// Message `ts` is gone, deleted elsewhere: an edit of it is not written, nor again by a repair.
pub(crate) fn forget<S: Send + Sync + 'static>(ctx: &Arc<Ctx<S>>, channel: &str, ts: &str) {
    {
        let mut m = ctx.model.lock().unwrap();
        if m.kept_edits
            .iter()
            .any(|e| e.channel == channel && e.ts == ts)
        {
            Arc::make_mut(&mut m.kept_edits).retain(|e| e.channel != channel || e.ts != ts);
        }
    }
    let key = key(channel, ts);
    if ctx.drafts.lock().unwrap().generation(&key) != 0 {
        ctx.unsaved().edited(&key, "");
        drafts::save(ctx, key, String::new());
    }
}

/// [`Command::KeepEdit`] as the draft it is saved as: a blank one deletes it.
pub(crate) fn as_draft(channel: &str, ts: &str, in_thread: bool, doc: Option<&Doc>) -> Command {
    let text = doc.and_then(|doc| value(in_thread, doc));
    Command::SaveDraft {
        key: key(channel, ts),
        text: text.unwrap_or_default(),
    }
}

fn value(in_thread: bool, doc: &Doc) -> Option<String> {
    let blocks = doc.to_blocks_verbatim(&CustomEmoji::default());
    serde_json::to_string(&Saved { in_thread, blocks }).ok()
}

/// The draft key and text of `e`.
pub(crate) fn as_row(e: &KeptEdit) -> Option<(String, String)> {
    Some((key(&e.channel, &e.ts), value(e.in_thread, &e.doc)?))
}

/// The channel and message of draft key `key`, when it is an edit's.
pub(crate) fn message_of(key: &str) -> Option<(&str, &str)> {
    key.strip_prefix(PREFIX)?.split_once(':')
}

/// What an earlier run left, the last one typed in first.
pub(crate) fn load(store: &Store) -> Arc<Vec<KeptEdit>> {
    let rows = store.loaded(store.edits()).into_iter();
    let edits = rows.filter_map(|(channel, ts, value)| {
        let saved: Saved = serde_json::from_str(&value).ok()?;
        Some(KeptEdit {
            channel,
            ts,
            in_thread: saved.in_thread,
            doc: Doc::from_blocks(&saved.blocks),
        })
    });
    Arc::new(edits.collect())
}
