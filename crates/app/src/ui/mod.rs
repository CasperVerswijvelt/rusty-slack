//! The window: workspace rail, sidebar and message pane. Draws `slack-core` view data.

mod clickable;
mod composer;
mod icons;
mod messages;
pub mod motion;
mod rail;
mod sidebar;
mod signin;
mod switcher;
pub mod theme;

use rune::{AppHandle, Cx, El, KeyEvent, TextEdit, Tx, col, row};
use rune_kit::Kit;
use rune_kit::shell::{PaneState, SplitView};
use slack_auth::{SessionStore, data_dir};
use slack_core::{Command, Core, Source, Status, ViewState, encode_outgoing};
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
        if view.selected != self.view.selected
            && let Some(id) = &view.selected
        {
            self.composer_mut(id).focused = true;
        }
        self.view = view;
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
        if let Some(sent) = &mut self.sent {
            sent.push(cmd);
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

    /// The commands recorded since [`State::record_commands`].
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

/// Cmd+Shift+D (Slack's "Hide sidebar") shows or hides the sidebar.
pub fn on_key(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    let m = ev.mods;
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
    let split = SplitView::new(messages::pane(v, t, composer::view(s, t)))
        .sidebar(
            &s.sidebar,
            |s: &mut State| &mut s.sidebar,
            sidebar::view(v, t),
        )
        .pane_motion(motion::Motion::pane())
        .reduced_motion(motion::Motion::reduced())
        .titlebar(false)
        .flat_main(true)
        .background(Some(t.sidebar_bg))
        .build(&kit)
        .grow(1.0)
        .min_h(0.0);

    col()
        .w_full()
        .h_full()
        .fill(t.pane_bg)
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
        )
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
