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

/// An edit not written yet.
struct Pending {
    generation: u64,
    text: String,
    /// Its write failed: tried again on the next debounce tick of any key, and at flush.
    failed: bool,
}

/// Edits not written yet. Each edit gets a generation, so a later edit or a send can tell
/// whether it is still the newest.
#[derive(Default)]
pub(crate) struct Drafts {
    pending: HashMap<String, Pending>,
    /// The generation of each key's newest edit this run; 0 for none.
    latest: HashMap<String, u64>,
    next: u64,
}

impl Drafts {
    /// The generation of `key`'s newest edit, for [`sent`].
    pub fn generation(&self, key: &str) -> u64 {
        self.latest.get(key).copied().unwrap_or(0)
    }

    /// Writes the pending edits `due` picks. Each leaves `pending` only once written; a failed
    /// one stays, marked failed. `None` when none was due, else the first error.
    fn write_due<S>(
        &mut self,
        ctx: &Ctx<S>,
        due: impl Fn(&str, &Pending) -> bool,
    ) -> Option<slack_store::Result<()>> {
        let keys: Vec<String> = self
            .pending
            .iter()
            .filter(|(k, p)| due(k, p))
            .map(|(k, _)| k.clone())
            .collect();
        if keys.is_empty() {
            return None;
        }
        let mut first = Ok(());
        for key in keys {
            let p = self.pending.get_mut(&key).expect("listed");
            match write(ctx, &key, &p.text) {
                Ok(()) => {
                    self.pending.remove(&key);
                }
                Err(e) => {
                    p.failed = true;
                    if first.is_ok() {
                        first = Err(e);
                    }
                }
            }
        }
        Some(first)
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

/// Shows the edit and writes it once `key` has had no edit for [`DEBOUNCE`]. Publishes at
/// once only when the key gains or loses its draft (the sidebar's pencil).
pub(crate) fn save<S: Send + Sync + 'static>(ctx: &Arc<Ctx<S>>, key: String, text: String) {
    let generation = {
        let mut d = ctx.drafts.lock().unwrap();
        d.next += 1;
        let generation = d.next;
        d.latest.insert(key.clone(), generation);
        d.pending.insert(
            key.clone(),
            Pending {
                generation,
                text: text.clone(),
                failed: false,
            },
        );
        generation
    };
    if ctx.model.lock().unwrap().set_draft(&key, &text) {
        ctx.publish();
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(DEBOUNCE).await;
        let written = ctx.drafts.lock().unwrap().write_due(&ctx, |k, p| {
            (k == key && p.generation == generation) || p.failed
        });
        match written {
            Some(Ok(())) => ctx.publish(),
            Some(Err(e)) => ctx.fail(e.into()),
            None => {}
        }
    });
}

/// Writes every pending draft now (quit), each tried even when another fails.
pub(crate) fn flush<S>(ctx: &Ctx<S>) {
    let r = ctx.drafts.lock().unwrap().write_due(ctx, |_, _| true);
    match r {
        Some(Err(e)) => ctx.fail(e.into()),
        _ => ctx.publish(),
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
    m.recents.truncate(slack_store::MAX_RECENTS);
}
