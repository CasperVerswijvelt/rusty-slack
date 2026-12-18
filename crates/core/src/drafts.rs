//! Composer drafts, saved into the cache's `drafts` table 400 ms after the last edit
//! (docs/decisions.md: the one table a schema bump keeps), and recently opened conversations.

use crate::sync::Ctx;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// How long a draft waits after its last edit before it is written.
const DEBOUNCE: Duration = Duration::from_millis(400);

/// The key of a composer's text and draft: the channel id, or `<channel>:<root ts>` for a
/// thread's reply composer. No channel id holds a colon.
pub fn composer_key(channel: &str, root_ts: Option<&str>) -> String {
    match root_ts {
        Some(ts) => format!("{channel}:{ts}"),
        None => channel.to_string(),
    }
}

/// Edits not written yet. Each edit gets a generation, so a later edit or a send can tell
/// whether it is still the newest.
#[derive(Default)]
pub(crate) struct Drafts {
    /// By key: (generation, text).
    pending: HashMap<String, (u64, String)>,
    /// The generation of each key's newest edit this run; 0 for none.
    latest: HashMap<String, u64>,
    next: u64,
}

impl Drafts {
    /// The generation of `key`'s newest edit, for [`sent`].
    pub fn generation(&self, key: &str) -> u64 {
        self.latest.get(key).copied().unwrap_or(0)
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Writes `text` (blank deletes) for `key`. The caller holds the drafts lock, so writes of one
/// key land in edit order.
fn write<S>(ctx: &Ctx<S>, key: &str, text: &str) -> slack_store::Result<()> {
    let store = ctx.store.lock().unwrap();
    if text.trim().is_empty() {
        store.delete_draft(key)
    } else {
        store.save_draft(key, text, now_ms())
    }
}

/// Shows the edit at once and writes it once `key` has had no edit for [`DEBOUNCE`].
pub(crate) fn save<S: Send + Sync + 'static>(ctx: &Arc<Ctx<S>>, key: String, text: String) {
    let generation = {
        let mut d = ctx.drafts.lock().unwrap();
        d.next += 1;
        let g = d.next;
        d.latest.insert(key.clone(), g);
        d.pending.insert(key.clone(), (g, text.clone()));
        g
    };
    ctx.model.lock().unwrap().set_draft(&key, &text);
    let ctx = ctx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(DEBOUNCE).await;
        let written = {
            let mut d = ctx.drafts.lock().unwrap();
            match d.pending.get(&key) {
                Some((g, _)) if *g == generation => {
                    let (_, text) = d.pending.remove(&key).expect("checked");
                    Some(write(&ctx, &key, &text))
                }
                _ => None,
            }
        };
        match written {
            Some(Ok(())) => ctx.publish(),
            Some(Err(e)) => ctx.fail(e.into()),
            None => {}
        }
    });
}

/// Writes every pending draft now (quit).
pub(crate) fn flush<S>(ctx: &Ctx<S>) {
    let r = {
        let mut d = ctx.drafts.lock().unwrap();
        std::mem::take(&mut d.pending)
            .iter()
            .try_for_each(|(key, (_, text))| write(ctx, key, text))
    };
    match r {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e.into()),
    }
}

/// A message from composer `key` was posted: its draft goes, unless the composer was edited
/// after the send (`generation` is [`Drafts::generation`] at send time).
pub(crate) fn sent<S>(ctx: &Ctx<S>, key: &str, generation: u64) -> slack_store::Result<()> {
    let mut d = ctx.drafts.lock().unwrap();
    if d.generation(key) != generation {
        return Ok(());
    }
    d.pending.remove(key);
    ctx.store.lock().unwrap().delete_draft(key)?;
    ctx.model.lock().unwrap().set_draft(key, "");
    Ok(())
}

/// Records that conversation `id` was opened. Recents are cache: a failed write is dropped.
pub(crate) fn opened<S>(ctx: &Ctx<S>, id: &str) {
    let _ = ctx.store.lock().unwrap().touch_recent(id, now_ms());
    let mut m = ctx.model.lock().unwrap();
    m.recents.retain(|r| r != id);
    m.recents.insert(0, id.to_string());
}
