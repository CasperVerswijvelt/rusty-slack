//! Composer drafts, saved into the cache's `drafts` table 400 ms after the last edit
//! (docs/decisions.md: kept over a schema bump), and recently opened conversations.

use crate::emoticons;
use crate::kept_edits;
use crate::model::Model;
use crate::richtext::Doc;
use crate::sync::Ctx;
use crate::uploads::merge_restore_doc;
use crate::{outbox, unsent};
use slack_store::{Store, Trouble};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// How long a draft waits after its last edit before it is written.
pub(crate) const DEBOUNCE: Duration = Duration::from_millis(400);

/// The key of a composer's text and draft: the channel id, or `<channel>:<root ts>` for a
/// thread's reply composer. No channel id holds a colon.
pub fn composer_key(channel: &str, root_ts: Option<&str>) -> String {
    match root_ts {
        Some(ts) => format!("{channel}:{ts}"),
        None => channel.to_string(),
    }
}

/// The channel id and the root ts [`composer_key`] made `key` of.
pub fn split_composer_key(key: &str) -> (&str, Option<&str>) {
    match key.split_once(':') {
        Some((channel, root)) => (channel, Some(root)),
        None => (key, None),
    }
}

/// Whether two composer texts give the same draft: blank text means none.
fn same(a: &str, b: &str) -> bool {
    a == b || (a.trim().is_empty() && b.trim().is_empty())
}

/// The draft of a composer that holds `held` and gets `text` back ([`merge_restore_doc`]).
pub(crate) fn joined(held: &str, text: &str) -> String {
    merge_restore_doc(&Doc::from_draft(held), &Doc::from_draft(text)).to_draft()
}

/// The draft of a key in the cache file, as far as this run knows.
#[derive(Default, PartialEq)]
enum Stored {
    /// This run neither wrote nor read it: the row says it ([`Unsaved::read_stored`]).
    #[default]
    Unread,
    Is(String),
    /// A write failed, or the file is damaged or was rebuilt. Only a write ends it.
    InDoubt,
}

/// A composer's newest text sent to the core this run.
#[derive(Default)]
struct Edit {
    text: String,
    on_disk: bool,
    /// Edits of the key sent to the core, and how many of them it has taken off its queue.
    /// Equal when the core has seen the newest, which tells identical texts apart.
    sent: u64,
    handled: u64,
    /// The messages sent from it that the core has not taken off its queue, oldest first, each
    /// with `sent` as it went. No outbox has them yet.
    messages: Vec<(String, u64)>,
    stored: Stored,
}

impl Edit {
    /// The edit is not on disk, or a message is not taken; not when the file has just that text.
    fn waits(&self) -> bool {
        (!self.on_disk || !self.messages.is_empty()) && self.stored != Stored::Is(self.left())
    }

    /// The draft that loses nothing: the messages, then the text typed after them.
    fn left(&self) -> String {
        let typed = (self.messages.last()).is_none_or(|(_, edits)| self.sent > *edits);
        let messages = self.messages.iter().map(|(text, _)| text);
        let texts: Vec<&String> = messages.chain(typed.then_some(&self.text)).collect();
        if let [one] = texts[..] {
            return one.clone();
        }
        texts
            .into_iter()
            .fold(String::new(), |all, text| joined(&all, text))
    }
}

/// The New message pane as this run has it.
#[derive(Default)]
struct NewMessage {
    /// The newest one sent to the core ([`crate::unsent::message_value`]), empty when it is gone.
    /// `None`: as an earlier run left it.
    value: Option<String>,
    /// It is not on disk.
    waits: bool,
}

/// The newest text of each composer sent to the core, kept on the caller's side, so quit can
/// write it when the core thread is busy (a Keychain prompt, a slow first sync) or not
/// serving. Every draft write of the cache holds `disk`, and a write of any other text is
/// older and skipped, so a late write from the core thread never lands over a newer one.
#[derive(Default)]
pub(crate) struct Unsaved {
    edits: Mutex<HashMap<String, Edit>>,
    new_message: Mutex<NewMessage>,
    /// The cache file, when there is one.
    disk: Mutex<Option<PathBuf>>,
}

impl Unsaved {
    /// `text` for `key` is on its way to the core.
    pub fn edited(&self, key: &str, text: &str) {
        let mut edits = self.edits.lock().unwrap();
        let e = edits.entry(key.to_string()).or_default();
        e.text = text.to_string();
        e.on_disk = false;
        e.sent += 1;
    }

    /// A message with `text` from composer `key` is on its way to the core.
    pub fn sending(&self, key: &str, text: String) {
        let mut edits = self.edits.lock().unwrap();
        let e = edits.entry(key.to_string()).or_insert(Edit {
            // No edit to write.
            on_disk: true,
            ..Edit::default()
        });
        e.messages.push((text, e.sent));
    }

    /// The New message pane, stored as `value`, is on its way to the core: a Send, or a change
    /// of a restored pane.
    pub fn sending_new_message(&self, value: String) {
        *self.new_message.lock().unwrap() = NewMessage {
            value: Some(value),
            waits: true,
        };
    }

    pub fn forget_new_message(&self) {
        *self.new_message.lock().unwrap() = NewMessage {
            value: Some(String::new()),
            waits: false,
        };
    }

    /// The rebuilt cache lost the New message: it waits to be written, as `earlier` when this
    /// run did not change what an earlier one left.
    pub fn lost_new_message(&self, earlier: Option<String>) {
        let mut pane = self.new_message.lock().unwrap();
        pane.value = pane.value.take().or(earlier);
        pane.waits = pane.value.is_some();
    }

    /// Writes the New message Send on its way, if any; the caller holds [`Unsaved::lock_disk`].
    pub fn write_new_message(&self, store: &Store) -> slack_store::Result<()> {
        let mut pane = self.new_message.lock().unwrap();
        if let Some(value) = pane.value.as_ref().filter(|_| pane.waits) {
            crate::unsent::write_message(store, value)?;
            pane.waits = false;
        }
        Ok(())
    }

    /// The core took that message off its queue.
    pub fn taken(&self, key: &str, text: &str) {
        if let Some(e) = self.edits.lock().unwrap().get_mut(key)
            && let Some(at) = e.messages.iter().position(|(t, _)| t == text)
        {
            e.messages.remove(at);
        }
    }

    /// What of `key` is still queued for the core, as a draft.
    fn queued(&self, key: &str) -> String {
        let edits = self.edits.lock().unwrap();
        let queued = (edits.get(key)).filter(|e| e.handled != e.sent || !e.messages.is_empty());
        queued.map_or_else(String::new, Edit::left)
    }

    /// The core took an edit of `key` off its queue, in the order they were sent.
    pub fn handled(&self, key: &str) {
        if let Some(e) = self.edits.lock().unwrap().get_mut(key) {
            e.handled += 1;
        }
    }

    /// The draft of `key` in the cache file is `text`; `None` when that is in doubt.
    fn stored(&self, key: &str, text: Option<&str>) {
        // The row of a message edit also goes with its message.
        if kept_edits::message_of(key).is_none()
            && let Some(e) = self.edits.lock().unwrap().get_mut(key)
        {
            e.stored = text.map_or(Stored::InDoubt, |t| Stored::Is(t.to_string()));
        }
    }

    /// Reads the drafts an earlier run left for the keys of this one; the caller holds
    /// [`Unsaved::lock_disk`]. One with no row, or that cannot be read, stays unread.
    fn read_stored(&self, store: &Store) {
        let mut edits = self.edits.lock().unwrap();
        let unread = |(key, e): &(&String, &mut Edit)| {
            e.stored == Stored::Unread && kept_edits::message_of(key).is_none()
        };
        let mut unread: Vec<_> = edits.iter_mut().filter(unread).collect();
        // A cache in memory is not on disk.
        if unread.is_empty() || store.path().is_none() {
            return;
        }
        let rows = store.drafts_timed().unwrap_or_default();
        for (key, e) in &mut unread {
            if let Some((_, text, _)) = rows.iter().find(|row| row.0 == **key) {
                e.stored = Stored::Is(text.clone());
            }
        }
    }

    /// No draft is known to be on disk: the cache file is damaged or was rebuilt.
    pub fn doubt_stored(&self) {
        for e in self.edits.lock().unwrap().values_mut() {
            e.stored = Stored::InDoubt;
        }
    }

    /// [`put`], and remembers what is on disk; the caller holds [`Unsaved::lock_disk`].
    fn put(&self, store: &Store, key: &str, text: &str) -> slack_store::Result<()> {
        let done = put(store, key, text);
        // A cache in memory is not on disk.
        let known = done.is_ok() && store.path().is_some();
        self.stored(key, known.then_some(text));
        done
    }

    /// `key`'s draft on disk is `text` now; marked written when that is its newest edit.
    fn written(&self, key: &str, text: &str) {
        if let Some(e) = self.edits.lock().unwrap().get_mut(key)
            && same(&e.text, text)
        {
            e.on_disk = true;
        }
    }

    /// `key`'s message was posted and its draft deleted, and the core has handled no edit of
    /// it since the send: when no edit is still queued, none is left to write.
    fn posted(&self, key: &str) {
        if let Some(e) = self.edits.lock().unwrap().get_mut(key)
            && e.handled == e.sent
        {
            e.text.clear();
            e.on_disk = true;
        }
    }

    /// The draft of `key` as it would be written now; `None` when the one on disk is it.
    fn waiting(&self, key: &str) -> Option<String> {
        let edits = self.edits.lock().unwrap();
        edits.get(key).filter(|e| e.waits()).map(Edit::left)
    }

    /// The draft on disk holds `key`'s newest edit and more.
    fn covered(&self, key: &str) {
        if let Some(e) = self.edits.lock().unwrap().get_mut(key) {
            e.on_disk = true;
        }
    }

    pub fn set_path(&self, path: Option<PathBuf>) {
        *self.disk.lock().unwrap() = path;
    }

    /// Held by every draft write and by sign-out, which then closes the cache for good.
    pub fn lock_disk(&self) -> MutexGuard<'_, Option<PathBuf>> {
        self.disk.lock().unwrap()
    }

    /// Writes `key`'s edit `text` with `write`, unless a newer edit is on its way.
    fn write(
        &self,
        key: &str,
        text: &str,
        write: impl FnOnce() -> slack_store::Result<()>,
    ) -> slack_store::Result<()> {
        let _disk = self.lock_disk();
        let newer = self
            .edits
            .lock()
            .unwrap()
            .get(key)
            .is_some_and(|e| !same(&e.text, text));
        if !newer {
            write()?;
            self.written(key, text);
        }
        Ok(())
    }

    /// The keys with an edit not on disk or a message not taken, with the edit and the draft to
    /// write.
    fn unwritten(&self) -> Vec<(String, String, String)> {
        self.edits
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, e)| e.waits())
            .map(|(k, e)| (k.clone(), e.text.clone(), e.left()))
            .collect()
    }

    /// The cache was rebuilt as `store`: what of this run was on disk and is not in it waits to
    /// be written again. The caller holds [`Unsaved::lock_disk`] since before the rebuild, so a
    /// quit skips none of it. Returns those edits, for [`rewrite`].
    pub fn lost(&self, store: &Store) -> Vec<(String, String)> {
        self.doubt_stored();
        let rows = store.unsent().unwrap_or_default();
        if rows.iter().all(|(name, _)| name != unsent::NEW_MESSAGE) {
            self.lost_new_message(None);
        }
        let stored = stored(store);
        let mut lost = Vec::new();
        for (key, e) in self.edits.lock().unwrap().iter_mut() {
            if e.on_disk && !e.text.trim().is_empty() && !stored.contains(key) {
                e.on_disk = false;
                lost.push((key.clone(), e.text.clone()));
            }
        }
        lost
    }

    /// Writes every edit not on disk into `store`; the caller holds [`Unsaved::lock_disk`].
    /// Each is tried; a failed one stays. The last error is returned.
    pub fn write_into(&self, store: &Store) -> slack_store::Result<()> {
        self.read_stored(store);
        let mut done = self.write_new_message(store);
        let damage = |e: &slack_store::Error| e.trouble() == Some(Trouble::Damaged);
        let mut damaged = done.as_ref().is_err_and(damage);
        for (key, text, left) in self.unwritten() {
            match self.put(store, &key, &left) {
                Ok(()) => self.written(&key, &text),
                Err(e) => {
                    damaged |= damage(&e);
                    done = Err(e);
                }
            }
        }
        if damaged {
            self.doubt_stored();
        }
        done
    }

    /// [`Unsaved::write_into`] for a core that has no context. A damaged file is rebuilt first,
    /// and the edits of this run and what it lost of `m`, the cache's model, are written again.
    pub fn write_or_repair(&self, store: &mut Store, m: &mut Model) {
        let Err(e) = self.write_into(store) else {
            return;
        };
        let damaged = store.broken() || e.trouble() == Some(Trouble::Damaged);
        if damaged && store.repair().is_ok() {
            let lost = lost(m, self.lost(store), store);
            {
                let mut edits = self.edits.lock().unwrap();
                for (key, text) in lost {
                    let edit = || Edit {
                        text,
                        ..Edit::default()
                    };
                    edits.entry(key).or_insert_with(edit);
                }
            }
            outbox::put_lost(m, store);
            unsent::rewrite(m, self, store);
            let _ = self.write_into(store);
        }
    }

    /// Writes every edit not on disk through a connection of its own to the cache file, if
    /// any. The caller holds `disk` (`path` is its value) and checked the team is not signed
    /// out.
    /// How many texts a full, read-only or failing disk refused: not those of a file only in
    /// use, as by a slow core.
    pub fn write_direct(&self, path: &Option<PathBuf>) -> usize {
        if self.unwritten().is_empty() && !self.new_message.lock().unwrap().waits {
            return 0;
        }
        // Waits out a write of the core thread (the store's busy timeout).
        // A damaged file, or a rebuild that did not end, is carried over first.
        let done = path.as_deref().map(|p| {
            let (store, rebuilt) = Store::open_repaired(p)?;
            if rebuilt {
                self.lost(&store);
            }
            self.write_into(&store)
        });
        let refused = done.is_some_and(|d| d.is_err_and(|e| e.refuses_writes()));
        let left = self.unwritten().len();
        if left > 0 {
            // The window is gone: only the log can say it.
            eprintln!("slack-core: {left} drafts could not be written at quit");
        }
        if refused { self.texts() } else { 0 }
    }

    /// Whether the draft of `key` is `text` and nothing else: on disk for the next start, or
    /// still to be written and counted by [`Unsaved::texts`]. False when that is in doubt, and
    /// while the core has something of `key` to take.
    pub fn holds(&self, key: &str, text: &str) -> bool {
        let edits = self.edits.lock().unwrap();
        let taken = |e: &&Edit| e.handled == e.sent && e.messages.is_empty();
        let draft = (edits.get(key).filter(taken)).and_then(|e| match &e.stored {
            _ if e.waits() => Some(&e.text),
            Stored::Is(text) => Some(text),
            _ => None,
        });
        // A Send turns the emoticons of the box into emoji.
        let as_sent = |d: &String| emoticons::sent(&Doc::from_draft(d)).to_draft();
        draft.is_some_and(|d| d == text || as_sent(d) == text)
    }

    /// The texts the user typed that are not on disk: drafts, edits, messages the core has not
    /// taken and the New message. A cleared box is none.
    pub fn texts(&self) -> usize {
        let typed = |(_, _, left): &(String, String, String)| !left.trim().is_empty();
        let drafts = self.unwritten().into_iter().filter(typed).count();
        let pane = self.new_message.lock().unwrap();
        let held = pane.waits && pane.value.as_ref().is_some_and(|v| !v.is_empty());
        drafts + usize::from(held)
    }
}

/// An edit not written yet.
struct Pending {
    generation: u64,
    text: String,
    /// Its write failed: tried again on the next debounce tick of any key, every 30 s
    /// (`sync/disk.rs`) and at flush.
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
                    // Not every caller reports it.
                    ctx.disk.failed(&e);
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

/// Saves `text` as `key`'s draft in `store`; blank deletes it.
fn put(store: &Store, key: &str, text: &str) -> slack_store::Result<()> {
    if let Some((channel, ts)) = kept_edits::message_of(key) {
        return store.set_edit(channel, ts, (!text.is_empty()).then_some(text));
    }
    if text.trim().is_empty() {
        store.delete_draft(key)
    } else {
        store.save_draft(key, text, now_ms())
    }
}

/// Writes `text` (blank deletes) for `key`. The caller holds the drafts lock, so writes of one
/// key land in edit order.
fn write<S>(ctx: &Ctx<S>, key: &str, text: &str) -> slack_store::Result<()> {
    let unsaved = ctx.unsaved();
    unsaved.write(key, text, || {
        unsaved.put(&ctx.store.lock().unwrap(), key, text)
    })
}

/// Shows the edit and writes it once `key` has had no edit for [`DEBOUNCE`]. Publishes at
/// once only when the key gains or loses its draft (the sidebar's pencil).
pub(crate) fn save<S: Send + Sync + 'static>(ctx: &Arc<Ctx<S>>, key: String, text: String) {
    let generation = {
        let mut d = ctx.drafts.lock().unwrap();
        // Under the drafts lock, so `sent` sees it move with the generation.
        ctx.unsaved().handled(&key);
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
    // An edit is no draft to show.
    let draft = kept_edits::message_of(&key).is_none();
    if draft && ctx.model.lock().unwrap().set_draft(&key, &text) {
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

/// Whether a draft could not be written.
pub(crate) fn failed<S>(ctx: &Ctx<S>) -> bool {
    let d = ctx.drafts.lock().unwrap();
    d.pending.values().any(|p| p.failed)
}

/// Tries the drafts that could not be written again.
pub(crate) fn write_failed<S>(ctx: &Ctx<S>) {
    let _ = ctx.drafts.lock().unwrap().write_due(ctx, |_, p| p.failed);
}

/// The keys of the drafts and edits in `store`.
fn stored(store: &Store) -> HashSet<String> {
    let drafts = store.drafts_timed().unwrap_or_default().into_iter();
    let edits = store.edits().unwrap_or_default().into_iter();
    let edits = edits.map(|(channel, ts, _)| kept_edits::key(&channel, &ts));
    drafts.map(|(key, ..)| key).chain(edits).collect()
}

/// The drafts and edits in memory that the rebuilt `store` lost: `of_run` ([`Unsaved::lost`]) and
/// those of earlier runs.
fn lost(m: &Model, of_run: Vec<(String, String)>, store: &Store) -> HashMap<String, String> {
    let mut texts = HashMap::clone(&m.drafts);
    texts.extend(m.kept_edits.iter().filter_map(kept_edits::as_row));
    texts.extend(of_run);
    let stored = stored(store);
    texts.retain(|key, _| !stored.contains(key));
    texts
}

/// The cache was rebuilt: the drafts in memory that it lost wait to be written ([`write_failed`]).
/// One with a newer edit is skipped then. `of_run`: see [`lost`].
pub(crate) fn rewrite<S>(ctx: &Ctx<S>, of_run: Vec<(String, String)>) {
    let mut d = ctx.drafts.lock().unwrap();
    let texts = {
        let m = ctx.model.lock().unwrap();
        lost(&m, of_run, &ctx.store.lock().unwrap())
    };
    for (key, text) in texts {
        let generation = d.generation(&key);
        d.pending.entry(key).or_insert(Pending {
            generation,
            text,
            failed: true,
        });
    }
}

/// Writes every pending draft now (quit), each tried even when another fails.
pub(crate) fn flush<S>(ctx: &Ctx<S>) {
    let r = ctx.drafts.lock().unwrap().write_due(ctx, |_, _| true);
    match r {
        Some(Err(e)) => ctx.fail(e.into()),
        _ => ctx.publish(),
    }
}

/// Composer `key` submitted its text: its draft is listed no more. Returns the draft's
/// generation, for [`sent`].
pub(crate) fn submit<S>(ctx: &Ctx<S>, key: &str) -> u64 {
    // Lock order: drafts before the model.
    let generation = ctx.drafts.lock().unwrap().generation(key);
    ctx.model.lock().unwrap().draft_submitted(key);
    generation
}

/// A message from composer `key` was stored or posted: its draft goes, unless the composer was edited
/// after the send (`generation` is [`Drafts::generation`] at send time).
pub(crate) fn sent<S>(ctx: &Ctx<S>, key: &str, generation: u64) -> slack_store::Result<()> {
    let mut d = ctx.drafts.lock().unwrap();
    if d.generation(key) != generation {
        return Ok(());
    }
    d.pending.remove(key);
    {
        let _disk = ctx.unsaved().lock_disk();
        // What is still queued for the core may be on disk already, written at quit.
        let queued = ctx.unsaved().queued(key);
        let written = ctx.unsaved().put(&ctx.store.lock().unwrap(), key, &queued);
        ctx.unsaved().posted(key);
        if let Err(e) = written {
            // Else the next start offers a sent message again.
            let left = Pending {
                generation,
                text: queued,
                failed: true,
            };
            d.pending.insert(key.to_string(), left);
            return Err(e);
        }
    }
    ctx.model.lock().unwrap().set_draft(key, "");
    Ok(())
}

/// Composer `key` gets `text` back: stores it with what the composer holds, for when the app never
/// saves the box. The shown draft stays as it is: the app joins the two itself, and its save
/// replaces this one.
pub(crate) fn restored<S>(ctx: &Ctx<S>, key: &str, text: &str) -> slack_store::Result<()> {
    take_over(ctx, key, text, false)
}

/// [`restored`]; `kept`: the text is the kept New message's, which goes in the same write.
pub(crate) fn take_over<S>(
    ctx: &Ctx<S>,
    key: &str,
    text: &str,
    kept: bool,
) -> slack_store::Result<()> {
    let mut d = ctx.drafts.lock().unwrap();
    let _disk = ctx.unsaved().lock_disk();
    let store = ctx.store.lock().unwrap();
    let held = match ctx.unsaved().waiting(key) {
        Some(held) => held,
        None => {
            let mut stored = store.drafts_timed()?.into_iter();
            stored
                .find(|d| d.0 == key)
                .map_or_else(String::new, |d| d.1)
        }
    };
    let text = joined(&held, text);
    let from = kept.then(|| crate::unsent::NEW_MESSAGE.to_string());
    // In doubt until the whole move is written.
    ctx.unsaved().stored(key, None);
    crate::unsent::moving(&store, from.as_slice(), || put(&store, key, &text))?;
    ctx.unsaved().covered(key);
    d.pending.remove(key);
    // A send from before no longer deletes it.
    d.next += 1;
    let generation = d.next;
    d.latest.insert(key.to_string(), generation);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(store: &Store) -> Vec<(String, String)> {
        let timed = store.drafts_timed().unwrap();
        timed.into_iter().map(|(k, text, _)| (k, text)).collect()
    }

    /// After a direct quit write, a late core write of an older text is skipped.
    #[test]
    fn late_core_write_of_older_text_skipped() {
        let unsaved = Unsaved::default();
        let store = Store::open_in_memory().unwrap();
        unsaved.edited("C1", "ab");
        unsaved.edited("C1", "abc");
        unsaved.write_into(&store).unwrap();
        let mut wrote = false;
        unsaved
            .write("C1", "ab", || {
                wrote = true;
                Ok(())
            })
            .unwrap();
        assert!(!wrote, "the stale write is skipped");
        assert_eq!(texts(&store), [("C1".into(), "abc".into())]);
    }

    /// Quit after a rebuild that failed halfway: the file is only there as its damaged copy.
    #[test]
    fn a_quit_write_ends_an_unfinished_rebuild() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("cache.sqlite");
        let store = Store::open(&path).unwrap();
        store.save_draft("C1", "from before", 1).unwrap();
        drop(store);
        std::fs::rename(&path, tmp.path().join("cache.sqlite.damaged")).unwrap();
        let unsaved = Unsaved::default();
        unsaved.edited("C2", "typed since");
        unsaved.write_direct(&Some(path.clone()));
        let (store, _) = Store::open_repaired(&path).unwrap();
        assert_eq!(
            texts(&store),
            [
                ("C1".into(), "from before".into()),
                ("C2".into(), "typed since".into())
            ]
        );
    }

    /// A file that takes no write holds a quit that the core did not answer, as a full disk
    /// does. A folder in its place cannot be opened.
    #[test]
    fn a_quit_write_counts_what_a_dead_file_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let unsaved = Unsaved::default();
        unsaved.edited("C1", "typed");
        assert_eq!(unsaved.write_direct(&Some(tmp.path().to_path_buf())), 1);
    }

    /// The same text typed again after a post, before the core saw it, is kept.
    #[test]
    fn same_text_typed_after_post_kept() {
        let unsaved = Unsaved::default();
        let store = Store::open_in_memory().unwrap();
        unsaved.edited("C1", "ok");
        // The core handles that edit, then the Send; the app clears the composer.
        unsaved.handled("C1");
        unsaved.edited("C1", "ok");
        unsaved.posted("C1");
        unsaved.write_into(&store).unwrap();
        assert_eq!(texts(&store), [("C1".into(), "ok".into())]);
    }
}
