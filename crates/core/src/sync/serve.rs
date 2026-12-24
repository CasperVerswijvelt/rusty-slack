//! The sync thread: its context, and the command loop.

use super::full::sync;
use super::history::{load_older, open_channel, open_thread};
use super::launch::Forget;
use super::writes::{delete, edit, mark, mark_after_delay, toggle_reaction};
use super::{Command, FlushTicket, Shared, Status, display};
use super::{
    ac, activity, back, bookmarks, channels, closed_dms, details, dialogs, dnd, files, gifs,
    interact, later, link_open, notify, options, outgoing, pins, profile, read_marks, recording,
    reread, scheduled, sections, share, side_choices, sidebar_filter, slash, status, unfurl,
    uploads, views,
};
use crate::compose::Outgoing;
use crate::demo;
use crate::drafts::{self, Drafts, Unsaved};
use crate::media::{self, MediaCache};
use crate::model::Model;
use crate::nav::NavTarget;
use crate::notify::Notification;
use crate::realtime;
use crate::realtime_messages::name_reactors;
use crate::search_state;
use crate::source::SlackSource;
use crate::user_refresh::{self, UserRefresh};
use crate::{typing, window};
use chrono_tz::Tz;
use slack_api::{GatewaySender, OutFrame};
use slack_store::{MessageRecord, Store};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::UnboundedReceiver;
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
}

/// The status line text for an error: plain words, no URL or raw error.
pub(super) fn user_message(e: &SyncError) -> String {
    use slack_api::Error as Api;
    match e {
        SyncError::Api(Api::Http(_)) => "Cannot reach Slack.".into(),
        SyncError::Api(Api::RateLimited { .. }) => {
            "Slack is rate limiting requests. Try again in a minute.".into()
        }
        SyncError::Api(Api::Slack { code }) => {
            let code: String = code
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .take(60)
                .collect();
            format!("Slack returned an error: {code}")
        }
        SyncError::Api(Api::Decode(_)) => "Slack sent a reply this app cannot read.".into(),
        SyncError::Api(Api::InvalidAuth) => "Your session has ended. Sign in again.".into(),
        SyncError::Api(Api::Unsupported) => "This is not available here.".into(),
        SyncError::Api(Api::Status(_) | Api::Stalled) => "The upload did not go through.".into(),
        SyncError::Store(_) => "The local cache could not be read or written.".into(),
        SyncError::Unreadable => "Slack sent a conversation list this app cannot read.".into(),
    }
}

pub(crate) struct Ctx<S> {
    pub source: Arc<S>,
    pub store: Mutex<Store>,
    pub model: Mutex<Model>,
    /// Lock order: `drafts`, then [`Unsaved::lock_disk`], then `store` or `model`.
    pub drafts: Mutex<Drafts>,
    pub(super) shared: Arc<Shared>,
    pub(super) tz: Tz,
    pub(super) syncing: AtomicBool,
    /// A sync was asked for while one ran: another follows it ([`sync_fresh`]).
    pub(super) sync_again: AtomicBool,
    /// A Refresh came while a sync ran: the next run refetches the open conversation (#25).
    pub(super) refetch_again: AtomicBool,
    /// The last full sync succeeded.
    pub(super) sync_ok: AtomicBool,
    /// The realtime stream was asked for (once per core).
    realtime_started: AtomicBool,
    /// `emoji.list` was fetched this launch.
    pub(super) emoji_fetched: AtomicBool,
    /// The threads list was read for what you follow.
    pub(super) follows_loaded: AtomicBool,
    /// The starred conversations were read this launch.
    pub(super) starred_fetched: AtomicBool,
    /// Rereads of the stars and the saved messages, and our writes to them.
    pub(crate) rereads: reread::Rereads,
    /// Set on sign-out: the realtime stream stops.
    pub stop: watch::Sender<bool>,
    /// The cache is in memory (its file could not be opened) and that was not shown yet.
    pub(super) in_memory: AtomicBool,
    /// Run by [`Command::SignOut`]: deletes the team's files and saved session.
    pub(super) forget: Mutex<Option<Forget>>,
    /// Writes frames to the live connection, while the realtime stream runs.
    pub gateway: Mutex<Option<GatewaySender>>,
    /// Users fresh this run and the background refetch queue (#2).
    pub user_refresh: UserRefresh,
    /// A user changed: the status timer ([`super::status::watch_expiry`]) looks again.
    pub(super) status_wake: tokio::sync::Notify,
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
    fn begin_older(&self) -> Option<(String, String, bool)> {
        let mut m = self.model.lock().unwrap();
        if m.older.loading || !m.has_older() {
            return None;
        }
        let id = m.selected.clone()?;
        let oldest = m.messages.first()?.ts.clone();
        m.older.loading = true;
        Some((id, oldest, m.window.active))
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
        let ctx = Arc::new(Ctx {
            source: Arc::new(source),
            store: Mutex::new(store),
            model: Mutex::new(model),
            drafts: Mutex::default(),
            shared,
            tz,
            syncing: AtomicBool::new(false),
            sync_again: AtomicBool::new(false),
            refetch_again: AtomicBool::new(false),
            sync_ok: AtomicBool::new(false),
            realtime_started: AtomicBool::new(false),
            emoji_fetched: AtomicBool::new(false),
            follows_loaded: AtomicBool::new(false),
            starred_fetched: AtomicBool::new(false),
            rereads: reread::Rereads::default(),
            stop: watch::Sender::new(false),
            in_memory: AtomicBool::new(false),
            forget: Mutex::default(),
            gateway: Mutex::default(),
            user_refresh: UserRefresh::default(),
            status_wake: tokio::sync::Notify::new(),
        });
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
        let v = {
            let mut m = self.model.lock().unwrap();
            // A task still in flight at sign-out must not bring the workspace back.
            if self.shared.signed_out.load(Ordering::SeqCst) {
                m.status = Status::SignedOut { by_user: true };
            }
            m.view(self.tz)
        };
        self.shared.publish(v);
    }

    /// [`Command::SignOut`]: stops the live connection, closes the cache file before
    /// [`Ctx::forget`] deletes it, then publishes the signed-out state.
    async fn sign_out(&self) {
        self.shared.sign_out();
        self.model.lock().unwrap().clips.stop();
        self.stop.send_replace(true);
        *self.store.lock().unwrap() = Store::open_in_memory().expect("in-memory SQLite");
        let forget = self.forget.lock().unwrap().take();
        if let Some(forget) = forget {
            // Keychain and file calls block.
            let _ = tokio::task::spawn_blocking(forget).await;
        }
        {
            let mut m = self.model.lock().unwrap();
            m.connecting_banner = false;
            m.link_gen += 1;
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

    pub(crate) fn unsaved(&self) -> &Unsaved {
        &self.shared.unsaved
    }

    /// Queues `n` for the app and wakes it.
    pub fn notify(&self, n: Notification) {
        self.shared.notifications.lock().unwrap().push(n);
        self.wake();
    }

    /// Wakes the UI without a new view.
    pub fn wake(&self) {
        (self.shared.on_change)();
    }

    /// Invalid auth signs out. A transport failure or a rate limit that
    /// outlasted the retry shows the cache as offline, or an error when
    /// nothing is cached. Anything else is an error.
    /// Signing out also stops the realtime stream and its banner.
    pub fn fail(&self, e: SyncError) {
        {
            let mut m = self.model.lock().unwrap();
            m.status = match e {
                SyncError::Api(slack_api::Error::InvalidAuth) => {
                    Status::SignedOut { by_user: false }
                }
                SyncError::Api(
                    slack_api::Error::Http(_) | slack_api::Error::RateLimited { .. },
                ) if !m.convs.is_empty() => Status::Offline,
                e => Status::Error(user_message(&e)),
            };
            if matches!(m.status, Status::SignedOut { .. }) {
                self.stop.send_replace(true);
                m.connecting_banner = false;
                m.link_gen += 1;
            }
        }
        self.publish();
    }

    /// Loads cached users among `ids` into the model and queues them for their once-per-run
    /// refetch; returns the ids still unknown.
    pub fn known_users(&self, ids: BTreeSet<String>) -> Result<Vec<String>, SyncError> {
        let mut m = self.model.lock().unwrap();
        let unknown: Vec<String> = ids
            .iter()
            .filter(|id| !m.users.contains_key(id))
            .cloned()
            .collect();
        if !unknown.is_empty() {
            for u in self.store.lock().unwrap().users(&unknown)? {
                m.users.insert(u.id.clone(), u);
            }
        }
        self.user_refresh
            .need(ids.iter().filter(|id| m.users.contains_key(id)));
        Ok(unknown
            .into_iter()
            .filter(|id| !m.users.contains_key(id))
            .collect())
    }

    /// In the sidebar, or open from a jump though the sidebar lacks it.
    pub(super) fn has_conversation(&self, id: &str) -> bool {
        let m = self.model.lock().unwrap();
        m.convs.iter().any(|c| c.id == id) || m.window.visiting.as_ref().is_some_and(|v| v.id == id)
    }

    /// Stores a message Slack confirmed a change of, then publishes.
    pub(super) fn store_message(&self, rec: Option<MessageRecord>) {
        let stored = match &rec {
            Some(rec) => self
                .store
                .lock()
                .unwrap()
                .put_messages(&rec.channel, std::slice::from_ref(rec)),
            None => Ok(()),
        };
        match stored {
            Ok(()) => self.publish(),
            Err(e) => self.fail(e.into()),
        }
    }
}

pub(super) fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, rx: UnboundedReceiver<Command>) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(serve(ctx, rx));
}

/// Syncs, then handles commands in order until the [`Core`] is dropped. Model changes a
/// command makes at once happen here; Slack calls run in their own tasks.
pub(super) async fn serve<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    mut rx: UnboundedReceiver<Command>,
) {
    // The cache knows the team: connect now, so an offline start keeps retrying.
    start_realtime(&ctx);
    if ctx.source.demo_live() {
        tokio::spawn(demo::ticker(ctx.clone()));
    }
    tokio::spawn(user_refresh::run(ctx.clone()));
    tokio::spawn(later::minute_ticks(ctx.clone()));
    tokio::spawn(media::retry_ticks(ctx.clone()));
    tokio::spawn(media::remove_old_parts(ctx.clone()));
    tokio::spawn(status::watch_expiry(ctx.clone()));
    tokio::spawn(sync(ctx.clone(), false));
    while let Some(cmd) = rx.recv().await {
        if link_open::navigates(&cmd) {
            ctx.model.lock().unwrap().nav_seq += 1;
        }
        match cmd {
            Command::OpenLinked {
                channel,
                ts,
                thread_ts,
            } => link_open::open(&ctx, channel, ts, thread_ts),
            // Demo only: a channel you are not in opens as from a link.
            Command::OpenChannel(id) if demo::unjoined(&id) && !ctx.has_conversation(&id) => {
                link_open::open(&ctx, id, None, None)
            }
            Command::OpenChannel(id) => {
                if !demo::open_dialog(&ctx, &id) {
                    open_recorded(&ctx, id);
                }
            }
            Command::Back | Command::Forward => back::step(&ctx, cmd == Command::Forward),
            Command::OpenView(_)
            | Command::MarkGroupRead { .. }
            | Command::LoadMoreThreads
            | Command::OpenThreadFromView { .. } => views::handle(&ctx, cmd),
            Command::LoadMoreActivity
            | Command::ActivityMarkRead { .. }
            | Command::ActivityClear { .. }
            | Command::OpenActivityItem { .. } => activity::handle(&ctx, cmd),
            Command::SaveMessage { .. }
            | Command::UnsaveMessage { .. }
            | Command::SetDue { .. }
            | Command::CompleteSaved { .. }
            | Command::UncompleteSaved { .. }
            | Command::OpenSavedItem { .. } => later::handle(&ctx, cmd),
            Command::SetStatus { .. } | Command::ClearStatus => status::handle(&ctx, cmd),
            Command::RunSlash { .. }
            | Command::DismissEphemeral(_)
            | Command::PressEphemeral { .. } => slash::handle(&ctx, cmd),
            Command::UseControl { id, stamp, choice } => {
                interact::use_control(&ctx, id, stamp, choice)
            }
            Command::SearchControlOptions { .. }
            | Command::ToggleControlOption { .. }
            | Command::CloseControlMenu { .. } => options::handle(&ctx, cmd),
            Command::SetDialogText { .. }
            | Command::EnterDialogText { .. }
            | Command::SubmitDialog { .. }
            | Command::CloseDialog { .. } => dialogs::handle(&ctx, cmd),
            Command::OpenProfile { .. } | Command::CloseProfile => profile::handle(&ctx, cmd),
            Command::TogglePin { .. } | Command::LoadPins { .. } => pins::handle(&ctx, cmd),
            Command::AddBookmark { .. } => bookmarks::handle(&ctx, cmd),
            Command::OpenDetails { .. }
            | Command::CloseDetails
            | Command::SetDetailsTab(_)
            | Command::SetMemberQuery { .. }
            | Command::SetTopic { .. }
            | Command::SetPurpose { .. }
            | Command::Rename { .. }
            | Command::Invite { .. }
            | Command::Remove { .. }
            | Command::Archive { .. } => details::handle(&ctx, cmd),
            Command::SetChannelLevel { .. }
            | Command::SetMuted { .. }
            | Command::Unmute { .. }
            | Command::TempMute { .. }
            | Command::SetGlobalLevel(_)
            | Command::SetKeywords { .. }
            | Command::SetMuteSounds(_) => notify::handle(&ctx, cmd),
            Command::Snooze { .. } | Command::EndSnooze | Command::SetSchedule(_) => {
                dnd::handle(&ctx, cmd)
            }
            Command::Schedule { .. }
            | Command::ScheduleDoc { .. }
            | Command::LoadScheduled
            | Command::DeleteScheduled { .. }
            | Command::SendScheduledNow { .. }
            | Command::Reschedule { .. }
            | Command::EditScheduled { .. } => scheduled::handle(&ctx, cmd),
            Command::AutocompleteSearch { .. } => ac::handle(&ctx, cmd),
            Command::ShowToast { text } => ctx.toast(text, None),
            Command::ShowOpenToast { text, target } => {
                ctx.toast_action(text, "Open", Some(Command::OpenComposer(target)))
            }
            Command::OpenComposer(_) => {}
            Command::ForwardMessage { .. }
            | Command::ForwardQuery { .. }
            | Command::OpenForward => share::handle(&ctx, cmd),
            Command::DownloadViewFile { id } => files::download(&ctx, id),
            Command::AttachFiles { .. }
            | Command::AttachBytes { .. }
            | Command::RemovePending { .. }
            | Command::DiscardPending { .. }
            | Command::RetryPending { .. } => uploads::handle(&ctx, cmd),
            Command::SendRecording { .. } | Command::DiscardRecording { .. } => {
                recording::handle(&ctx, cmd)
            }
            Command::SearchGifs { .. } | Command::StopGifSearch | Command::AttachGif { .. } => {
                gifs::handle(&ctx, cmd)
            }
            Command::BrowseChannels { .. }
            | Command::CloseBrowser
            | Command::Join { .. }
            | Command::JoinShown { .. }
            | Command::Leave { .. }
            | Command::CreateChannel { .. }
            | Command::CloseCreateChannel
            | Command::PeopleSearch { .. }
            | Command::AddPeopleSearch { .. }
            | Command::OpenDm { .. }
            | Command::OpenDmAndSend { .. }
            | Command::OpenDmAndSendDoc { .. } => channels::handle(&ctx, cmd),
            Command::CloseConversation { channel } => closed_dms::close(&ctx, channel),
            // A sync already running runs once more, refetching then (#25).
            Command::Refresh => {
                ctx.refetch_again.store(true, Ordering::SeqCst);
                ctx.sync_again.store(true, Ordering::SeqCst);
                tokio::spawn(sync(ctx.clone(), false));
            }
            Command::MarkUnread { channel, ts } => read_marks::mark_unread(&ctx, channel, ts),
            Command::MarkAllRead => read_marks::mark_all_read(&ctx),
            Command::UndoMarkAllRead => read_marks::undo_mark_all_read(&ctx),
            // Checked here, in order, so a burst of requests fetches one page.
            Command::LoadOlder => {
                if let Some((id, oldest, detached)) = ctx.begin_older() {
                    tokio::spawn(load_older(ctx.clone(), id, oldest, detached));
                }
            }
            // Not silent: the click says it could not open.
            Command::OpenThread { channel, .. } if !ctx.has_conversation(&channel) => ctx.toast(
                "Couldn't open the thread. Open the conversation first.",
                None,
            ),
            Command::OpenThread { channel, ts } => open_thread_pane(&ctx, channel, ts),
            Command::CloseThread => {
                let mut m = ctx.model.lock().unwrap();
                m.thread = None;
                m.window.thread_highlight = None;
                drop(m);
                ctx.publish();
            }
            Command::Send { .. }
            | Command::SendDoc { .. }
            | Command::RetrySend { .. }
            | Command::DiscardFailed { .. } => outgoing::handle(&ctx, cmd),
            Command::Edit { channel, ts, text } => edit(&ctx, channel, ts, Outgoing::Text(text)),
            Command::EditDoc {
                conversation,
                ts,
                doc,
            } => edit(&ctx, conversation, ts, Outgoing::Doc(doc)),
            Command::DropFailedEdit { channel, ts } => {
                ctx.model
                    .lock()
                    .unwrap()
                    .failed_edits
                    .drop_kept(&channel, &ts);
                ctx.publish();
            }
            Command::Delete { channel, ts } => delete(&ctx, channel, ts),
            Command::HideUnfurl {
                channel,
                ts,
                attachment_id,
            } => unfurl::hide(&ctx, channel, ts, attachment_id),
            Command::ToggleReaction { channel, ts, name } => {
                toggle_reaction(&ctx, channel, ts, name)
            }
            Command::NameReactors { channel, ts, name } => {
                name_reactors(&ctx, &channel, &ts, &name)
            }
            Command::JumpToUnread { channel } => crate::unread_bar::jump(&ctx, channel),
            Command::UnreadSeen { channel } => {
                if ctx.model.lock().unwrap().dismiss_bar(&channel) {
                    ctx.publish();
                }
            }
            Command::RowsShown { ask, shown } => {
                if ctx.model.lock().unwrap().rows_shown(ask, &shown) {
                    ctx.publish();
                }
            }
            Command::MarkRead { channel } => {
                let ts = {
                    let mut m = ctx.model.lock().unwrap();
                    m.dismiss_bar(&channel);
                    if m.selected.as_ref() == Some(&channel) {
                        m.missed = None;
                    }
                    if m.pending_mark.as_ref().is_some_and(|p| p.0 == channel) {
                        m.pending_mark = None;
                    }
                    // Esc ends a mark unread's hold.
                    m.reads.held.remove(&channel);
                    m.read_target(&channel, None)
                };
                match ts {
                    Some(ts) => mark(&ctx, channel, ts),
                    // Already read: only the bar leaves.
                    None => ctx.publish(),
                }
            }
            Command::LoadMedia(key) => media::request(&ctx, key),
            Command::LoadClip(key) => media::load_clip(&ctx, key),
            Command::CancelClip(key) => media::cancel_clip(&ctx, &key),
            Command::SaveDraft { key, text } => drafts::save(&ctx, key, text),
            Command::FlushDrafts(FlushTicket(ticket)) => {
                drafts::flush(&ctx);
                uploads::delete_orphans(&ctx, super::FLUSH_WAIT / 2).await;
                ctx.shared.flushed(ticket);
            }
            Command::Download {
                channel,
                ts,
                file_id,
            } => media::download(&ctx, channel, ts, file_id),
            Command::OpenDownload { file_id, reveal } => {
                media::open_download(&ctx, file_id, reveal)
            }
            Command::WindowFocus(focused) => {
                let started = {
                    let mut m = ctx.model.lock().unwrap();
                    m.unfocused = !focused;
                    !focused && m.start_missed()
                };
                if started {
                    ctx.publish();
                }
            }
            Command::Typing { channel, .. } if !ctx.has_conversation(&channel) => {}
            Command::Typing { channel, thread_ts } => typing::typing_out(&ctx, channel, thread_ts),
            Command::SignOut => {
                uploads::delete_orphans(&ctx, super::FLUSH_WAIT / 2).await;
                recording::end_all(&ctx);
                ctx.sign_out().await;
                return recording::refuse_queued(&mut rx, &ctx.shared);
            }
            Command::Search { query, tab, page } => search_state::search(&ctx, query, tab, page),
            Command::CloseSearch => {
                let mut m = ctx.model.lock().unwrap();
                if m.search.is_some() {
                    // By hand: history stays at the place then shown.
                    let shown = m.shown_place();
                    m.history.close_search(Some(shown));
                }
                search_state::close(&mut m);
                drop(m);
                ctx.publish();
            }
            Command::JumpToMessage {
                channel,
                ts,
                thread_ts,
            } => views::jump_to(&ctx, channel, ts, thread_ts),
            Command::JumpToDate {
                channel,
                target,
                now,
                tz,
            } => window::jump_to_date(&ctx, channel, crate::jump_point(target, now, tz)),
            Command::LoadNewer { channel } => window::load_newer(&ctx, channel),
            Command::CreateSection { name, with_channel } => {
                sections::create(&ctx, name, with_channel)
            }
            Command::RenameSection { id, name } => sections::rename(&ctx, id, name),
            Command::DeleteSection { id } => sections::delete(&ctx, id),
            Command::MoveToSection { channel, section } => {
                sections::move_to(&ctx, channel, section)
            }
            Command::SetStarred { channel, starred } => {
                sections::set_starred(&ctx, channel, starred)
            }
            Command::SetCollapsed { section, collapsed } => {
                sections::set_collapsed(&ctx, section, collapsed)
            }
            Command::SetAllCollapsed(collapsed) => sections::set_all_collapsed(&ctx, collapsed),
            Command::SetSort(sort) => sections::set_sort(&ctx, sort),
            Command::SetDisplay(d) => display::set(&ctx, d),
            Command::SetSidebarShow { .. }
            | Command::SetSectionShow { .. }
            | Command::SetHideMuted { .. } => sidebar_filter::handle(&ctx, cmd),
            Command::SetSideChoice(choice) => side_choices::set(&ctx, choice),
            Command::HighlightSeen { pane } => {
                if window::seen(&mut ctx.model.lock().unwrap(), pane) {
                    ctx.publish();
                }
            }
            #[cfg(feature = "test-support")]
            Command::DemoTick => {
                let open = ctx.model.lock().unwrap().selected.clone();
                ctx.source.demo_tick(open.as_deref());
            }
            #[cfg(feature = "test-support")]
            Command::DemoMiss(count) => {
                let open = ctx.model.lock().unwrap().selected.clone();
                ctx.source.demo_miss(open.as_deref(), count);
            }
            Command::ScrolledAway { channel } => {
                ctx.model.lock().unwrap().scrolled_away(&channel);
            }
            Command::ViewedLatest { channel } => {
                let ts = {
                    let mut m = ctx.model.lock().unwrap();
                    // Newer messages are not loaded: none of them is seen. Marked unread:
                    // read only once opened again (D12).
                    // A view hides it: not seen.
                    let hidden = m.views.shown.is_some();
                    if hidden || m.jumped(&channel) || m.auto_read_held(&channel) {
                        continue;
                    }
                    let latest = (m.selected.as_deref() == Some(channel.as_str()))
                        .then(|| m.latest(&channel))
                        .flatten();
                    m.viewed = latest.clone().map(|ts| (channel.clone(), ts));
                    let ts = latest.filter(|ts| m.needs_mark(&channel, ts));
                    let key = ts.map(|ts| (channel, ts));
                    // Once per new latest: a mark already waiting for it is not restarted.
                    if key.is_none() || m.pending_mark == key {
                        continue;
                    }
                    m.pending_mark = key.clone();
                    key
                };
                if let Some((channel, ts)) = ts {
                    tokio::spawn(mark_after_delay(ctx.clone(), channel, ts));
                }
            }
        }
    }
}

/// [`Command::OpenChannel`]: records and opens `id`; false when this sidebar lacks it.
pub(super) fn open_recorded<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) -> bool {
    // Only a row of this sidebar: a click on another team's preview never lands here.
    if !ctx.has_conversation(&id) {
        return false;
    }
    ctx.model
        .lock()
        .unwrap()
        .record(NavTarget::Conversation(id.clone()));
    open(ctx, id);
    true
}

/// [`Command::OpenThread`] of a conversation this sidebar has.
pub(super) fn open_thread_pane<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
) {
    // Another thread than the open one has no reply to flash.
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        if !m.thread.as_ref().is_some_and(|t| t.is(&channel, &ts)) {
            m.window.thread_highlight = None;
        }
        m.thread_seq += 1;
        m.thread_seq
    };
    tokio::spawn(open_thread(ctx.clone(), channel, ts, seq));
}

/// Opens conversation `id`, leaving the search results and any pane view. A side list stays.
fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    uncover(ctx, &id);
    ctx.spawn_pending(open_channel(ctx.clone(), id));
}

/// Closes what covers conversation `id` as it opens: a pane view and the search.
pub(super) fn uncover<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) {
    let search = {
        let mut m = ctx.model.lock().unwrap();
        views::close(&mut m);
        m.search.is_some()
    };
    if search {
        search_state::close(&mut ctx.model.lock().unwrap());
        ctx.publish();
    }
    drafts::opened(ctx, id);
    closed_dms::opening(ctx, id);
}

/// Asks the source for live events once the team is known, unless signed out.
pub(super) fn start_realtime<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let Some(team) = ctx.model.lock().unwrap().team_id.clone() else {
        return;
    };
    if *ctx.stop.borrow() || ctx.realtime_started.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(rt) = ctx.source.realtime(&team) {
        tokio::spawn(realtime::run(ctx.clone(), rt));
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
            "Slack returned an error: badhttpsxexamplea1"
        );
        let cache = SyncError::Store(slack_store::Error::Corrupt("row"));
        assert_eq!(
            user_message(&cache),
            "The local cache could not be read or written."
        );
    }
}
