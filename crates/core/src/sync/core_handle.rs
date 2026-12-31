//! [`Core`], the handle the app holds, and what it shares with the sync thread.

use super::link_open;
use super::windows::{Win, WindowCommand};
use super::{Command, FLUSH_WAIT, FlushTicket, ViewState, recording, sidebar_filter};
use crate::drafts::{Unsaved, composer_key};
use crate::drafts_view::DraftsCommand;
use crate::media::{MediaCache, MediaKey, MediaOptions, MediaState};
use crate::notify::Notification;
use crate::saved_drafts::SavedDraftCommand;
use crate::seq_list::SeqList;
use crate::uploads::RecordingOutcome;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

pub(super) struct Shared {
    pub(super) view: Mutex<Arc<ViewState>>,
    pub(super) on_change: Box<dyn Fn() + Send + Sync>,
    /// Calls of `on_change`, and commands sent, for tests.
    #[cfg(feature = "test-support")]
    pub(super) wakes: Arc<AtomicU64>,
    #[cfg(feature = "test-support")]
    pub(super) sent: AtomicU64,
    /// Behind [`Core::take_went_out`].
    pub(super) went_out: AtomicBool,
    pub(super) media: MediaCache,
    /// The last [`Command::FlushDrafts`] ticket issued, and the last one done.
    pub(super) flush_ticket: AtomicU64,
    pub(super) flushed: (Mutex<u64>, Condvar),
    /// What the last flush left for a disk that refused it ([`Core::flush_for_quit`]).
    pub(super) unwritten: AtomicUsize,
    /// The cache met trouble and something still waits for it.
    pub(super) troubled: AtomicBool,
    /// The next command turns writes to the demo cache off or on.
    #[cfg(feature = "test-support")]
    pub(super) refuse: Mutex<Option<bool>>,
    /// In place of [`FLUSH_WAIT`] for a quit.
    #[cfg(feature = "test-support")]
    pub(super) quit_wait: Mutex<Option<Duration>>,
    /// Behind [`Core::take_notifications`] and [`Core::take_withdrawn`]. A leaf lock.
    pub(super) notices: Mutex<crate::notices::Notices>,
    /// Behind [`Core::take_announcement`]. A leaf lock.
    pub(super) announcements: Mutex<crate::announce::Announcements>,
    /// Drafts and messages sent to the core and not on disk yet, for [`Core::flush_drafts`].
    pub(super) unsaved: Unsaved,
    /// [`Command::SignOut`] ran: every later publish keeps that status, and no draft is
    /// written to the team's cache any more. Set while holding [`Unsaved::lock_disk`].
    pub(super) signed_out: AtomicBool,
    /// Loads the shell draws from that have not ended (see [`Core::pending_loads`]). Not part
    /// of the view: counting one publishes nothing.
    pub(super) pending_loads: AtomicU32,
    /// The commands sent that the main window's `nav_seq` counts.
    navigations: AtomicU64,
    /// [`ViewState::recordings_sent`]. Here, not in the model: a core with no session or
    /// signed out answers too. A leaf lock.
    pub(super) recordings_sent: Mutex<SeqList<RecordingOutcome>>,
    /// Behind [`Core::bell`]; unset without a session.
    pub(super) bells: OnceLock<Box<sidebar_filter::Bells>>,
}

impl Shared {
    /// Marks the team signed out once no draft or media write is running; none starts after.
    pub(super) fn sign_out(&self) {
        let _disk = self.unsaved.lock_disk();
        self.signed_out.store(true, Ordering::SeqCst);
        self.media.close();
        self.notices.lock().unwrap().all();
    }

    /// Writes the unsaved drafts through a connection of its own (the core thread did not
    /// answer a flush).
    pub(super) fn write_unsaved(&self) -> usize {
        let disk = self.unsaved.lock_disk();
        if self.signed_out.load(Ordering::SeqCst) {
            return 0;
        }
        self.unsaved.write_direct(&disk)
    }

    pub(super) fn flushed(&self, ticket: u64) {
        let mut done = self.flushed.0.lock().unwrap();
        *done = (*done).max(ticket);
        self.flushed.1.notify_all();
    }

    pub(super) fn publish(&self, v: ViewState) {
        self.store_view(v);
        (self.on_change)();
    }

    /// Makes `v` the current view, without telling the UI.
    pub(super) fn store_view(&self, v: ViewState) {
        self.fill(&mut self.view.lock().unwrap(), v);
    }

    /// Publishes the shown view again with `change` made to it: for whoever has no model to
    /// build one from. No other view is stored in between.
    pub(super) fn republish(&self, change: impl FnOnce(&mut ViewState)) {
        {
            let mut view = self.view.lock().unwrap();
            let mut v = ViewState::clone(&view);
            change(&mut v);
            self.fill(&mut view, v);
        }
        (self.on_change)();
    }

    /// Stores `v` in the locked `view`. The recordings are read under that lock: else a list
    /// read earlier can be stored last and miss an answer.
    pub(super) fn fill(&self, view: &mut Arc<ViewState>, mut v: ViewState) {
        v.can_download = self.media.downloads.available();
        v.can_view_pdf = self.media.pdf.available;
        v.recordings_sent = self.recordings_sent.lock().unwrap().list();
        *view = Arc::new(v);
    }
}

/// Owns the sync thread. Dropping it stops the thread once in-flight calls end.
pub struct Core {
    pub(super) shared: Arc<Shared>,
    pub(super) tx: UnboundedSender<Command>,
}

impl Core {
    pub(super) fn new(
        mut first: ViewState,
        media: MediaOptions,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> (Core, UnboundedReceiver<Command>) {
        first.can_download = media.downloads.available();
        first.can_view_pdf = media.pdf.available;
        let (tx, rx) = unbounded_channel();
        #[cfg(feature = "test-support")]
        let wakes = Arc::new(AtomicU64::new(0));
        #[cfg(feature = "test-support")]
        let on_change = {
            let wakes = wakes.clone();
            move || {
                wakes.fetch_add(1, Ordering::SeqCst);
                on_change();
            }
        };
        let shared = Arc::new(Shared {
            view: Mutex::new(Arc::new(first)),
            on_change: Box::new(on_change),
            #[cfg(feature = "test-support")]
            wakes,
            #[cfg(feature = "test-support")]
            sent: AtomicU64::new(0),
            went_out: AtomicBool::new(false),
            media: MediaCache::new(media),
            flush_ticket: AtomicU64::new(0),
            flushed: (Mutex::new(0), Condvar::new()),
            unwritten: AtomicUsize::new(0),
            troubled: AtomicBool::new(false),
            #[cfg(feature = "test-support")]
            refuse: Mutex::default(),
            #[cfg(feature = "test-support")]
            quit_wait: Mutex::default(),
            notices: Default::default(),
            announcements: Mutex::default(),
            unsaved: Unsaved::default(),
            signed_out: AtomicBool::new(false),
            pending_loads: AtomicU32::new(0),
            navigations: AtomicU64::new(0),
            recordings_sent: Mutex::default(),
            bells: OnceLock::new(),
        });
        (Core { shared, tx }, rx)
    }

    /// How many loads the shell draws from have not ended: the channel facts, pins and
    /// bookmarks of the open conversation, the stars, the scheduled and Activity counts, the
    /// open itself and the mark as read that viewing it starts. A load that fails ends too. Zero once everything asked for arrived or
    /// failed (`--snap --settle` waits for it). Read without a publish.
    pub fn pending_loads(&self) -> u32 {
        self.shared.pending_loads.load(Ordering::SeqCst)
    }

    /// How many navigations were sent: [`ViewState::selected_by`] counts the same ones.
    pub fn navigations(&self) -> u64 {
        self.shared.navigations.load(Ordering::SeqCst)
    }

    /// The bell of any conversation, as the header's, without a publish; `None` without a
    /// session.
    pub fn bell(&self, channel: &str) -> Option<crate::ChannelBell> {
        self.shared.bells.get()?(channel)
    }

    /// The latest published state. Cheap: clones an `Arc`.
    pub fn view(&self) -> Arc<ViewState> {
        self.shared.view.lock().unwrap().clone()
    }

    /// The state of an image asked for with [`Command::LoadMedia`]; `None` when not asked
    /// for, or dropped from memory since (ask again).
    pub fn media(&self, key: &MediaKey) -> Option<MediaState> {
        self.shared.media.get(key)
    }

    /// [`Core::media`] for a draw of `key`: one still waiting to be fetched goes next, so what is
    /// on screen comes first.
    pub fn media_drawn(&self, key: &MediaKey) -> Option<MediaState> {
        self.shared.media.draw(key)
    }

    /// The UI could not decode the bytes of `key`: it counts as failed, and is asked for
    /// again only after the retry interval, like a failed fetch.
    pub fn media_decode_failed(&self, key: &MediaKey) {
        self.shared.media.decode_failed(key);
    }

    /// The UI decoded the bytes of `key`: a decode failure before it no longer counts.
    pub fn media_decoded(&self, key: &MediaKey) {
        self.shared.media.decoded(key);
    }

    /// Forgets the failed media at once, as a retry tick does when they are due. For tests.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn retry_media_failures(&self) {
        self.shared.media.retry_failed(std::time::Duration::ZERO);
    }

    /// Changes when failed media were forgotten: whatever drew a placeholder for one asks again
    /// only when drawn again.
    pub fn media_retries(&self) -> u64 {
        self.shared.media.retries()
    }

    /// Makes failed media due a retry. For tests.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn expire_media_failures(&self) {
        self.shared.media.expire_failures();
    }

    /// Waits until the core thread handled every command sent before this, and all it started
    /// ended or waits for a timer or a socket. A core without a session, or ended, is idle.
    /// Panics after `limit`. Only for a core on a thread of its own, not `start_in_runtime`.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn settle_for_test(&self, limit: Duration) {
        let (ticket, idle) = crate::idle::IdleTicket::new();
        // Not sent: the ticket is dropped, which answers it.
        let _ = self.tx.send(Command::Idle(ticket));
        let late = idle.recv_timeout(limit) == Err(std::sync::mpsc::RecvTimeoutError::Timeout);
        assert!(!late, "the core was still busy after {limit:?}");
    }

    /// How often the UI was woken so far. For tests.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn wakes(&self) -> u64 {
        self.shared.wakes.load(Ordering::SeqCst)
    }

    /// How many commands were sent so far, tickets left out. For tests.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn sent_count(&self) -> u64 {
        self.shared.sent.load(Ordering::SeqCst)
    }

    /// Drops the encoded bytes of `key`, as the memory cap would (tests).
    #[cfg(feature = "test-support")]
    pub fn forget_media(&self, key: &MediaKey) {
        self.shared.media.forget(key);
    }

    /// The media fetches waiting for a slot (tests).
    #[cfg(feature = "test-support")]
    pub fn media_waiting(&self) -> usize {
        self.shared.media.fetches_waiting()
    }

    /// The keys waiting for a fetch slot, the next one first (tests).
    #[cfg(feature = "test-support")]
    pub fn media_queue(&self) -> Vec<MediaKey> {
        self.shared.media.fetch_queue()
    }

    /// Takes every free fetch slot until the answer is dropped (tests).
    #[cfg(feature = "test-support")]
    pub fn hold_media_fetches(&self) -> Box<dyn std::any::Any + Send> {
        self.shared.media.hold_fetches()
    }

    /// Bumped each time an image finishes loading or fails.
    pub fn media_generation(&self) -> u64 {
        self.shared.media.generation()
    }

    /// The notifications raised since the last call, oldest first. Call it on every wake.
    pub fn take_notifications(&self) -> Vec<Notification> {
        self.shared.notices.lock().unwrap().take()
    }

    /// Whether a message you wrote here went out since the last call. Call it on every wake.
    pub fn take_went_out(&self) -> bool {
        self.shared.went_out.swap(false, Ordering::SeqCst)
    }

    /// The ids ([`Notification::id`]) of posted notifications to take back: read, deleted or
    /// signed out. Call it on every wake, after posting.
    pub fn take_withdrawn(&self) -> Vec<String> {
        self.shared.notices.lock().unwrap().take_withdrawn()
    }

    /// What arrived on screen since the last call, to say aloud: the message, or how many.
    /// Call it on every wake.
    pub fn take_announcement(&self) -> Option<String> {
        self.shared.announcements.lock().unwrap().take()
    }

    /// What to say for a send that failed since the last call, if one did.
    pub fn take_send_failure(&self) -> Option<&'static str> {
        let mut waiting = self.shared.announcements.lock().unwrap();
        waiting.take_send_failure().then_some(crate::SEND_FAILED)
    }

    /// What to say for a send with files that went since the last call, if one did.
    pub fn take_files_sent(&self) -> Option<&'static str> {
        let mut waiting = self.shared.announcements.lock().unwrap();
        waiting
            .take_files_sent()
            .map(crate::a11y::said::files_sent_said)
    }

    /// The chosen download folder changed: publishes [`ViewState::can_download`] anew.
    pub fn downloads_folder_changed(&self) {
        self.shared.republish(|_| {});
    }

    pub fn send(&self, cmd: Command) {
        self.send_in(&Win::Main, cmd);
    }

    /// Sends `cmd` for the conversation `win` shows. One that goes to another conversation, or
    /// is not about one, is the main window's all the same.
    pub fn send_in(&self, win: &Win, cmd: Command) {
        let cmd = match &cmd {
            Command::KeepEdit {
                channel,
                ts,
                in_thread,
                doc,
            } => crate::kept_edits::as_draft(channel, ts, *in_thread, doc.as_ref()),
            _ => cmd,
        };
        let unsaved = &self.shared.unsaved;
        match &cmd {
            Command::SaveDraft { key, text } => unsaved.edited(key, text),
            // The text on its way out of the box counts as unsaved until the swap lands.
            Command::Drafts(DraftsCommand::Saved(SavedDraftCommand::Swap {
                key, text, ..
            })) if !text.trim().is_empty() => unsaved.sending(key, text.clone()),
            Command::Drafts(DraftsCommand::Saved(SavedDraftCommand::Reverted { key, text })) => {
                unsaved.taken(key, text)
            }
            Command::Send {
                channel,
                thread_ts,
                text,
                ..
            } => unsaved.sending(&composer_key(channel, thread_ts.as_deref()), text.clone()),
            Command::SendDoc {
                conversation,
                thread,
                doc,
                ..
            } => unsaved.sending(
                &composer_key(conversation, thread.as_deref()),
                doc.to_draft(),
            ),
            Command::SendRecording { key, doc, .. } if !doc.is_empty() => {
                unsaved.sending(key, doc.to_draft())
            }
            Command::OpenDmAndSendDoc { users, doc } | Command::KeepNewMessage { users, doc } => {
                if let Some(value) = crate::unsent::message_value(users, doc) {
                    unsaved.sending_new_message(value)
                }
            }
            _ => {}
        }
        // The ask is recorded here, not when the sync thread reaches it, so the UI never sees
        // "not asked" for a key it just asked for. Loading, ready or recently failed: nothing to do.
        if let Command::LoadMedia(key) = &cmd
            && !self.shared.media.begin(key)
        {
            return;
        }
        #[cfg(feature = "test-support")]
        self.shared.sent.fetch_add(1, Ordering::SeqCst);
        // Fails only once the sync thread is gone: only a recording still wants an answer.
        let cmd = win.address(cmd);
        let beside = matches!(cmd, Command::Window(WindowCommand::In(..)));
        if !beside && link_open::navigates(&cmd) {
            self.shared.navigations.fetch_add(1, Ordering::SeqCst);
        }
        if let Err(unsent) = self.tx.send(cmd) {
            recording::refuse_signed_out(&self.shared, unsent.0);
        }
    }

    /// The app handled every [`ViewState::recordings_sent`] up to `seq`: they are dropped from
    /// the views to come.
    pub fn recordings_seen(&self, seq: u64) {
        let mut outcomes = self.shared.recordings_sent.lock().unwrap();
        outcomes.retain(|o| o.seq > seq);
    }

    /// Writes the drafts still waiting out their delay, after every command sent before it, and
    /// deletes the refused-share files left in the strips (see [`Command::FlushDrafts`]).
    /// Blocks until done (for quit): a second for the core thread, then, when it has not
    /// answered (busy or gone), the drafts it has not written go to the cache file directly.
    /// Must not run on the core's own runtime.
    pub fn flush_drafts(&self) {
        self.flush_drafts_within(FLUSH_WAIT);
    }

    /// [`Core::flush_drafts`] with the wait for the core thread given. True when it answered
    /// in that time, which tests cannot tell from the drafts on disk.
    #[doc(hidden)]
    pub fn flush_drafts_within(&self, wait: Duration) -> bool {
        self.flush_within(wait).0
    }

    /// [`Core::flush_drafts`] for several cores. They work at the same time, so all together
    /// wait as long as one. `quit`: the read marks due are sent too, as if the user left what
    /// is on screen; one that gets no answer in half the wait is lost.
    pub fn flush_all<'a>(cores: impl Iterator<Item = &'a Core>, quit: bool) {
        let started = Instant::now();
        let flushes: Vec<_> = cores.map(|c| (c, c.begin_flush(quit))).collect();
        for (core, ticket) in flushes {
            let wait = if quit { core.quit_wait() } else { FLUSH_WAIT };
            core.end_flush(ticket, wait.saturating_sub(started.elapsed()));
        }
    }

    /// Whether the core thread answered, and the texts a full disk left when it did not.
    pub(super) fn flush_within(&self, wait: Duration) -> (bool, usize) {
        self.end_flush(self.begin_flush(false), wait)
    }

    /// Asks the core thread for a flush: the ticket to wait for, `None` when it is gone.
    fn begin_flush(&self, quit: bool) -> Option<u64> {
        let ticket = self.shared.flush_ticket.fetch_add(1, Ordering::SeqCst) + 1;
        let flush = Command::FlushDrafts(FlushTicket { ticket, quit });
        self.tx.send(flush).is_ok().then_some(ticket)
    }

    /// Waits for what [`Core::begin_flush`] started, as [`Core::flush_within`] says.
    fn end_flush(&self, ticket: Option<u64>, wait: Duration) -> (bool, usize) {
        let answered = ticket.is_some_and(|ticket| {
            let (done, cv) = &self.shared.flushed;
            let guard = done.lock().unwrap();
            let (done, _) = cv.wait_timeout_while(guard, wait, |d| *d < ticket).unwrap();
            *done >= ticket
        });
        let left = if answered {
            0
        } else {
            self.shared.write_unsaved()
        };
        (answered, left)
    }
}
