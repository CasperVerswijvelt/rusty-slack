//! The window: workspace rail, sidebar and message pane. Draws `slack-core` view data.

mod clickable;
mod composer;
mod emoji_picker;
mod icons;
mod message_actions;
mod messages;
mod modal;
pub mod motion;
mod rail;
mod reactions;
mod sidebar;
mod signin;
mod switcher;
pub mod theme;
mod thread;

use rune::{AppHandle, Cx, El, Key, KeyEvent, Mods, TextEdit, Tx, col, row};
use rune_kit::Kit;
use rune_kit::root;
use rune_kit::shell::{PaneState, SplitView};
use slack_auth::{SessionStore, data_dir};
use slack_core::{
    Command, Core, MessageRow, SendState, Source, Status, ThreadView, ViewState, encode_outgoing,
};
use std::collections::HashMap;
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

pub struct State {
    core: Option<Core>,
    /// The last view published by `core`: rows borrow from it while the UI draws.
    view: Arc<ViewState>,
    /// `None` in headless tests: nothing wakes the UI, the test refreshes by hand.
    app: Option<AppHandle<State>>,
    sidebar: PaneState,
    signin: Signin,
    /// Composer text per conversation id: app UI state, kept while the app runs.
    composers: HashMap<String, TextEdit>,
    /// Every command sent to `Core`, when a test asked for the record.
    sent: Option<Vec<Command>>,
    /// The read-position reports (`ViewedLatest`, `ScrolledAway`), kept apart so a test of
    /// something else is not bothered by the list's own reports.
    sent_reads: Vec<Command>,
    /// The message being edited in place (D16).
    editing: Option<Editing>,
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
    /// The window is the active one. Rune reports changes; until it does, it counts as focused.
    window_focused: bool,
    /// Whether the message list shows its bottom, as the list last reported it.
    at_bottom: Option<bool>,
    /// What the open conversation was last told: `Some(ts)` for viewing the latest, `None` for
    /// away from it. Each is sent on a change only.
    reported: Option<(String, Option<String>)>,
    /// The message list is within one screen of its top.
    near_top: bool,
    /// The row count an older page was last asked for: one request per page.
    older_asked: Option<usize>,
}

/// The inline edit field of one message.
struct Editing {
    pane: Pane,
    ts: String,
    /// What the field started with: saving it unchanged sends nothing.
    original: String,
    edit: TextEdit,
}

impl State {
    /// `source` is `None` when there is no session: the sign-in screen shows.
    pub fn new(app: Option<AppHandle<State>>, source: Option<Source>, tz: chrono_tz::Tz) -> State {
        let mut s = State {
            core: None,
            view: Arc::new(ViewState::default()),
            app,
            // Dragging stops at the minimum: a sidebar dragged shut had no way back.
            sidebar: PaneState::new(theme::SIDEBAR_W)
                .range(theme::SIDEBAR_MIN_W, theme::SIDEBAR_MAX_W)
                .auto_collapse(false),
            signin: Signin::Idle,
            composers: HashMap::new(),
            sent: None,
            sent_reads: Vec::new(),
            editing: None,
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
            window_focused: true,
            at_bottom: None,
            reported: None,
            near_top: false,
            older_asked: None,
        };
        if let Some(source) = source {
            s.start_core(source, tz);
        }
        s
    }

    /// The signed-in start: returns at once in the loading state. Reading `sessions` (which may
    /// wait on a Keychain prompt) and the cache run on `Core`'s thread; with no session the
    /// sign-in screen shows.
    pub fn launch(
        app: Option<AppHandle<State>>,
        data_dir: PathBuf,
        sessions: impl SessionStore + Send + 'static,
        tz: chrono_tz::Tz,
    ) -> State {
        let mut s = State::new(app, None, tz);
        let core = Core::launch(data_dir, sessions, tz, s.wake());
        s.set_core(core);
        s
    }

    /// Starts `Core`, which wakes the UI after each publish.
    fn start_core(&mut self, source: Source, tz: chrono_tz::Tz) {
        let dir = match (&source, data_dir()) {
            (Source::Demo { .. }, _) => PathBuf::new(),
            (_, Ok(d)) => d,
            (_, Err(e)) => {
                self.signin = Signin::Failed(e.to_string());
                return;
            }
        };
        let core = Core::start(dir, source, tz, self.wake());
        self.set_core(core);
    }

    fn set_core(&mut self, core: Core) {
        self.take_view(core.view());
        self.core = Some(core);
    }

    /// Takes a published view. A conversation that just opened gets its composer focused (D18).
    fn take_view(&mut self, view: Arc<ViewState>) {
        if view.selected != self.view.selected {
            // An edit, menu or confirm belongs to the conversation it was opened in.
            self.editing = None;
            self.menu = None;
            self.picker = None;
            self.confirm_delete = None;
            // The list is a new one: it reports again.
            self.at_bottom = None;
            self.reported = None;
            self.near_top = false;
            self.older_asked = None;
            if let Some(id) = &view.selected {
                self.composer_mut(id).focused = true;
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
        self.view = view;
        self.report_read();
        self.load_older_if_needed();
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
            // An edit, menu or confirm in the old thread goes with it.
            if self
                .editing
                .as_ref()
                .is_some_and(|e| e.pane == Pane::Thread)
            {
                self.editing = None;
            }
            if self.menu.as_ref().is_some_and(|m| m.0 == Pane::Thread) {
                self.menu = None;
            }
            if self
                .picker
                .as_ref()
                .is_some_and(|p| p.pane() == Pane::Thread)
            {
                self.picker = None;
            }
            if self
                .confirm_delete
                .as_ref()
                .is_some_and(|c| c.0 == Pane::Thread)
            {
                self.confirm_delete = None;
            }
            self.thread_broadcast = false;
            self.thread_closing = if next.thread.is_none() {
                self.view.thread.clone()
            } else {
                None
            };
            if let Some((channel, root)) = id(&self.view) {
                self.composer_mut(&thread_composer_id(&channel, &root))
                    .focused = false;
            }
            if let Some((channel, root)) = id(next) {
                self.composer_mut(&channel).focused = false;
                self.composer_mut(&thread_composer_id(&channel, &root))
                    .focused = true;
            } else if let Some(channel) = next
                .selected
                .as_ref()
                .filter(|c| Some(*c) == self.view.selected.as_ref())
            {
                self.composer_mut(channel).focused = true;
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
        self.near_top = near;
        if !near {
            self.older_asked = None;
        }
        self.load_older_if_needed();
    }

    fn window_focus(&mut self, focused: bool) {
        self.window_focused = focused;
        self.report_read();
    }

    /// Tells `Core` whether the open conversation shows its newest message: only when that
    /// changes, and never "viewing" while the window is not focused (D9).
    fn report_read(&mut self) {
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
            .map(|t| thread_composer_id(&t.channel, &t.root_ts));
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
    fn wake(&self) -> impl Fn() + Send + Sync + 'static {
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
        if let Some(view) = self.core.as_ref().map(|c| c.view()) {
            self.take_view(view);
        }
    }

    /// The view the UI draws.
    pub fn view_state(&self) -> &ViewState {
        &self.view
    }

    /// Sends `cmd` to `Core`.
    fn command(&mut self, cmd: Command) {
        if let Some(core) = &self.core {
            core.send(cmd.clone());
        }
        let reads = matches!(
            cmd,
            Command::ViewedLatest { .. } | Command::ScrolledAway { .. }
        );
        if let Some(sent) = &mut self.sent {
            if reads {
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

    /// The composer text of conversation `id`.
    fn composer_mut(&mut self, id: &str) -> &mut TextEdit {
        self.composers.entry(id.to_string()).or_default()
    }

    /// Enter or the Send button: sends the open composer's text and clears it. Blank text does
    /// nothing. Your own message jumps the list to the bottom, at once (D18).
    fn submit_composer(&mut self, tx: &mut Tx) {
        let Some(channel) = self.view.selected.clone() else {
            return;
        };
        let edit = self.composer_mut(&channel);
        if encode_outgoing(&edit.text).is_none() {
            return;
        }
        let text = edit.text.clone();
        edit.clear();
        self.command(Command::Send {
            channel,
            thread_ts: None,
            text,
            broadcast: false,
        });
        tx.scroll_to_bottom_instant(messages::LIST_KEY);
    }

    /// The open thread, or the one that is closing.
    fn thread_shown(&self) -> Option<&ThreadView> {
        self.view.thread.as_ref().or(self.thread_closing.as_ref())
    }

    /// Enter or the Send button of the reply composer: a reply in the thread, also in the channel
    /// when the box is checked. The box is unchecked again afterwards.
    fn submit_thread(&mut self, tx: &mut Tx) {
        let Some((channel, root)) = self
            .view
            .thread
            .as_ref()
            .map(|t| (t.channel.clone(), t.root_ts.clone()))
        else {
            return;
        };
        let edit = self.composer_mut(&thread_composer_id(&channel, &root));
        if encode_outgoing(&edit.text).is_none() {
            return;
        }
        let text = edit.text.clone();
        edit.clear();
        let broadcast = std::mem::take(&mut self.thread_broadcast);
        self.command(Command::Send {
            channel,
            thread_ts: Some(root),
            text,
            broadcast,
        });
        tx.scroll_to_bottom_instant(thread::LIST_KEY);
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

    /// The text in the open thread's reply composer.
    #[doc(hidden)]
    pub fn thread_composer_text(&self) -> &str {
        let Some(t) = &self.view.thread else {
            return "";
        };
        self.composers
            .get(&thread_composer_id(&t.channel, &t.root_ts))
            .map_or("", |e| e.text.as_str())
    }

    /// Takes `view` as `Core`'s next publish, as `refresh` would. For tests.
    #[doc(hidden)]
    pub fn publish_view(&mut self, view: Arc<ViewState>) {
        self.take_view(view);
    }

    /// Whether a menu or modal of the app is open (D36): Esc belongs to it, not to the list.
    pub fn overlay_open(&self) -> bool {
        self.menu.is_some() || self.picker.is_some() || self.confirm_delete.is_some()
    }

    /// The ts of the message being edited in place.
    #[doc(hidden)]
    pub fn editing(&self) -> Option<&str> {
        self.editing.as_ref().map(|e| e.ts.as_str())
    }

    /// The text in the inline edit field.
    #[doc(hidden)]
    pub fn edit_field_text(&self) -> Option<&str> {
        self.editing.as_ref().map(|e| e.edit.text.as_str())
    }

    /// Opens the message's thread.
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
        let rows = match pane {
            Pane::Channel => &self.view.messages,
            Pane::Thread => &self.view.thread.as_ref()?.rows,
        };
        rows.iter()
            .map(|m| &**m)
            .find(|m| m.ts == ts && m.send_state == SendState::Sent)
    }

    /// Edits message `ts` of `pane` in place if it is yours and sent. Brings its row into view.
    fn start_edit(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        let Some(text) = self.message_in(pane, ts).and_then(|m| m.edit_text.clone()) else {
            return;
        };
        let mut edit = TextEdit::new(text.clone());
        edit.set_caret(text.len());
        edit.focused = true;
        self.menu = None;
        self.editing = Some(Editing {
            pane,
            ts: ts.to_string(),
            original: text,
            edit,
        });
        tx.scroll_into_view(format!("{}{ts}", pane.prefix()));
    }

    /// Whether `pane`'s list has a message of yours to edit with Up.
    fn has_own(&self, pane: Pane) -> bool {
        match pane {
            Pane::Channel => self.view.last_own_ts.is_some(),
            Pane::Thread => self
                .view
                .thread
                .as_ref()
                .is_some_and(|t| t.last_own_ts.is_some()),
        }
    }

    /// Up in an empty composer: edit your newest message there.
    fn edit_last_own(&mut self, pane: Pane, tx: &mut Tx) {
        let ts = match pane {
            Pane::Channel => self.view.last_own_ts.clone(),
            Pane::Thread => self
                .view
                .thread
                .as_ref()
                .and_then(|t| t.last_own_ts.clone()),
        };
        if let Some(ts) = ts {
            self.start_edit(pane, &ts, tx);
        }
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
        if text.trim() != e.original.trim() {
            self.command(Command::Edit { channel, ts, text });
        }
        self.editing = None;
        self.focus_composer(pane);
    }

    fn cancel_edit(&mut self) {
        let pane = self.editing.take().map_or(Pane::Channel, |e| e.pane);
        self.focus_composer(pane);
    }

    /// The composer text key under `pane`'s list.
    fn composer_id(&self, pane: Pane) -> Option<String> {
        match pane {
            Pane::Channel => self.view.selected.clone(),
            Pane::Thread => self
                .view
                .thread
                .as_ref()
                .map(|t| thread_composer_id(&t.channel, &t.root_ts)),
        }
    }

    /// Focuses the composer under `pane`'s list.
    fn focus_composer(&mut self, pane: Pane) {
        if let Some(id) = self.composer_id(pane) {
            self.composer_mut(&id).focused = true;
        }
    }

    /// Opens the delete confirm, with Delete focused so Enter confirms.
    fn ask_delete(&mut self, pane: Pane, channel: String, ts: String, tx: &mut Tx) {
        self.menu = None;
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
        let id = self.view.selected.as_deref().unwrap_or_default();
        self.composers.get(id).map_or("", |e| e.text.as_str())
    }

    /// Starts recording every command sent to `Core`, for tests.
    #[doc(hidden)]
    pub fn record_commands(&mut self) {
        self.sent = Some(Vec::new());
    }

    /// The read-position reports recorded since [`State::record_commands`].
    #[doc(hidden)]
    pub fn sent_reads(&self) -> &[Command] {
        &self.sent_reads
    }

    /// The commands recorded since [`State::record_commands`], except the read-position
    /// reports ([`State::sent_reads`]).
    #[doc(hidden)]
    pub fn sent_commands(&self) -> &[Command] {
        self.sent.as_deref().unwrap_or_default()
    }

    /// Changes the view in place, until the next publish. Tests and scene snaps use it to show
    /// a state `Core` cannot be made to produce on demand (a failed send).
    #[doc(hidden)]
    pub fn edit_view(&mut self, f: impl FnOnce(&mut ViewState)) {
        f(Arc::make_mut(&mut self.view));
    }

    /// Demo only: the next simulated event at once (scene snaps).
    #[doc(hidden)]
    pub fn demo_tick(&mut self) {
        self.command(Command::DemoTick);
    }

    /// Asks `Core` to open a channel; the result arrives through the wake-up.
    pub fn open_channel(&self, id: &str) {
        if let Some(core) = &self.core {
            core.send(Command::OpenChannel(id.to_string()));
        }
    }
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

/// The composer text key of a thread: no channel id holds a colon.
fn thread_composer_id(channel: &str, root_ts: &str) -> String {
    format!("{channel}:{root_ts}")
}

/// Cmd+Shift+D (Slack's "Hide sidebar") shows or hides the sidebar; Cmd+. (Slack's "Hide the
/// right sidebar") closes the thread pane.
pub fn on_key(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    let m = ev.mods;
    if ev.key == Key::Escape && m == Mods::NONE {
        return s.mark_read_on_esc();
    }
    if hide_right_sidebar(s, ev) {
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
    motion::Motion::sync(cx);
    let t = Theme::new(dark);
    if s.core.is_none() || matches!(s.view.status, Status::SignedOut | Status::NoSession) {
        return signin::screen(s, &t);
    }
    main_window(s, &t, dark)
}

fn main_window(s: &State, t: &Theme, dark: bool) -> El {
    let v = &s.view;
    let kit = Kit::neutral(dark);
    let split = SplitView::new(messages::pane(s, t, composer::view(s, t)))
        .sidebar(
            &s.sidebar,
            |s: &mut State| &mut s.sidebar,
            sidebar::view(v, t),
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
        // Whatever has focus, Cmd+. closes the thread pane.
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| hide_right_sidebar(s, ev))
        .child(
            row()
                .key("title-bar")
                .w_full()
                .h(TITLE_BAR_H)
                .fill(t.frame)
                .window_drag(),
        )
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(rail::view(v, t))
                .child(split),
        );
    root(
        window,
        message_actions::menu(s, t)
            .into_iter()
            .chain(emoji_picker::popover(s, t))
            .chain(modal::delete_confirm(s, t)),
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
