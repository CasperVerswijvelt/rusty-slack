//! What the sync thread works with: its context, and its errors.
//!
//! [`crate::Command::SignOut`]: Signs out of this workspace locally; Slack is never called. Stops the live connection,
//! closes the cache, and for a core from [`Core::launch_team`] or [`Core::launch`] deletes
//! `cache-<team>.sqlite` (with `-wal`, `-shm`, `-journal` and the `.damaged` copy) and the saved session. A cache
//! it cannot delete gets the mark `cache-<team>.sqlite.forget`, and a later start tries again.
//! The demo and [`Core::start`] change memory only. Ends in
//! `Status::SignedOut { by_user: true }`, shown once the files are gone; the core then handles
//! no more commands.

use super::launch::Forget;
use super::model_handle::ModelHandle;
use super::{Shared, Status, disk, reread, sidebar_filter};
use crate::conversation_window::window_parts;
use crate::drafts::{Drafts, Unsaved};
use crate::idle::counted_blocking;
use crate::media::MediaCache;
use crate::model::{Model, Slot};
use crate::notify::Notification;
use crate::source::SlackSource;
use crate::user_lookup::UserLookup;
use chrono_tz::Tz;
use slack_api::{GatewaySender, OutFrame};
use slack_store::{MessageRecord, Store};
use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

#[derive(Debug, thiserror::Error)]
pub(crate) enum SyncError {
    #[error(transparent)]
    Api(#[from] slack_api::Error),
    #[error("cache: {0}")]
    Store(#[from] slack_store::Error),
    /// Boot listed conversations, none made it into the sidebar, and some were dropped for lack
    /// of any field this app reads: the reply's shape is unknown. Shown as an error, never as an
    /// empty sidebar.
    #[error("no conversation in the reply could be read")]
    Unreadable,
}

impl SyncError {
    /// A rate limit's `Retry-After`.
    pub(crate) fn retry_after(&self) -> Option<std::time::Duration> {
        match self {
            SyncError::Api(slack_api::Error::RateLimited { retry_after }) => Some(*retry_after),
            _ => None,
        }
    }

    /// Slack was not reached, or a rate limit outlasted the retry.
    pub(crate) fn unreached(&self) -> bool {
        use slack_api::Error::{Http, Proxy, RateLimited};
        matches!(
            self,
            SyncError::Api(Http(_) | Proxy(_) | RateLimited { .. })
        )
    }
}

/// The status line text for an error: plain words, no URL or raw error.
pub(super) fn user_message(e: &SyncError) -> String {
    match e {
        SyncError::Api(e) => api_message(e),
        SyncError::Store(e) => match e.trouble() {
            Some(trouble) => disk::words(trouble).into(),
            None => "Couldn't read or write the local cache.".into(),
        },
        SyncError::Unreadable => "Slack sent a conversation list this app cannot read.".into(),
    }
}

/// [`user_message`] of an error from Slack.
pub(super) fn api_message(e: &slack_api::Error) -> String {
    use slack_api::{Error as Api, ProxyError};
    match e {
        Api::Http(_) => "Can't reach Slack.".into(),
        Api::Proxy(ProxyError::AuthRequired) => {
            "Your network's proxy asks for a sign-in this app can't give.".into()
        }
        Api::Proxy(ProxyError::Refused) => {
            "Your network's proxy doesn't let the app reach Slack.".into()
        }
        Api::Proxy(ProxyError::Unreachable) => "Can't reach your network's proxy.".into(),
        Api::RateLimited { .. } => "Slack is rate limiting requests. Try again in a minute.".into(),
        Api::Slack { code } => crate::refusal::of(code, "do this", &[]),
        Api::Decode(_) => "Slack sent a reply this app cannot read.".into(),
        Api::InvalidAuth => "Your session has ended. Sign in again.".into(),
        Api::Unsupported => "This is not available here.".into(),
        Api::Status(_) | Api::Stalled => "The upload did not go through.".into(),
    }
}

/// The context as one window has it: `model` shows that window's conversation as the open one.
/// The rest is the same for all.
pub(crate) struct Ctx<S> {
    pub model: ModelHandle,
    common: Arc<Common<S>>,
}

impl<S> std::ops::Deref for Ctx<S> {
    type Target = Common<S>;

    fn deref(&self) -> &Common<S> {
        &self.common
    }
}

impl<S> Ctx<S> {
    /// The context of the window of `slot`; `None` for the main one.
    pub(super) fn at(&self, slot: Option<Slot>) -> Arc<Self> {
        Arc::new(Ctx {
            model: self.model.at(slot),
            common: self.common.clone(),
        })
    }

    /// The main window's, for what no other window has.
    pub(super) fn main(self: &Arc<Self>) -> Arc<Self> {
        match self.is_window() {
            true => self.at(None),
            false => self.clone(),
        }
    }

    /// This context, then that of each other window that shows `channel`.
    pub(super) fn showing(self: &Arc<Self>, channel: &str) -> Vec<Arc<Self>> {
        let mut all = vec![self.clone()];
        let (main, extra) = {
            let m = self.model.lock_main().unwrap();
            let main = m.open.selected.as_deref() == Some(channel);
            let own = |key: &&String| {
                window_parts(key).0 == channel && self.model.window() != Some(key.as_str())
            };
            let extra: Vec<_> = (m.extra.keys().filter(own))
                .map(|key| m.slot_of(key))
                .collect();
            (main, extra)
        };
        if main && self.is_window() {
            all.push(self.at(None));
        }
        all.extend(extra.into_iter().map(|slot| self.at(Some(slot))));
        all
    }

    /// It is the context of an extra conversation's window.
    pub(crate) fn is_window(&self) -> bool {
        self.model.window().is_some()
    }
}

/// What the contexts of all windows share.
pub(crate) struct Common<S> {
    pub source: Arc<S>,
    pub store: Mutex<Store>,
    /// Lock order: `drafts`, then [`Unsaved::lock_disk`], then `model`, then `store`.
    pub drafts: Mutex<Drafts>,
    pub(super) shared: Arc<Shared>,
    pub(super) tz: Tz,
    pub(super) syncing: AtomicBool,
    /// A sign-out has deleted its files: from then on every view says signed out.
    forgotten: AtomicBool,
    /// A sync was asked for while one ran: another follows it ([`sync_fresh`]).
    pub(super) sync_again: AtomicBool,
    /// A Refresh came while a sync ran: the next run refetches the open conversation (#25).
    pub(super) refetch_again: AtomicBool,
    /// The last full sync succeeded.
    pub(super) sync_ok: AtomicBool,
    /// The realtime stream was asked for (once per core).
    pub(super) realtime_started: AtomicBool,
    /// `emoji.list` was fetched this launch.
    pub(super) emoji_fetched: AtomicBool,
    /// The threads list was read for what you follow.
    pub(super) follows_loaded: AtomicBool,
    /// The starred conversations were read this launch.
    pub(super) starred_fetched: AtomicBool,
    /// Rereads of the stars and the saved messages, and our writes to them.
    pub(crate) rereads: reread::Rereads,
    /// Ends with the last section write in the queue ([`super::section_queue`]).
    pub(super) section_queue: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    /// Held by the pref or pause write whose turn it is ([`super::pref_writes`]).
    pub(super) pref_turn: tokio::sync::Mutex<()>,
    /// Set on sign-out: the realtime stream stops.
    pub stop: watch::Sender<bool>,
    /// What the cache file has trouble with.
    pub(crate) disk: disk::Disk,
    /// Run by [`Command::SignOut`]: deletes the team's files and saved session.
    pub(super) forget: Mutex<Option<Forget>>,
    /// Writes frames to the live connection, while the realtime stream runs.
    pub gateway: Mutex<Option<GatewaySender>>,
    /// How long Slack was not heard before the connection about to be reported
    /// ([`slack_api::GatewayEvent::Away`]).
    pub away: Mutex<std::time::Duration>,
    /// Users fresh this run and the background refetch queue (#2).
    pub user_lookup: UserLookup,
    /// A user changed: the status timer ([`super::status::watch_expiry`]) looks again.
    pub(super) status_wake: tokio::sync::Notify,
    /// The Unreads view was regrouped at publish ([`super::views::watch_sections`]).
    pub(super) regroup_wake: tokio::sync::Notify,
    /// The saved items changed: the reminder timer ([`super::reminders::watch`]) looks again.
    pub(super) reminders_wake: tokio::sync::Notify,
    /// A clean up run was stopped: its rate limit wait ends ([`super::cleanup`]).
    pub(super) cleanup_stopped: tokio::sync::Notify,
    /// A download ended: a "Download all" waiting for it looks again.
    pub(crate) downloads_settled: tokio::sync::Notify,
    /// The model changed: files waiting for their box ([`super::kept_files`]) look again.
    pub(super) published: tokio::sync::Notify,
}

/// One load the window draws from, in flight: counted in [`Core::pending_loads`] until
/// dropped, however the load ends. Counting publishes nothing.
pub(super) struct Pending<S: SlackSource + 'static>(Arc<Ctx<S>>);

impl<S: SlackSource + 'static> Drop for Pending<S> {
    fn drop(&mut self) {
        self.0.shared.pending_loads.fetch_sub(1, Ordering::SeqCst);
    }
}

impl<S: SlackSource + 'static> Ctx<S> {
    /// Counts a load that is about to start. Taken before the task is spawned, so a view
    /// published in between already shows it.
    pub(super) fn pending(self: &Arc<Self>) -> Pending<S> {
        self.shared.pending_loads.fetch_add(1, Ordering::SeqCst);
        Pending(self.clone())
    }

    /// Spawns `load`, counted until it ends or is dropped.
    pub(crate) fn spawn_pending(
        self: &Arc<Self>,
        load: impl std::future::Future<Output = ()> + Send + 'static,
    ) {
        let pending = self.pending();
        tokio::spawn(async move {
            load.await;
            drop(pending);
        });
    }
}

impl<S> Ctx<S> {
    /// The selected conversation and its oldest shown ts, when an older page may exist and
    /// none is loading. Marks it loading.
    /// The open conversation, its oldest shown message, and whether its rows are a jumped
    /// window (not backed by the cache).
    pub(super) fn begin_older(&self) -> Option<(String, String, bool)> {
        let mut m = self.model.lock().unwrap();
        // After a failed page `has_older` is false, so scrolling stops asking; a press on
        // the viewer's Previous still may.
        if m.open.older.loading || !(m.has_older() || m.open.older.failed) {
            return None;
        }
        let id = m.open.selected.clone()?;
        let oldest = m.open.messages.first()?.ts.clone();
        m.open.older.loading = true;
        Some((id, oldest, m.open.window.active))
    }

    pub(super) fn new(
        store: Store,
        mut model: Model,
        source: S,
        shared: Arc<Shared>,
        tz: Tz,
    ) -> Arc<Self>
    where
        S: SlackSource + 'static,
    {
        // `None` in memory (demo, a cache file that could not be opened).
        shared.unsaved.set_path(store.path());
        model.uses.on = source.app_actions();
        model.full_profile.fields_editable = source.fields_editable();
        model.vip.writable = crate::vip::vip_writable(source.demo_dialogs());
        model.emoji_add.view.available = crate::emoji_add::emoji_addable(source.demo_dialogs());
        model.switches = crate::ChannelSwitches {
            bookmark_order: source.bookmark_order_editable(),
            make_private: source.can_make_private(),
            posting: source.posting_editable(),
        };
        let common = Arc::new(Common {
            source: Arc::new(source),
            store: Mutex::new(store),
            drafts: Mutex::default(),
            shared,
            tz,
            syncing: AtomicBool::new(false),
            forgotten: AtomicBool::new(false),
            sync_again: AtomicBool::new(false),
            refetch_again: AtomicBool::new(false),
            sync_ok: AtomicBool::new(false),
            realtime_started: AtomicBool::new(false),
            emoji_fetched: AtomicBool::new(false),
            follows_loaded: AtomicBool::new(false),
            starred_fetched: AtomicBool::new(false),
            rereads: reread::Rereads::default(),
            section_queue: Mutex::default(),
            pref_turn: Default::default(),
            stop: watch::Sender::new(false),
            disk: Default::default(),
            forget: Mutex::default(),
            gateway: Mutex::default(),
            away: Mutex::default(),
            user_lookup: UserLookup::default(),
            status_wake: tokio::sync::Notify::new(),
            regroup_wake: tokio::sync::Notify::new(),
            reminders_wake: tokio::sync::Notify::new(),
            cleanup_stopped: Default::default(),
            downloads_settled: tokio::sync::Notify::new(),
            published: tokio::sync::Notify::new(),
        });
        let model = ModelHandle::new(model);
        let ctx = Arc::new(Ctx { model, common });
        sidebar_filter::serve_bells(&ctx);
        ctx
    }

    /// Queues `frame` for the live connection; false without one.
    pub fn send_frame(&self, frame: OutFrame) -> bool {
        self.gateway
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|g| g.send(frame))
    }

    pub fn publish(&self) {
        crate::idle::slow();
        {
            let mut m = self.model.lock_main().unwrap();
            // A task still in flight at sign-out must not bring the workspace back.
            if self.forgotten.load(Ordering::SeqCst) {
                m.status = Status::SignedOut { by_user: true };
            }
            super::take_back::shown_only(&mut m);
            if super::views::follow_sections(&mut m) {
                self.regroup_wake.notify_one();
            }
            crate::outbox::clear(&mut m, &self.store);
            // Stored under the model lock: else another thread's newer view can be stored
            // first and this older one stays.
            crate::thread_line::fill(&mut m, &self.store);
            m.each_extra(|m| crate::thread_line::fill(m, &self.store));
            // Of the choices, whose writers say nothing.
            if let Some(trouble) = self.store.lock().unwrap().waiting() {
                self.disk.met(trouble);
            }
            let mut notices = self.shared.notices.lock().unwrap();
            if !notices.is_empty() {
                notices.read(|channel| {
                    let conv = m.convs.iter().find(|c| c.id == channel);
                    conv.and_then(|c| c.last_read.as_deref())
                });
            }
            drop(notices);
            self.shared.store_view(m.view(self.tz));
        }
        self.published.notify_one();
        (self.shared.on_change)();
    }

    /// [`Command::SignOut`]: stops the live connection, closes the cache file before
    /// [`Ctx::forget`] deletes it, then publishes the signed-out state.
    pub(super) async fn sign_out(&self) {
        self.shared.sign_out();
        {
            let mut m = self.model.lock().unwrap();
            m.clips.stop();
            m.refused_forms.clear();
            m.pdf.close();
            for id in m.texts.clear() {
                super::text_files::redraw(&mut m, &id);
            }
        }
        self.stop.send_replace(true);
        *self.store.lock().unwrap() = Store::open_in_memory().expect("in-memory SQLite");
        let forget = self.forget.lock().unwrap().take();
        if let Some(forget) = forget {
            // Keychain and file calls block.
            let _ = counted_blocking(forget).await;
        }
        self.forgotten.store(true, Ordering::SeqCst);
        {
            let mut m = self.model.lock().unwrap();
            m.connecting_banner = false;
            m.link_gen += 1;
            m.full_profile = Default::default();
        }
        self.publish();
    }

    /// The user's zone.
    pub(crate) fn tz(&self) -> Tz {
        self.tz
    }

    pub fn media(&self) -> &MediaCache {
        &self.shared.media
    }

    /// Ask while holding [`Unsaved::lock_disk`]: nothing is written to the cache after it.
    pub(crate) fn signed_out(&self) -> bool {
        self.shared.signed_out.load(Ordering::SeqCst)
    }

    pub(crate) fn unsaved(&self) -> &Unsaved {
        &self.shared.unsaved
    }

    /// Queues `n` for the app and wakes it.
    pub fn notify(&self, n: Notification) {
        self.shared.notices.lock().unwrap().push(n);
        self.wake();
    }

    /// Takes back notifications for what `change` finds gone, outside the channels' read
    /// marks, which [`Ctx::publish`] sees.
    pub(crate) fn withdraw(&self, change: impl FnOnce(&mut crate::notices::Notices) -> bool) {
        let gone = change(&mut self.shared.notices.lock().unwrap());
        if gone {
            self.wake();
        }
    }

    /// Queues `text` for the app to say: the next wake takes it.
    pub fn announce(&self, text: String) {
        self.shared.announcements.lock().unwrap().push(text);
    }

    /// Queues the word that a send failed, apart from the arriving messages.
    pub fn announce_send_failure(&self) {
        self.shared
            .announcements
            .lock()
            .unwrap()
            .push_send_failure();
    }

    /// Queues the word that a send with `count` files went.
    pub fn announce_files_sent(&self, count: usize) {
        self.shared
            .announcements
            .lock()
            .unwrap()
            .push_files_sent(count);
    }

    /// Wakes the UI without a new view.
    pub fn wake(&self) {
        (self.shared.on_change)();
    }

    /// Invalid auth signs out. A transport failure or a rate limit that
    /// outlasted the retry shows the cache as offline, or an error when
    /// nothing is cached. Anything else is an error.
    /// Signing out also stops the realtime stream and its banner. An ended session stays
    /// ended, whatever fails after it.
    pub fn fail(&self, e: SyncError) {
        if let SyncError::Store(e) = &e {
            self.disk.failed(e);
        }
        if !self.model.lock().unwrap().status.session_ended() {
            self.set_failed(e);
        }
        self.publish();
    }

    fn set_failed(&self, e: SyncError) {
        let mut m = self.model.lock().unwrap();
        m.status = match e {
            SyncError::Api(slack_api::Error::InvalidAuth) => Status::SignedOut { by_user: false },
            e if e.unreached() && !m.convs.is_empty() => Status::Offline,
            e => Status::Error(user_message(&e)),
        };
        if matches!(m.status, Status::SignedOut { .. }) {
            m.full_profile = Default::default();
            self.stop.send_replace(true);
            m.connecting_banner = false;
            m.link_gen += 1;
        }
    }

    /// Loads cached users among `ids` into the model; returns the ids still unknown.
    pub fn load_users<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a String>,
    ) -> Result<Vec<String>, SyncError> {
        let mut m = self.model.lock().unwrap();
        let mut unknown: Vec<String> = ids
            .into_iter()
            .filter(|id| !m.users.contains_key(id))
            .cloned()
            .collect();
        if !unknown.is_empty() {
            for u in self.store.lock().unwrap().users(&unknown)? {
                m.users.insert(u.id.clone(), u);
            }
            unknown.retain(|id| !m.users.contains_key(id));
        }
        Ok(unknown)
    }

    /// [`Self::load_users`], and queues the known ones for their once-per-run refresh.
    pub fn known_users(&self, ids: BTreeSet<String>) -> Result<Vec<String>, SyncError> {
        let unknown = self.load_users(&ids)?;
        let lacks: HashSet<&String> = unknown.iter().collect();
        self.user_lookup
            .refresh(ids.iter().filter(|id| !lacks.contains(id)));
        Ok(unknown)
    }

    /// In the sidebar, or open (or about to) from a jump or a link though the sidebar lacks it.
    pub(super) fn has_conversation(&self, id: &str) -> bool {
        let m = self.model.lock().unwrap();
        m.details_conv(id).is_some() || m.entering.as_ref().is_some_and(|v| v.id == id)
    }

    /// Stores message `ts` when `sure` that its row is what Slack has, and publishes.
    pub(super) fn store_row(&self, channel: &str, ts: &str, sure: bool) {
        let rec = self.model.lock().unwrap().find_cached(channel, ts);
        self.store_message(rec.filter(|_| sure));
    }

    /// Stores a message Slack confirmed a change of, then publishes.
    pub(super) fn store_message(&self, rec: Option<MessageRecord>) {
        match rec.map_or(Ok(()), |rec| self.store_loaded(rec)) {
            Ok(()) => self.publish(),
            Err(e) => self.fail(e.into()),
        }
    }

    /// Stores a loaded row. One only the Threads view holds only takes the place of a cached
    /// one: the cache may lack what lies around it.
    pub fn store_loaded(&self, rec: MessageRecord) -> slack_store::Result<()> {
        let listed = (self.model.lock().unwrap()).only_listed(&rec.channel, &rec.ts);
        let store = self.store.lock().unwrap();
        if listed && store.message(&rec.channel, &rec.ts)?.is_none() {
            return Ok(());
        }
        store.put_messages(&rec.channel, std::slice::from_ref(&rec))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_messages_are_plain_words() {
        let rate = SyncError::Api(slack_api::Error::RateLimited {
            retry_after: std::time::Duration::from_secs(5),
        });
        assert_eq!(
            user_message(&rate),
            "Slack is rate limiting requests. Try again in a minute."
        );
        let odd = SyncError::Api(slack_api::Error::Slack {
            code: "bad <https://x.example/?a=1>".into(),
        });
        assert_eq!(
            user_message(&odd),
            "Slack returned an error (badhttpsxexamplea1)."
        );
        let proxy = SyncError::Api(slack_api::ProxyError::AuthRequired.into());
        assert_eq!(
            user_message(&proxy),
            "Your network's proxy asks for a sign-in this app can't give."
        );
        let cache = SyncError::Store(slack_store::Error::BadTs("row".into()));
        assert_eq!(
            user_message(&cache),
            "Couldn't read or write the local cache."
        );
    }
}
