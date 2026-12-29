//! What tests and scene snaps do to `State` that no control does.

use super::*;

impl State {
    /// Demo only: the next simulated event of workspace `team`, drawn or not.
    pub fn demo_tick_in(&self, team: &str) {
        self.send_to(team, Command::DemoTick);
    }

    /// Asks workspace `team`'s core to open a channel, drawn or not.
    pub fn open_channel_in(&self, team: &str, id: &str) {
        self.send_to(team, Command::OpenChannel(id.to_string()));
    }

    pub(super) fn send_to(&self, team: &str, cmd: Command) {
        if let Some(w) = self.workspaces.iter().find(|w| w.view.team_id == team) {
            w.core.send(cmd);
        }
    }

    /// Sends `cmd` as a control would.
    #[doc(hidden)]
    pub fn send(&mut self, cmd: Command) {
        self.command(cmd);
    }

    /// Starts recording every command sent to `Core`, for tests.
    pub fn record_commands(&mut self) {
        self.sent = Some(Vec::new());
        *self.media_sent.borrow_mut() = Some(Vec::new());
        *self.focus_sent.borrow_mut() = Some(Vec::new());
    }

    /// The `(team, shown)` focus values sent since [`State::record_commands`].
    pub fn focus_sent(&self) -> Vec<(String, bool)> {
        self.focus_sent.borrow().clone().unwrap_or_default()
    }

    /// The sidebar holds told to core since [`State::record_commands`].
    pub fn sent_held(&self) -> &[bool] {
        &self.sent_held
    }

    /// The read-position reports recorded since [`State::record_commands`].
    pub fn sent_reads(&self) -> &[Command] {
        &self.sent_reads
    }

    /// The `Typing` commands recorded since [`State::record_commands`].
    pub fn sent_typing(&self) -> &[Command] {
        &self.sent_typing
    }

    /// The `ConversationSeen` commands recorded since [`State::record_commands`].
    pub fn sent_seen(&self) -> &[Command] {
        &self.sent_seen
    }

    /// The commands recorded since [`State::record_commands`], except the read-position
    /// reports ([`State::sent_reads`], [`State::sent_seen`]) and typing
    /// ([`State::sent_typing`]).
    pub fn sent_commands(&self) -> &[Command] {
        self.sent.as_deref().unwrap_or_default()
    }

    /// The teams told their New message pane is shown, since [`State::record_commands`].
    pub fn pane_shown_teams(&self) -> &[String] {
        &self.pane_shown_teams
    }

    /// The teams told their boxes came on screen, from the start.
    pub fn opened_teams(&self) -> &[String] {
        &self.opened_teams
    }

    /// Takes `cores` as [`State::launch`] does, so a test can have their views ready first.
    pub fn add_launched(&mut self, cores: Vec<Core>, preferred: Option<&str>) {
        self.add_cores(cores, preferred, true);
    }

    /// As [`State::publish_view`] for workspace `team`, drawn or not.
    pub fn publish_view_in(&mut self, team: &str, view: Arc<ViewState>) {
        if let Some(i) = self.workspaces.iter().position(|w| w.view.team_id == team) {
            self.workspaces[i].faked = true;
            self.take_view_at(i, view);
        }
    }

    /// Changes the view in place, until the next publish. Tests and scene snaps use it to show
    /// a state `Core` cannot be made to produce on demand (a failed send).
    pub fn edit_view(&mut self, f: impl FnOnce(&mut ViewState)) {
        self.faked = true;
        f(Arc::make_mut(&mut self.view));
    }

    /// As [`State::edit_view`] for workspace `team`, drawn or not.
    pub fn edit_view_in(&mut self, team: &str, f: impl FnOnce(&mut ViewState)) {
        if let Some(w) = self.workspaces.iter_mut().find(|w| w.view.team_id == team) {
            w.faked = true;
            f(Arc::make_mut(&mut w.ui.view));
        }
    }

    /// Workspace `team`'s view, drawn or not. For tests.
    pub fn view_in(&self, team: &str) -> Option<&ViewState> {
        let w = self.workspaces.iter().find(|w| w.view.team_id == team)?;
        Some(&w.view)
    }

    /// Adds the second demo workspace to a single-workspace demo (scene snaps).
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
            self.settings.prefs(),
            self.wake(),
        );
        self.add_core(core);
    }

    /// Demo only: the next simulated event at once (scene snaps).
    pub fn demo_tick(&mut self) {
        self.command(Command::DemoTick);
    }

    /// Demo only: `count` messages arrive in the open conversation while the link is down.
    pub fn demo_miss(&mut self, count: usize) {
        self.command(Command::DemoMiss(count));
    }
}

/// An extra window's conversation, thread and popups, as `messages.rs` and the rest draw them for
/// the window in turn. The window the app opens replaces it.
pub fn extra_view(s: &State, cx: &mut Cx<State>) -> El {
    motion::Motion::sync(cx, s.settings.reduce_motion);
    let t = Theme::new(true);
    let pane = s.pane(Slot::Channel);
    let panes = row()
        .w_full()
        .h_full()
        .child(
            messages::pane(s, pane, &t, composer::view(s, pane, &t))
                .grow(1.0)
                .min_w(0.0),
        )
        .children((s.view.thread.is_some()).then(|| side_pane::view(s, &t).w(400.0)));
    let popups = (emoji_picker::popover(s, &t, false).into_iter())
        .chain(viewer::view(s, &t, cx.window_size()))
        .chain(modal::delete_confirm(s, &t))
        .chain(absent_confirm::view(s, &t))
        .chain(menu::view(s, &t));
    root(panes, popups)
}

/// Its `poll`.
pub fn extra_poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    s.poll_window(tx)
}

impl State {
    /// The keys of the active workspace's extra windows.
    pub fn extra_windows(&self) -> Vec<String> {
        self.others.iter().map(|w| w.id.key()).collect()
    }
}
