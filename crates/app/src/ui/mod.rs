//! The window: workspace rail, sidebar and message pane. Draws `slack-core` view data.

mod avatar;
mod clickable;
mod composer;
mod emoji_picker;
mod files;
mod icons;
mod jump;
mod media;
mod message_actions;
mod messages;
mod modal;
pub mod motion;
mod prefs;
mod quick_switcher;
mod rail;
mod reactions;
mod search;
mod sidebar;
mod signin;
mod switcher;
pub mod theme;
mod thread;
mod workspace_menu;

use crate::notify::{NoopNotifier, Notifier};
use crate::startup::RunMode;
use rune::{
    AppHandle, Cx, El, Image, ImageCache, Key, KeyEvent, Mods, TextEdit, Tx, Waker, col, row,
};
use rune_kit::Kit;
use rune_kit::root;
use rune_kit::shell::{PaneState, SplitView};
use slack_auth::{SessionStore, data_dir};
use slack_core::{
    Command, Core, MediaKey, MediaState, MessageRow, RailKey, RailPolicy, SendState, Settings,
    Source, Status, ThreadView, ViewState, active_after_remove, composer_key, edit_changed,
    encode_outgoing, rail_policy, rail_target, signed_in_count,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::Arc;
use theme::{TITLE_BAR_H, Theme};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Signin {
    Idle,
    Running,
    Cancelled,
    Failed(String),
}

/// Which message list a row, an edit or a menu belongs to. The root of an open thread is in both
/// lists, so each one scopes its element keys and its edit state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    Channel,
    Thread,
}

impl Pane {
    /// Prefix of the element keys of this pane's rows and composer.
    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Pane::Channel => "",
            Pane::Thread => "thread-",
        }
    }
}

/// One signed-in workspace: its `Core` and everything the UI keeps for it.
pub(crate) struct Workspace {
    core: Core,
    ui: WsUi,
}

impl Deref for Workspace {
    type Target = WsUi;
    fn deref(&self) -> &WsUi {
        &self.ui
    }
}

impl DerefMut for Workspace {
    fn deref_mut(&mut self) -> &mut WsUi {
        &mut self.ui
    }
}

/// The UI state of one workspace. [`State`] derefs to the active one (or an empty one while there
/// is none), so code about "the open conversation" reads `self.view`, `self.composers` and so on.
pub struct WsUi {
    /// The last view published by the workspace's core: rows borrow from it while the UI draws.
    view: Arc<ViewState>,
    /// Composer text per conversation id: app UI state, kept while the app runs.
    composers: HashMap<String, TextEdit>,
    /// The message being edited in place (D16).
    editing: Option<Editing>,
    /// The message with keyboard focus: `(pane, composer id of the pane's conversation, ts)`.
    /// See [`State::focused_message`].
    msg_focus: Option<(Pane, String, String)>,
    /// The emoji picker, while one is open.
    picker: Option<emoji_picker::Picker>,
    /// The message whose More menu is open.
    menu: Option<(Pane, String)>,
    /// The message the delete confirm asks about: `(list, channel, ts)`.
    confirm_delete: Option<(Pane, String, String)>,
    /// The thread pane: right of the channel, opens with the thread and closes with it.
    thread_pane: PaneState,
    /// The thread that just closed, drawn while the pane closes.
    thread_closing: Option<ThreadView>,
    /// The "Also send" checkbox of the reply composer.
    thread_broadcast: bool,
    /// Whether the message list shows its bottom, as the list last reported it.
    at_bottom: Option<bool>,
    /// What the open conversation was last told: `Some(ts)` for viewing the latest, `None` for
    /// away from it. Each is sent on a change only.
    reported: Option<(String, Option<String>)>,
    /// The message list is within one screen of its top.
    near_top: bool,
    /// The row count an older page was last asked for: one request per page.
    older_asked: Option<usize>,
    /// Avatars and previews: key to decoded image. Per workspace, so keys of two teams never mix.
    media: media::Media,
    /// The Cmd+K switcher, while open.
    jump: Option<quick_switcher::Jump>,
    /// The title bar search field and the paging of its results.
    search: search::SearchUi,
    /// The jump to a message: its flash and the newer page asked.
    flash: jump::Flash,
}

impl WsUi {
    fn new(cache: media::SharedCache) -> WsUi {
        WsUi {
            view: Arc::new(ViewState::default()),
            composers: HashMap::new(),
            editing: None,
            msg_focus: None,
            picker: None,
            menu: None,
            confirm_delete: None,
            // Closed until a thread opens. Dragging stops at the limits; the edge snaps to the
            // default (`thread_width_changed`).
            thread_pane: PaneState::new(theme::THREAD_W)
                .range(theme::THREAD_MIN_W, theme::THREAD_MAX_W)
                .auto_collapse(false)
                .collapsed(),
            thread_closing: None,
            thread_broadcast: false,
            at_bottom: None,
            reported: None,
            near_top: false,
            older_asked: None,
            media: media::Media::new(cache),
            jump: None,
            search: search::SearchUi::new(),
            flash: jump::Flash::default(),
        }
    }
}

pub struct State {
    /// Every signed-in workspace, in the order of `sessions.json`; only `active` is drawn.
    workspaces: Vec<Workspace>,
    active: usize,
    /// Stands in for the active workspace while there is none (the sign-in screen).
    idle: WsUi,
    /// The decoder cache all workspaces share.
    image_cache: media::SharedCache,
    /// The demo: no account behind it, so nothing is added, saved or signed out for real.
    demo: bool,
    /// The workspace menu of the active tile is open.
    ws_menu: bool,
    /// The team the sign-out confirm asks about.
    confirm_sign_out: Option<String>,
    /// `None` in headless tests: nothing wakes the UI, the test refreshes by hand.
    app: Option<AppHandle<State>>,
    sidebar: PaneState,
    signin: Signin,
    /// A helper run from the main view failed or was cancelled: a banner says so until dismissed.
    signin_failed: bool,
    /// Every command sent to `Core`, when a test asked for the record.
    sent: Option<Vec<Command>>,
    /// The `LoadMedia` keys sent, in order, when a test asked for the record (the view builds
    /// from `&State`, so these cannot go through `command`).
    media_sent: RefCell<Option<Vec<MediaKey>>>,
    /// The read-position reports (`ViewedLatest`, `ScrolledAway`), kept apart so a test of
    /// something else is not bothered by the list's own reports.
    sent_reads: Vec<Command>,
    /// The `Typing` frames, kept apart for the same reason: every edit sends one.
    sent_typing: Vec<Command>,
    /// The `WindowFocus` values sent per workspace team, when a test asked for the record.
    focus_sent: RefCell<Option<Vec<(String, bool)>>>,
    /// The window is the active one. Rune reports changes; until it does, it counts as focused.
    window_focused: bool,
    /// A hidden workspace is taking a view: it reports no read position.
    taking_hidden: bool,
    /// The Cmd+, Preferences, while open.
    prefs: Option<prefs::Prefs>,
    /// Zoom and theme: defaults until `launch` loads the file.
    settings: Settings,
    /// Where `settings` are saved; `None` in the demo, snaps and tests.
    settings_dir: Option<PathBuf>,
    /// The `SaveDraft` commands sent, when a test asked for the record.
    sent_drafts: Vec<Command>,
    /// Where `Core`'s notifications go: a no-op until the app installs the real one.
    notifier: Arc<dyn Notifier>,
}

impl Deref for State {
    type Target = WsUi;
    fn deref(&self) -> &WsUi {
        self.workspaces
            .get(self.active)
            .map_or(&self.idle, |w| &w.ui)
    }
}

impl DerefMut for State {
    fn deref_mut(&mut self) -> &mut WsUi {
        match self.workspaces.get_mut(self.active) {
            Some(w) => &mut w.ui,
            None => &mut self.idle,
        }
    }
}

/// The inline edit field of one message.
struct Editing {
    pane: Pane,
    ts: String,
    /// The message's raw text: saving the field unchanged sends nothing.
    original: String,
    edit: TextEdit,
}

impl State {
    /// `source` is `None` when there is no session: the sign-in screen shows.
    pub fn new(app: Option<AppHandle<State>>, source: Option<Source>, tz: chrono_tz::Tz) -> State {
        State::with_downloads(app, source, tz, None)
    }

    /// As [`State::new`]; `downloads` is where the demo saves files (`None`: Download is
    /// disabled). A session uses the user's Downloads folder.
    pub fn with_downloads(
        app: Option<AppHandle<State>>,
        source: Option<Source>,
        tz: chrono_tz::Tz,
        downloads: Option<PathBuf>,
    ) -> State {
        let image_cache = media::SharedCache::default();
        let mut s = State {
            workspaces: Vec::new(),
            active: 0,
            idle: WsUi::new(image_cache.clone()),
            image_cache,
            demo: false,
            ws_menu: false,
            confirm_sign_out: None,
            app,
            // Dragging stops at the minimum: a sidebar dragged shut had no way back.
            sidebar: PaneState::new(theme::SIDEBAR_W)
                .range(theme::SIDEBAR_MIN_W, theme::SIDEBAR_MAX_W)
                .auto_collapse(false),
            signin: Signin::Idle,
            signin_failed: false,
            sent: None,
            media_sent: RefCell::new(None),
            sent_reads: Vec::new(),
            sent_typing: Vec::new(),
            focus_sent: RefCell::new(None),
            window_focused: true,
            taking_hidden: false,
            prefs: None,
            settings: Settings::default(),
            settings_dir: None,
            sent_drafts: Vec::new(),
            notifier: Arc::new(NoopNotifier),
        };
        if let Some(source) = source {
            s.start_core(source, tz, downloads);
        }
        s
    }

    /// The demo: both demo workspaces, the main one active. `downloads` as in
    /// [`State::with_downloads`].
    pub fn demo(
        app: Option<AppHandle<State>>,
        live: bool,
        tz: chrono_tz::Tz,
        downloads: Option<PathBuf>,
    ) -> State {
        let mut s = State::new(app, None, tz);
        s.demo = true;
        let cores = Core::demo_workspaces(live, tz, downloads, s.wake());
        s.add_cores(cores, None);
        s
    }

    /// The signed-in start: returns at once in the loading state. One workspace per team in
    /// `sessions.json`; reading each secret (which may wait on a Keychain prompt) and the cache
    /// run on that `Core`'s thread. With no session the sign-in screen shows. The workspace of
    /// the saved `active_team` is the active one, else the first.
    pub fn launch(
        app: Option<AppHandle<State>>,
        data_dir: PathBuf,
        sessions: impl SessionStore + Clone + Send + 'static,
        tz: chrono_tz::Tz,
    ) -> State {
        let mut s = State::new(app, None, tz);
        // Only a real-account run gets here: a headless run is demo only (`startup::run_mode`),
        // so it never reads the saved settings.
        s.settings = Settings::load(&data_dir);
        s.settings_dir = Some(data_dir.clone());
        let cores = Core::launch_all(data_dir, sessions, tz, downloads_dir(), s.wake());
        let active = s.settings.active_team.clone();
        s.add_cores(cores, active.as_deref());
        s
    }

    /// Starts `Core`, which wakes the UI after each publish. The workspace is appended, or
    /// replaces the one of the same team, and becomes the active one.
    fn start_core(&mut self, source: Source, tz: chrono_tz::Tz, demo_downloads: Option<PathBuf>) {
        self.demo |= matches!(source, Source::Demo { .. });
        let dir = match (&source, data_dir()) {
            (Source::Demo { .. }, _) => PathBuf::new(),
            (_, Ok(d)) => d,
            (_, Err(_)) => {
                self.signin = Signin::Failed(signin::FAILED_TEXT.to_string());
                return;
            }
        };
        let downloads = match source {
            Source::Demo { .. } => demo_downloads,
            _ => downloads_dir(),
        };
        let core = Core::start(dir, source, tz, downloads, self.wake());
        let team = core.view().team_id.clone();
        self.active = self.add_or_replace_core(core, &team);
        self.sync_focus();
    }

    /// Adds `cores` and makes the one of `preferred` (a team id) active, else the first.
    fn add_cores(&mut self, cores: Vec<Core>, preferred: Option<&str>) {
        let first = self.workspaces.len();
        for core in cores {
            self.add_core(core);
        }
        let pick = self.workspaces[first..]
            .iter()
            .position(|w| Some(w.view.team_id.as_str()) == preferred)
            .unwrap_or(0);
        self.active = first + pick;
        self.sync_focus();
    }

    /// Appends `core` as a workspace; returns its index.
    fn add_core(&mut self, core: Core) -> usize {
        self.put_core(core, None)
    }

    /// Takes `core` in place of the workspace of `team` (same rail position), else appends it;
    /// returns its index.
    fn add_or_replace_core(&mut self, core: Core, team: &str) -> usize {
        let at = (!team.is_empty())
            .then(|| self.workspaces.iter().position(|w| w.view.team_id == team))
            .flatten();
        if at.is_some() {
            self.ws_menu = false;
            self.confirm_sign_out = None;
        }
        self.put_core(core, at)
    }

    fn put_core(&mut self, core: Core, at: Option<usize>) -> usize {
        self.prefs = None;
        let view = core.view();
        let ws = Workspace {
            core,
            ui: WsUi::new(self.image_cache.clone()),
        };
        let i = match at {
            Some(i) => {
                self.workspaces[i] = ws;
                i
            }
            None => {
                self.workspaces.push(ws);
                self.workspaces.len() - 1
            }
        };
        self.take_view_at(i, view);
        i
    }

    /// Runs `f` with workspace `i` as the active one, then restores.
    fn at<R>(&mut self, i: usize, f: impl FnOnce(&mut State) -> R) -> R {
        let before = std::mem::replace(&mut self.active, i);
        let out = f(self);
        self.active = before;
        out
    }

    /// Takes a view published by workspace `i`, drawn or not.
    fn take_view_at(&mut self, i: usize, view: Arc<ViewState>) {
        // The Preferences are the app's, not this workspace's.
        let hidden = i != self.active;
        let prefs = hidden.then(|| self.prefs.take());
        self.taking_hidden = hidden;
        self.at(i, |s| s.take_view(view));
        self.taking_hidden = false;
        if let Some(p) = prefs {
            self.prefs = p;
        }
    }

    /// The active workspace.
    fn ws(&self) -> Option<&Workspace> {
        self.workspaces.get(self.active)
    }

    /// What the rail does with the workspaces' statuses (`slack_core::rail_policy`).
    fn rail_policy(&self) -> RailPolicy {
        let statuses: Vec<Status> = self
            .workspaces
            .iter()
            .map(|w| w.view.status.clone())
            .collect();
        rail_policy(&statuses)
    }

    /// Takes a published view. A conversation that just opened gets its composer focused (D18).
    fn take_view(&mut self, view: Arc<ViewState>) {
        // The sign-in screen takes over: nothing of the old workspace stays open behind it.
        if matches!(view.status, Status::SignedOut { .. } | Status::NoSession) {
            self.jump = None;
            self.prefs = None;
        }
        if view.selected != self.view.selected {
            // An edit, menu or confirm belongs to the conversation it was opened in.
            self.editing = None;
            self.msg_focus = None;
            self.menu = None;
            self.picker = None;
            self.confirm_delete = None;
            // The list is a new one: it reports again.
            self.at_bottom = None;
            self.reported = None;
            self.near_top = false;
            self.older_asked = None;
            if let Some(id) = &view.selected {
                self.composer_with(id, &view.drafts).focused = true;
            }
        }
        // Older rows arrived above: the list keeps the same message in place, so it is no longer
        // near the top, whatever it last reported (it reports again only on a change).
        if self.view.messages.first().map(|m| &m.ts) != view.messages.first().map(|m| &m.ts)
            && self.view.selected == view.selected
        {
            self.near_top = false;
        }
        self.track_thread(&view);
        self.drop_stale(&view);
        self.flash_view_taken(&view);
        self.view = view;
        self.report_read();
        self.load_older_if_needed();
        self.search_view_taken();
    }

    /// An edit, menu, picker or confirm whose message left the rows (a delete by someone else)
    /// closes with it, so Esc belongs to the list again.
    fn drop_stale(&mut self, next: &ViewState) {
        let gone = |pane: Pane, ts: &str| {
            pane_info(next, pane).is_none_or(|p| !p.rows.iter().any(|m| m.ts == ts))
        };
        self.editing.take_if(|e| gone(e.pane, &e.ts));
        // The focused message was deleted: the focus goes back to its composer.
        if let Some(pane) = self
            .msg_focus
            .as_ref()
            .filter(|f| gone(f.0, &f.2))
            .map(|f| f.0)
        {
            self.focus_composer(pane);
        }
        self.menu.take_if(|m| gone(m.0, &m.1));
        self.picker
            .take_if(|p| p.message().is_some_and(|(pane, ts)| gone(pane, ts)));
        self.confirm_delete.take_if(|c| gone(c.0, &c.2));
    }

    /// The thread pane follows the view's thread: it opens with one and closes without. A thread
    /// that opens gets its reply composer focused; one that closes is drawn while the pane closes.
    fn track_thread(&mut self, next: &ViewState) {
        let id = |v: &ViewState| {
            v.thread
                .as_ref()
                .map(|t| (t.channel.clone(), t.root_ts.clone()))
        };
        if id(next) != id(&self.view) {
            // A picker in the old thread goes with it (its messages: `drop_stale`).
            if self
                .picker
                .as_ref()
                .is_some_and(|p| p.pane() == Pane::Thread)
            {
                self.picker = None;
            }
            self.thread_broadcast = false;
            self.msg_focus = None;
            self.thread_closing = if next.thread.is_none() {
                self.view.thread.clone()
            } else {
                None
            };
            if let Some((channel, root)) = id(&self.view) {
                self.composer_mut(&composer_key(&channel, Some(&root)))
                    .focused = false;
            }
            if let Some((channel, root)) = id(next) {
                self.composer_with(&channel, &next.drafts).focused = false;
                self.composer_with(&composer_key(&channel, Some(&root)), &next.drafts)
                    .focused = true;
            } else if let Some(channel) = next
                .selected
                .as_ref()
                .filter(|c| Some(*c) == self.view.selected.as_ref())
            {
                self.composer_with(channel, &next.drafts).focused = true;
            }
        }
        self.thread_pane.set_open(next.thread.is_some());
    }

    /// The list reached or left its bottom.
    fn list_at_bottom(&mut self, at: bool) {
        self.at_bottom = Some(at);
        self.report_read();
    }

    /// The list came within, or left, one screen of its top.
    fn list_near_top(&mut self, near: bool) {
        // A jump scrolls the list to its row first: the offset it mounts at is not the user's.
        let near = near && !self.flash_centring();
        self.near_top = near;
        if !near {
            self.older_asked = None;
        }
        self.load_older_if_needed();
    }

    fn window_focus(&mut self, focused: bool) {
        self.window_focused = focused;
        self.sync_focus();
        self.report_read();
    }

    /// Tells every core whether the window shows it: only the active workspace's core counts as
    /// focused, so a hidden workspace's open conversation still notifies.
    fn sync_focus(&self) {
        for (i, w) in self.workspaces.iter().enumerate() {
            let shown = self.window_focused && i == self.active;
            if let Some(sent) = self.focus_sent.borrow_mut().as_mut() {
                sent.push((w.view.team_id.clone(), shown));
            }
            w.core.send(Command::WindowFocus(shown));
        }
    }

    /// Makes workspace `i` the active one. The old one reports its list scrolled away, so it
    /// marks nothing read while hidden; the new one reports its list again.
    fn set_active(&mut self, i: usize) {
        if i >= self.workspaces.len() || i == self.active {
            return;
        }
        if let Some(channel) = self.view.selected.clone() {
            let state = (channel.clone(), None);
            if self.reported.as_ref() != Some(&state) {
                self.reported = Some(state);
                self.command(Command::ScrolledAway { channel });
            }
        }
        self.active = i;
        self.ws_menu = false;
        self.confirm_sign_out = None;
        self.sync_focus();
        self.report_read();
        self.save_active_team();
    }

    /// Remembers the active workspace for the next start (a real account only).
    fn save_active_team(&mut self) {
        if let Some(team) = self.ws().map(|w| w.view.team_id.clone()) {
            self.change_settings(|s| s.active_team = Some(team));
        }
    }

    /// A press on tile `i`: another workspace becomes active, the active one opens its menu.
    fn tile_pressed(&mut self, i: usize) {
        if i == self.active {
            self.msg_focus = None;
            self.ws_menu = true;
        } else {
            self.set_active(i);
        }
    }

    /// A rail key (Cmd+1..9, Ctrl+Tab, Ctrl+Shift+Tab) switches workspace.
    fn rail_key(&mut self, key: RailKey) -> bool {
        match rail_target(self.active, self.workspaces.len(), key) {
            Some(i) => {
                self.set_active(i);
                true
            }
            None => false,
        }
    }

    /// Takes workspace `i` off the rail. The active one passing on makes the next (the one now at
    /// its index, else the last) active and gives it the focus and read report.
    fn remove_workspace(&mut self, i: usize) {
        self.workspaces.remove(i);
        self.ws_menu = false;
        self.confirm_sign_out = None;
        let was_active = i == self.active;
        self.active = active_after_remove(self.active, i, self.workspaces.len());
        if was_active {
            self.sync_focus();
            self.report_read();
        }
        self.save_active_team();
    }

    /// Takes the workspaces off the rail that the policy drops (no saved session while another
    /// exists, or the user signed out), last first so the indices stay valid.
    fn apply_rail_policy(&mut self) {
        for i in self.rail_policy().remove.into_iter().rev() {
            self.remove_workspace(i);
        }
    }

    /// The sign-in screen shows: no workspace, or the only one has no session.
    fn shows_signin(&self) -> bool {
        self.rail_policy().show_signin
    }

    /// Starts a workspace for a session saved in `sessions`, replacing one of the same team, and
    /// makes it the active one. It starts through `Core::launch_team`, so signing out later
    /// deletes its cache and session.
    pub fn add_session(
        &mut self,
        team: &str,
        data_dir: PathBuf,
        sessions: impl SessionStore + Send + 'static,
        tz: chrono_tz::Tz,
    ) {
        let core = Core::launch_team(
            data_dir,
            team.to_string(),
            sessions,
            tz,
            downloads_dir(),
            self.wake(),
        );
        let i = self.add_or_replace_core(core, team);
        if i == self.active {
            self.sync_focus();
            self.report_read();
            self.save_active_team();
        } else {
            self.set_active(i);
        }
    }

    /// Asks to sign out of the active workspace: the menu gives way to the confirm.
    fn ask_sign_out(&mut self, tx: &mut Tx) {
        self.ws_menu = false;
        self.confirm_sign_out = self.ws().map(|w| w.view.team_id.clone());
        tx.focus(modal::SIGN_OUT_KEY, true);
    }

    /// The name of the workspace the sign-out confirm asks about.
    fn sign_out_name(&self) -> Option<String> {
        let team = self.confirm_sign_out.as_ref()?;
        let w = self.workspaces.iter().find(|w| &w.view.team_id == team)?;
        Some(w.view.workspace_name.clone())
    }

    fn cancel_sign_out(&mut self) {
        self.confirm_sign_out = None;
    }

    /// Signs out for good: the core forgets the session, then reports `SignedOut { by_user }`,
    /// which takes the tile off.
    fn sign_out_confirmed(&mut self) {
        // Only the active workspace is ever asked about (`set_active` closes the confirm).
        if self.confirm_sign_out.take().is_some() {
            self.command(Command::SignOut);
        }
    }

    /// Your avatar and presence at the bottom of the rail.
    fn self_tile(&self) -> rail::SelfTile {
        rail::SelfTile {
            avatar: self.view.self_avatar.as_ref().and_then(|k| self.image(k)),
            presence: self.view.self_presence,
        }
    }

    /// What every tile draws, in rail order.
    fn tiles(&self) -> Vec<rail::TileData> {
        (0..self.workspaces.len())
            .map(|i| {
                let v = &self.workspaces[i].view;
                let icon = v.workspace_icon.as_ref().and_then(|k| self.image_in(i, k));
                rail::TileData::new(v, icon, i == self.active)
            })
            .collect()
    }

    /// Whether the "+" works: not in the demo, under Claude Code or while the helper runs.
    fn can_add_workspace(&self) -> bool {
        let agent = std::env::var_os("CLAUDECODE").is_some();
        !self.demo && !agent && self.signin != Signin::Running
    }

    /// Whether the sign-in helper is running. For tests.
    #[cfg(feature = "test-support")]
    pub fn signing_in(&self) -> bool {
        self.signin == Signin::Running
    }

    /// Where notifications go from now on.
    pub fn set_notifier(&mut self, notifier: Arc<dyn Notifier>) {
        self.notifier = notifier;
    }

    /// A notification was clicked: open its conversation, and its thread when it has one. The
    /// caller brings the window forward.
    pub fn notification_clicked(&mut self, channel: &str, thread_ts: Option<&str>) {
        self.jump = None;
        self.command(Command::OpenChannel(channel.to_string()));
        if let Some(ts) = thread_ts {
            self.command(Command::OpenThread {
                channel: channel.to_string(),
                ts: ts.to_string(),
            });
        }
    }

    /// As [`State::notification_clicked`] for a notification of workspace `team`: it becomes the
    /// active one first.
    pub fn notification_clicked_in(&mut self, team: &str, channel: &str, thread_ts: Option<&str>) {
        // A team that is no longer a workspace has nothing to open.
        let Some(i) = self.workspaces.iter().position(|w| w.view.team_id == team) else {
            return;
        };
        self.set_active(i);
        self.notification_clicked(channel, thread_ts);
    }

    /// Posts what every workspace's `Core` raised since the last wake.
    fn post_notifications(&self) {
        let statuses: Vec<Status> = self
            .workspaces
            .iter()
            .map(|w| w.view.status.clone())
            .collect();
        let count = signed_in_count(&statuses);
        for w in &self.workspaces {
            for n in w.core.take_notifications() {
                self.notifier
                    .post(&n.named_for(&w.view.workspace_name, count));
            }
        }
    }

    /// Tells `Core` whether the open conversation shows its newest message: only when that
    /// changes, and never "viewing" while the window is not focused (D9).
    fn report_read(&mut self) {
        if self.taking_hidden {
            return;
        }
        let (Some(channel), Some(at)) = (self.view.selected.clone(), self.at_bottom) else {
            return;
        };
        let latest = self
            .view
            .messages
            .iter()
            .rev()
            .find(|m| m.send_state == SendState::Sent)
            .map(|m| m.ts.clone());
        let viewing = at && self.window_focused;
        if viewing && latest.is_none() {
            return;
        }
        let state = (channel.clone(), viewing.then_some(latest).flatten());
        if self.reported.as_ref() == Some(&state) {
            return;
        }
        self.reported = Some(state);
        self.command(if viewing {
            Command::ViewedLatest { channel }
        } else {
            Command::ScrolledAway { channel }
        });
    }

    /// Near the top with older messages out there: asks for the page, once per row count (D20).
    fn load_older_if_needed(&mut self) {
        let rows = self.view.messages.len();
        if self.near_top && self.view.has_older && self.older_asked != Some(rows) {
            self.older_asked = Some(rows);
            self.command(Command::LoadOlder);
        }
    }

    /// Esc outside a field with text and with nothing open: marks the conversation read.
    fn mark_read_on_esc(&mut self) -> bool {
        let Some(channel) = self.view.selected.clone() else {
            return false;
        };
        let thread = self
            .view
            .thread
            .as_ref()
            .map(|t| composer_key(&t.channel, Some(&t.root_ts)));
        let typing = [Some(channel.clone()), thread].iter().flatten().any(|id| {
            self.composers
                .get(id)
                .is_some_and(|c| c.focused && !c.text.is_empty())
        });
        if typing || self.editing.is_some() || self.overlay_open() {
            return false;
        }
        self.command(Command::MarkRead { channel });
        true
    }

    /// Wakes the UI through `AppHandle` (callable from any thread) to take `Core`'s latest view.
    fn wake(&self) -> impl Fn() + Clone + Send + Sync + 'static {
        let app = self.app.clone();
        move || {
            if let Some(app) = &app {
                app.update(|s, tx| {
                    let before = std::mem::discriminant(&s.view.status);
                    s.refresh();
                    // Data arrives unprompted and would land at once. A change of status
                    // (loading to ready, offline, error) is a swap: let it fade through,
                    // unless it lands while the window is still appearing.
                    if std::mem::discriminant(&s.view.status) != before && status_fades(tx) {
                        tx.animated();
                    }
                });
            }
        }
    }

    /// Takes the latest published view from `Core`.
    pub fn refresh(&mut self) {
        for i in 0..self.workspaces.len() {
            let view = self.workspaces[i].core.view();
            self.take_view_at(i, view);
            let w = &self.workspaces[i];
            w.media.refresh(&w.core);
        }
        self.apply_rail_policy();
        self.post_notifications();
    }

    /// `AppSpec.setup`: a finished decode wakes the app and rebuilds the view, which then draws
    /// the image instead of its placeholder.
    pub fn setup(&mut self, waker: Waker) {
        let wake = self.wake();
        self.set_image_cache(ImageCache::new(Arc::new(move || {
            waker();
            wake();
        })));
    }

    /// The cache avatars and previews decode in. Tests make their own: a headless run has no waker.
    #[doc(hidden)]
    pub fn set_image_cache(&mut self, cache: ImageCache) {
        self.media.set_cache(cache);
        for w in &self.workspaces {
            w.media.cache_changed();
        }
        self.idle.media.cache_changed();
        self.refresh();
    }

    /// The decoded image of `key`; asks core for it the first time.
    fn image(&self, key: &MediaKey) -> Option<Image> {
        self.image_in(self.active, key)
    }

    /// As [`State::image`] for workspace `i`'s images, drawn or not (the rail's icons).
    fn image_in(&self, i: usize, key: &MediaKey) -> Option<Image> {
        let w = self.workspaces.get(i)?;
        let ready = || match w.core.media(key)? {
            MediaState::Ready(bytes) => Some(bytes),
            _ => None,
        };
        w.media.image(w.core.media_generation(), key, ready, || {
            w.core.send(Command::LoadMedia(key.clone()));
            if let Some(sent) = self.media_sent.borrow_mut().as_mut() {
                sent.push(key.clone());
            }
        })
    }

    /// `key` failed and is not due a retry: its placeholder stays.
    fn image_failed(&self, key: &MediaKey) -> bool {
        self.media.is_failed(key)
    }

    /// `key` failed and has not loaded since, retry or not: its `:name:` stays.
    fn image_has_failed(&self, key: &MediaKey) -> bool {
        self.media.has_failed(key)
    }

    /// Makes failed images due a retry. For tests.
    #[cfg(feature = "test-support")]
    pub fn expire_image_failures(&self) {
        self.media.expire_failures();
    }

    /// Nothing is waiting on core or the decoder, and the first data is in (`--snap` waits for it).
    pub fn images_settled(&self) -> bool {
        (self.workspaces.is_empty() || self.view.status != Status::Loading)
            && self.workspaces.iter().all(|w| w.media.settled())
    }

    /// The `LoadMedia` keys the UI sent, in order, since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn media_requests(&self) -> Vec<MediaKey> {
        self.media_sent.borrow().clone().unwrap_or_default()
    }

    /// The decoded size of `key`'s image; `None` while loading, failed or evicted. Asks for it.
    #[cfg(feature = "test-support")]
    pub fn image_size(&self, key: &MediaKey) -> Option<[u32; 2]> {
        self.image(key)?;
        self.media.size_of(key)
    }

    /// How many image handles are kept, and how many keys failed. For tests.
    #[cfg(feature = "test-support")]
    pub fn image_counts(&self) -> (usize, usize) {
        (self.media.handles(), self.media.failed())
    }

    /// Changes the decoded-size budget handles are evicted over. For tests.
    #[cfg(feature = "test-support")]
    pub fn set_image_budget(&mut self, bytes: usize) {
        self.media.set_budget(bytes);
    }

    /// The team ids of the workspaces, in order, and the index of the active one. For tests.
    #[cfg(feature = "test-support")]
    pub fn workspace_teams(&self) -> (Vec<String>, usize) {
        let teams = self.workspaces.iter().map(|w| w.view.team_id.clone());
        (teams.collect(), self.active)
    }

    /// As [`State::image_size`] for workspace `team`'s images, drawn or not. For tests.
    #[cfg(feature = "test-support")]
    pub fn image_size_in(&self, team: &str, key: &MediaKey) -> Option<[u32; 2]> {
        let w = self.workspaces.iter().find(|w| w.view.team_id == team)?;
        let generation = w.core.media_generation();
        let ready = || match w.core.media(key)? {
            MediaState::Ready(bytes) => Some(bytes),
            _ => None,
        };
        w.media.image(generation, key, ready, || {
            w.core.send(Command::LoadMedia(key.clone()));
            if let Some(sent) = self.media_sent.borrow_mut().as_mut() {
                sent.push(key.clone());
            }
        })?;
        w.media.size_of(key)
    }

    /// The view the UI draws.
    pub fn view_state(&self) -> &ViewState {
        &self.view
    }

    /// Sends `cmd` to `Core`.
    fn command(&mut self, cmd: Command) {
        if let Some(w) = self.ws() {
            w.core.send(cmd.clone());
        }
        let reads = matches!(
            cmd,
            Command::ViewedLatest { .. } | Command::ScrolledAway { .. }
        );
        let draft = matches!(cmd, Command::SaveDraft { .. });
        let typing = matches!(cmd, Command::Typing { .. });
        if let Some(sent) = &mut self.sent {
            if typing {
                self.sent_typing.push(cmd);
            } else if draft {
                self.sent_drafts.push(cmd);
            } else if reads {
                self.sent_reads.push(cmd);
            } else {
                sent.push(cmd);
            }
        }
    }

    /// Asks `Core` to sync again (the "Try again" buttons).
    pub fn retry(&mut self) {
        self.command(Command::Refresh);
    }

    /// The composer of conversation `id`. A new one starts with the view's draft; one that
    /// exists is never touched, so live typing is not overwritten.
    fn composer_mut(&mut self, id: &str) -> &mut TextEdit {
        let drafts = self.view.drafts.clone();
        self.composer_with(id, &drafts)
    }

    /// The composer as the text input reaches it. Once it holds the focus (a click gave it),
    /// a message focus is dropped, so none comes back when the composer blurs again.
    fn composer_edit(&mut self, id: &str) -> &mut TextEdit {
        if self.composers.get(id).is_some_and(|c| c.focused) {
            self.msg_focus = None;
        }
        self.composer_mut(id)
    }

    /// As [`State::composer_mut`], with the drafts of a view not yet taken.
    fn composer_with(&mut self, id: &str, drafts: &HashMap<String, String>) -> &mut TextEdit {
        self.composers.entry(id.to_string()).or_insert_with(|| {
            let mut edit = TextEdit::new(drafts.get(id).cloned().unwrap_or_default());
            edit.set_caret(edit.text.len());
            edit
        })
    }

    /// The composer `id` changed: its text is the draft, saved by core after a pause.
    fn draft_edited(&mut self, id: &str) {
        let text = self.composers.get(id).map(|e| e.text.clone());
        if let Some(text) = text {
            self.command(Command::SaveDraft {
                key: id.to_string(),
                text,
            });
        }
    }

    /// A composer was edited: with text in it, tells the core you are typing (it throttles).
    fn typing_edited(&mut self, pane: Pane, id: &str) {
        if self.composers.get(id).is_none_or(|e| e.text.is_empty()) {
            return;
        }
        let (channel, thread_ts) = match pane {
            Pane::Channel => (self.view.selected.clone(), None),
            Pane::Thread => match self.thread_shown() {
                Some(t) => (Some(t.channel.clone()), Some(t.root_ts.clone())),
                None => return,
            },
        };
        if let Some(channel) = channel {
            self.command(Command::Typing { channel, thread_ts });
        }
    }

    /// Writes the drafts still waiting out their delay (quit).
    pub fn flush_drafts(&self) {
        for w in &self.workspaces {
            w.core.flush_drafts();
        }
    }

    /// The zoom in percent.
    pub fn zoom_percent(&self) -> u16 {
        self.settings.zoom_percent
    }

    /// Where the settings are saved. For tests: the demo and snaps keep none.
    #[cfg(feature = "test-support")]
    pub fn set_settings_dir(&mut self, dir: PathBuf) {
        self.settings_dir = Some(dir);
    }

    /// Changes the settings (zoom, theme) and saves them.
    fn change_settings(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings);
        if let Some(dir) = &self.settings_dir {
            // A write that fails leaves the change for this run only.
            let _ = self.settings.save(dir);
        }
    }

    /// The `SaveDraft` commands recorded since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn sent_drafts(&self) -> &[Command] {
        &self.sent_drafts
    }

    /// Enter or the Send button of `pane`'s composer: sends its text and clears it. Blank text
    /// does nothing. Your own message jumps the list to the bottom, at once (D18). A reply is also
    /// sent to the channel when the "Also send" box is checked; the box is unchecked afterwards.
    fn submit(&mut self, pane: Pane, tx: &mut Tx) {
        let Some(p) = pane_info(&self.view, pane) else {
            return;
        };
        let (channel, id, thread_ts, key) = (
            p.channel.to_string(),
            p.id,
            p.thread_ts.map(str::to_string),
            p.list_key,
        );
        let edit = self.composer_mut(&id);
        if encode_outgoing(&edit.text).is_none() {
            return;
        }
        let text = edit.text.clone();
        edit.clear();
        let broadcast = pane == Pane::Thread && std::mem::take(&mut self.thread_broadcast);
        self.command(Command::Send {
            channel,
            thread_ts,
            text,
            broadcast,
        });
        tx.scroll_to_bottom_instant(&key);
    }

    /// The open thread, or the one that is closing.
    fn thread_shown(&self) -> Option<&ThreadView> {
        self.view.thread.as_ref().or(self.thread_closing.as_ref())
    }

    /// Closes the thread pane (the X, Cmd+.): `Core` drops the thread and the pane follows.
    fn close_thread(&mut self) -> bool {
        if self.view.thread.is_none() {
            return false;
        }
        self.command(Command::CloseThread);
        true
    }

    /// The edge of the thread pane moved by a user resize. A drag within `THREAD_SNAP` of the
    /// default width snaps to it (Slack's `BaseResizer`); arrow keys and double click do not.
    fn thread_width_changed(&mut self, width: f32) {
        let default = self.thread_pane.default_width();
        if self.thread_pane.is_resizing() && (width - default).abs() <= theme::THREAD_SNAP {
            self.thread_pane.set_width(default);
        }
    }

    /// The conversation `pane` shows.
    fn pane_channel(&self, pane: Pane) -> Option<&str> {
        pane_info(&self.view, pane).map(|p| p.channel)
    }

    /// The text in the open thread's reply composer.
    #[cfg(feature = "test-support")]
    pub fn thread_composer_text(&self) -> &str {
        self.composer_text_of(Pane::Thread)
    }

    /// Takes `view` as `Core`'s next publish, as `refresh` would. For tests.
    #[cfg(feature = "test-support")]
    pub fn publish_view(&mut self, view: Arc<ViewState>) {
        self.take_view(view);
    }

    /// Whether a menu or modal of the app is open (D36): Esc belongs to it, not to the list.
    pub fn overlay_open(&self) -> bool {
        self.menu.is_some() || self.picker.is_some() || self.modal_open()
    }

    /// A modal is open: the rail keys must not switch workspace under it, and no other starts.
    fn modal_open(&self) -> bool {
        self.jump.is_some()
            || self.prefs.is_some()
            || self.confirm_delete.is_some()
            || self.confirm_sign_out.is_some()
            || self.ws_menu
    }

    /// The ts of the message being edited in place.
    #[cfg(feature = "test-support")]
    pub fn editing(&self) -> Option<&str> {
        self.editing.as_ref().map(|e| e.ts.as_str())
    }

    /// The text in the inline edit field.
    #[cfg(feature = "test-support")]
    pub fn edit_field_text(&self) -> Option<&str> {
        self.editing.as_ref().map(|e| e.edit.text.as_str())
    }

    /// Opens the thread with root `ts`.
    fn open_thread(&mut self, ts: &str) {
        if let Some(channel) = self.view.selected.clone() {
            self.command(Command::OpenThread {
                channel,
                ts: ts.to_string(),
            });
        }
    }

    /// The sent message `ts` of `pane`'s list.
    fn message_in(&self, pane: Pane, ts: &str) -> Option<&MessageRow> {
        pane_info(&self.view, pane)?
            .rows
            .iter()
            .map(|m| &**m)
            .find(|m| m.ts == ts && m.send_state == SendState::Sent)
    }

    /// The message with keyboard focus and its pane: set while its row is there, nothing is
    /// edited, no composer and not the search field holds the focus and the list is shown (no
    /// search results over it).
    fn focused(&self) -> Option<(Pane, &str)> {
        let (pane, id, ts) = self.msg_focus.as_ref()?;
        let p = pane_info(&self.view, *pane)?;
        let list_shown = self.view.search.is_none() && !self.search.field.focused;
        let typing = self.composers.values().any(|c| c.focused);
        (p.id == *id && self.editing.is_none() && !typing && list_shown && !self.overlay_open())
            .then_some(())?;
        self.message_in(*pane, ts).map(|m| (*pane, m.ts.as_str()))
    }

    /// Whether message `ts` of `pane` has keyboard focus.
    fn is_message_focused(&self, pane: Pane, ts: &str) -> bool {
        self.focused() == Some((pane, ts))
    }

    /// The message with keyboard focus, in either pane.
    #[cfg(feature = "test-support")]
    pub fn focused_message(&self) -> Option<&str> {
        self.focused().map(|(_, ts)| ts)
    }

    /// The message the open emoji picker is for.
    #[cfg(feature = "test-support")]
    pub fn picker_message(&self) -> Option<&str> {
        self.picker.as_ref()?.message().map(|(_, ts)| ts)
    }

    /// Gives message `ts` of `pane` the keyboard focus and brings it into view at once.
    fn focus_message(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        let Some(p) = pane_info(&self.view, pane) else {
            return;
        };
        let scope = match pane {
            Pane::Channel => messages::scope_key(p.channel),
            Pane::Thread => thread::scope_key().to_string(),
        };
        let id = p.id.clone();
        self.composer_mut(&id).focused = false;
        tx.blur();
        tx.scroll_center_unless_visible_in_instant(scope, ts.to_string());
        self.msg_focus = Some((pane, id, ts.to_string()));
    }

    /// Up in an empty composer: focuses the newest message of `pane`. False when there is none.
    fn focus_newest_message(&mut self, pane: Pane, tx: &mut Tx) -> bool {
        let ts = pane_info(&self.view, pane)
            .and_then(|p| slack_core::newest_message(p.rows).map(str::to_string));
        ts.is_some_and(|ts| {
            self.focus_message(pane, &ts, tx);
            true
        })
    }

    /// A key while a message has the focus. Keys that do not apply do nothing.
    fn message_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some((pane, ts)) = self.focused().map(|(pane, ts)| (pane, ts.to_string())) else {
            return false;
        };
        let Some(p) = pane_info(&self.view, pane) else {
            return false;
        };
        let (prev, next) = slack_core::message_neighbours(p.rows, &ts);
        let (prev, next) = (prev.map(str::to_string), next.map(str::to_string));
        let channel = p.channel.to_string();
        let own = self.message_in(pane, &ts).is_some_and(|m| m.is_own);
        let letter = match &ev.key {
            Key::Text(t) if ev.mods == Mods::NONE => t.to_lowercase(),
            _ => String::new(),
        };
        match (&ev.key, letter.as_str()) {
            (Key::Up, _) if ev.mods == Mods::NONE => {
                if let Some(prev) = prev {
                    self.focus_message(pane, &prev, tx);
                }
            }
            (Key::Down, _) if ev.mods == Mods::NONE => match next {
                Some(next) => self.focus_message(pane, &next, tx),
                None => self.focus_composer(pane),
            },
            (Key::Escape, _) if ev.mods == Mods::NONE => self.focus_composer(pane),
            (Key::Delete | Key::Backspace, _) if ev.mods == Mods::NONE => {
                if own {
                    self.ask_delete(pane, channel, ts, tx);
                }
            }
            (_, "e") => {
                if own {
                    self.start_edit(pane, &ts, tx);
                }
            }
            (_, "r") => {
                let target = emoji_picker::Target::Message {
                    pane,
                    ts: ts.clone(),
                };
                self.open_picker(target, format!("{}react-{ts}", pane.prefix()), tx);
            }
            (_, "t") => {
                // Replies have no thread of their own: T does nothing in the thread pane.
                if pane == Pane::Channel {
                    // A broadcast reply opens its parent's thread.
                    let root = self
                        .message_in(pane, &ts)
                        .map_or(ts, |m| m.thread_root().to_string());
                    self.open_thread(&root);
                }
            }
            _ => return false,
        }
        true
    }

    /// Edits message `ts` of `pane` in place if it is yours and sent. Brings its row into view.
    fn start_edit(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        self.menu = None;
        self.msg_focus = None;
        let Some(text) = self.message_in(pane, ts).and_then(|m| m.edit_text.clone()) else {
            return;
        };
        let mut edit = TextEdit::new(text.clone());
        edit.set_caret(text.len());
        edit.focused = true;
        self.editing = Some(Editing {
            pane,
            ts: ts.to_string(),
            original: encode_outgoing(&text).unwrap_or_default(),
            edit,
        });
        tx.scroll_into_view(format!("{}{ts}", pane.prefix()));
    }

    /// Cmd+Up in an empty composer: edits your newest message there. False when there is none.
    fn edit_last_own(&mut self, pane: Pane, tx: &mut Tx) -> bool {
        let ts = pane_info(&self.view, pane).and_then(|p| p.last_own_ts.map(str::to_string));
        ts.is_some_and(|ts| {
            self.start_edit(pane, &ts, tx);
            true
        })
    }

    /// Enter or Save in the edit field. Blank text asks to delete the message (D16); text that
    /// did not change sends nothing.
    fn save_edit(&mut self, tx: &mut Tx) {
        let (Some(channel), Some(e)) = (self.view.selected.clone(), &self.editing) else {
            return;
        };
        let pane = e.pane;
        if encode_outgoing(&e.edit.text).is_none() {
            let ts = e.ts.clone();
            self.ask_delete(pane, channel, ts, tx);
            return;
        }
        let (ts, text) = (e.ts.clone(), e.edit.text.clone());
        if edit_changed(&e.original, &text) {
            self.command(Command::Edit { channel, ts, text });
        }
        self.editing = None;
        self.focus_composer(pane);
    }

    fn cancel_edit(&mut self) {
        let pane = self.editing.take().map_or(Pane::Channel, |e| e.pane);
        self.focus_composer(pane);
    }

    /// Starts a top-level modal (Cmd+K, Cmd+,): `None` over another modal or the sign-in screen.
    /// Otherwise closes the menu and picker, drops the composer focus and returns the pane that
    /// had it, to give it back on close.
    fn begin_modal(&mut self) -> Option<Pane> {
        if self.shows_signin() || self.modal_open() {
            return None;
        }
        self.menu = None;
        self.picker = None;
        self.msg_focus = None;
        let thread_focused = pane_info(&self.view, Pane::Thread)
            .is_some_and(|p| self.composers.get(&p.id).is_some_and(|c| c.focused));
        for c in self.composers.values_mut() {
            c.focused = false;
        }
        Some(if thread_focused {
            Pane::Thread
        } else {
            Pane::Channel
        })
    }

    /// Focuses the composer under `pane`'s list.
    fn focus_composer(&mut self, pane: Pane) {
        self.msg_focus = None;
        if let Some(p) = pane_info(&self.view, pane) {
            let id = p.id;
            self.composer_mut(&id).focused = true;
        }
    }

    /// Opens the delete confirm, with Delete focused so Enter confirms.
    fn ask_delete(&mut self, pane: Pane, channel: String, ts: String, tx: &mut Tx) {
        self.menu = None;
        self.msg_focus = None;
        self.confirm_delete = Some((pane, channel, ts));
        tx.focus(modal::DELETE_KEY, true);
    }

    fn delete_confirmed(&mut self) {
        if let Some((pane, channel, ts)) = self.confirm_delete.take() {
            if self.editing.as_ref().is_some_and(|e| e.ts == ts) {
                self.editing = None;
            }
            self.command(Command::Delete { channel, ts });
            self.focus_composer(pane);
        }
    }

    /// Closes the delete confirm; an edit it came from stays open.
    fn cancel_delete(&mut self) {
        let pane = self.confirm_delete.take().map_or(Pane::Channel, |c| c.0);
        if let Some(e) = &mut self.editing {
            e.edit.focused = true;
        } else {
            self.focus_composer(pane);
        }
    }

    /// The text in the open conversation's composer.
    pub fn composer_text(&self) -> &str {
        self.composer_text_of(Pane::Channel)
    }

    fn composer_text_of(&self, pane: Pane) -> &str {
        pane_info(&self.view, pane)
            .and_then(|p| self.composers.get(&p.id))
            .map_or("", |e| e.text.as_str())
    }

    /// Demo only: the next simulated event of workspace `team`, drawn or not.
    #[cfg(feature = "test-support")]
    pub fn demo_tick_in(&self, team: &str) {
        self.send_to(team, Command::DemoTick);
    }

    /// Asks workspace `team`'s core to open a channel, drawn or not.
    #[cfg(feature = "test-support")]
    pub fn open_channel_in(&self, team: &str, id: &str) {
        self.send_to(team, Command::OpenChannel(id.to_string()));
    }

    #[cfg(feature = "test-support")]
    fn send_to(&self, team: &str, cmd: Command) {
        if let Some(w) = self.workspaces.iter().find(|w| w.view.team_id == team) {
            w.core.send(cmd);
        }
    }

    /// Starts recording every command sent to `Core`, for tests.
    #[cfg(feature = "test-support")]
    pub fn record_commands(&mut self) {
        self.sent = Some(Vec::new());
        *self.media_sent.borrow_mut() = Some(Vec::new());
        *self.focus_sent.borrow_mut() = Some(Vec::new());
    }

    /// The `(team, shown)` focus values sent since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn focus_sent(&self) -> Vec<(String, bool)> {
        self.focus_sent.borrow().clone().unwrap_or_default()
    }

    /// The read-position reports recorded since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn sent_reads(&self) -> &[Command] {
        &self.sent_reads
    }

    /// The `Typing` commands recorded since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn sent_typing(&self) -> &[Command] {
        &self.sent_typing
    }

    /// The commands recorded since [`State::record_commands`], except the read-position
    /// reports ([`State::sent_reads`]) and typing ([`State::sent_typing`]).
    #[cfg(feature = "test-support")]
    pub fn sent_commands(&self) -> &[Command] {
        self.sent.as_deref().unwrap_or_default()
    }

    /// Changes the view in place, until the next publish. Tests and scene snaps use it to show
    /// a state `Core` cannot be made to produce on demand (a failed send).
    #[cfg(feature = "test-support")]
    pub fn edit_view(&mut self, f: impl FnOnce(&mut ViewState)) {
        f(Arc::make_mut(&mut self.view));
    }

    /// As [`State::edit_view`] for workspace `team`, drawn or not.
    #[cfg(feature = "test-support")]
    pub fn edit_view_in(&mut self, team: &str, f: impl FnOnce(&mut ViewState)) {
        if let Some(w) = self.workspaces.iter_mut().find(|w| w.view.team_id == team) {
            f(Arc::make_mut(&mut w.ui.view));
        }
    }

    /// Workspace `team`'s view, drawn or not. For tests.
    #[cfg(feature = "test-support")]
    pub fn view_in(&self, team: &str) -> Option<&ViewState> {
        let w = self.workspaces.iter().find(|w| w.view.team_id == team)?;
        Some(&w.view)
    }

    /// Adds the second demo workspace to a single-workspace demo (scene snaps).
    #[cfg(feature = "test-support")]
    pub fn add_second_demo(&mut self) {
        let source = Source::Demo {
            live: false,
            workspace: slack_core::DemoWorkspace::Second,
        };
        let core = Core::start(
            PathBuf::new(),
            source,
            chrono_tz::Tz::UTC,
            None,
            self.wake(),
        );
        self.add_core(core);
    }

    /// Demo only: the next simulated event at once (scene snaps).
    #[cfg(feature = "test-support")]
    pub fn demo_tick(&mut self) {
        self.command(Command::DemoTick);
    }

    /// Asks `Core` to open a channel; the result arrives through the wake-up.
    pub fn open_channel(&self, id: &str) {
        if let Some(w) = self.ws() {
            w.core.send(Command::OpenChannel(id.to_string()));
        }
    }
}

/// Where the demo saves files: the Downloads folder when a person runs it, none under Claude Code
/// or in a headless run (`--snap` and the like). Tests never reach it.
pub fn demo_downloads(mode: RunMode) -> Option<PathBuf> {
    let agent = std::env::var_os("CLAUDECODE").is_some();
    (!agent && !mode.headless).then(downloads_dir).flatten()
}

/// The user's Downloads folder.
fn downloads_dir() -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    Some(
        dirs.download_dir()
            .map_or_else(|| dirs.home_dir().join("Downloads"), PathBuf::from),
    )
}

/// Whether a status change fades. One that lands within `Motion::MEDIUM` of the window's start
/// (its logical clock, which is 0 until the first frame) comes in with the window instead.
fn status_fades(tx: &Tx) -> bool {
    tx.clock() >= motion::Motion::MEDIUM.as_secs_f64()
}

/// Cmd+. closes the thread pane.
fn hide_right_sidebar(s: &mut State, ev: &KeyEvent) -> bool {
    let m = ev.mods;
    ev.is_command('.') && !m.shift && !m.alt && !m.ctrl && s.close_thread()
}

/// Keys that work whatever has focus: Cmd+K opens the switcher, Cmd+, the Preferences, Cmd = / + / - / 0 zoom.
fn global_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    // Ctrl+Tab and Ctrl+Shift+Tab move between workspaces, unless a modal is open.
    if ev.key == Key::Tab && m.ctrl && !m.alt {
        let key = if m.shift {
            RailKey::Prev
        } else {
            RailKey::Next
        };
        return !s.modal_open() && s.rail_key(key);
    }
    if !m.cmd || m.alt || m.ctrl {
        return false;
    }
    let number = match ev.key {
        Key::Command(c) if !m.shift => c
            .to_digit(10)
            .filter(|d| *d >= 1)
            .and_then(|d| u8::try_from(d).ok()),
        _ => None,
    };
    if let Some(n) = number {
        return !s.modal_open() && s.rail_key(RailKey::Number(n));
    }
    if ev.is_command('f') && !m.shift {
        return s.focus_search(true);
    } else if ev.is_command('g') && !m.shift {
        return s.focus_search(false);
    } else if ev.is_command('k') && !m.shift {
        s.open_switcher(tx);
    } else if ev.is_command(',') && !m.shift {
        s.open_prefs();
    } else if ev.is_command('=') || ev.is_command('+') {
        s.change_settings(Settings::zoom_in);
    } else if ev.is_command('-') {
        s.change_settings(Settings::zoom_out);
    } else if ev.is_command('0') {
        s.change_settings(Settings::zoom_reset);
    } else {
        return false;
    }
    true
}

/// What one pane's list and composer are about.
struct PaneInfo<'a> {
    channel: &'a str,
    /// Key of the composer text.
    id: String,
    /// The thread root for the reply pane.
    thread_ts: Option<&'a str>,
    rows: &'a [Arc<MessageRow>],
    last_own_ts: Option<&'a str>,
    list_key: String,
}

/// `None` while the pane has no conversation or thread.
fn pane_info(v: &ViewState, pane: Pane) -> Option<PaneInfo<'_>> {
    Some(match pane {
        Pane::Channel => {
            let channel = v.selected.as_deref()?;
            PaneInfo {
                channel,
                id: composer_key(channel, None),
                thread_ts: None,
                rows: &v.messages,
                last_own_ts: v.last_own_ts.as_deref(),
                list_key: messages::LIST_KEY.to_string(),
            }
        }
        Pane::Thread => {
            let t = v.thread.as_ref()?;
            PaneInfo {
                channel: &t.channel,
                id: composer_key(&t.channel, Some(&t.root_ts)),
                thread_ts: Some(&t.root_ts),
                rows: &t.rows,
                last_own_ts: t.last_own_ts.as_deref(),
                list_key: thread::list_key(&t.root_ts),
            }
        }
    })
}

/// A hidden or covered window holds animated emoji and images on their frame; shown, they play.
pub fn on_visibility(_: &mut State, visible: bool, tx: &mut Tx) {
    tx.set_animated_images_paused(!visible);
}

/// Cmd+Shift+D (Slack's "Hide sidebar") shows or hides the sidebar; Cmd+. (Slack's "Hide the
/// right sidebar") closes the thread pane.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    if s.message_key(ev, tx) {
        return true;
    }
    if ev.key == Key::Escape && m == Mods::NONE {
        return s.esc_closes_results() || s.mark_read_on_esc();
    }
    // Rune skips the window's key preview while nothing has focus: the global keys run here too.
    if hide_right_sidebar(s, ev) || global_keys(s, ev, tx) {
        return true;
    }
    if ev.is_command('d') && m.shift && !m.alt && !m.ctrl {
        s.sidebar.toggle();
        return true;
    }
    false
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // Follows the macOS appearance; Rune re-runs the view when it changes.
    let dark = cx.system_dark();
    cx.zoom(f32::from(s.settings.zoom_percent) / 100.0);
    motion::Motion::sync(cx);
    let t = Theme::themed(
        dark,
        &slack_core::palette(s.settings.theme, s.settings.custom_sidebar),
    );
    if s.shows_signin() {
        return signin::screen(s, &t);
    }
    main_window(s, &t, dark)
}

fn main_window(s: &State, t: &Theme, dark: bool) -> El {
    let kit = Kit::neutral(dark);
    let main = search::pane(s, t).unwrap_or_else(|| messages::pane(s, t, composer::view(s, t)));
    let split = SplitView::new(main)
        .sidebar(
            &s.sidebar,
            |s: &mut State| &mut s.sidebar,
            sidebar::view(s, t),
        )
        .inspector(
            &s.thread_pane,
            |s: &mut State| &mut s.thread_pane,
            thread::view(s, t),
        )
        .on_inspector_width_change(|s: &mut State, w| s.thread_width_changed(w))
        .grip_step(theme::THREAD_KEY_STEP, theme::THREAD_KEY_STEP * 4.0)
        .grip_tab_stop(true)
        .main_min_width(theme::MAIN_MIN_W)
        .pane_motion(motion::Motion::pane())
        .reduced_motion(motion::Motion::reduced())
        .titlebar(false)
        .flat_main(true)
        .background(Some(t.sidebar_bg))
        .build(&kit)
        .grow(1.0)
        .min_h(0.0);

    let window = col()
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        // Whatever has focus, Cmd+. closes the thread pane and the global keys work.
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            hide_right_sidebar(s, ev) || global_keys(s, ev, tx)
        })
        .child(
            row()
                .key("title-bar")
                .w_full()
                .h(TITLE_BAR_H)
                .fill(t.frame)
                .window_drag()
                .children(search::title_bar_content(s, t)),
        )
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(rail::view(
                    &s.tiles(),
                    s.active,
                    s.can_add_workspace(),
                    &s.self_tile(),
                    t,
                ))
                .child(split),
        );
    root(
        window,
        message_actions::menu(s, t)
            .into_iter()
            .chain(emoji_picker::popover(s, t))
            .chain(modal::delete_confirm(s, t))
            .chain(modal::sign_out_confirm(s, t))
            .chain(workspace_menu::popover(s, t))
            .chain(search::dropdown(s, t))
            .chain(quick_switcher::modal(s, t))
            .chain(prefs::modal(s, t, dark)),
    )
    .on_window_focus(|s: &mut State, focused, _| s.window_focus(focused))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    /// A status change fades only once the window has been up for `Motion::MEDIUM`.
    #[test]
    fn status_changes_landing_with_the_window_do_not_fade() {
        let state = State::new(None, None, chrono_tz::Tz::UTC);
        let mut rt = Runtime::new(state, view, (800.0, 600.0), Env::new(true, 1.0));
        let fades = |rt: &mut Runtime<State>| {
            let mut out = false;
            rt.update(|_, tx| out = status_fades(tx));
            out
        };
        assert!(!fades(&mut rt), "before the first frame");
        rt.frame(0.0);
        rt.frame(0.1);
        assert!(!fades(&mut rt), "100 ms in");
        rt.frame(0.2);
        assert!(fades(&mut rt), "300 ms in");
    }
}
