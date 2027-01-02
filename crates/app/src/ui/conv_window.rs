//! A conversation in a native window of its own: opening it, its view and hooks, and handing what
//! only the main window has over to that one. Whose turn it is: `windows.rs`.

use super::window::{
    conversation, main_placement, measured, panes, redraws, shell, themed, window_screen,
};
use super::windows::WinId;
use super::*;
use rune::{SharedWindowSpec, TextStyle, WindowHandle, text};
use slack_core::record::ScreenFlags;
use slack_core::{LinkRoute, NoticeTarget, WindowCommand, thread_window_key, window_parts};

/// The native window of an extra [`WinUi`]. It closes when this goes.
#[derive(Default)]
pub(super) struct Native {
    handle: Option<WindowHandle>,
    /// Rune opened it with the app (`State::demo_window`).
    hosted: bool,
    /// It closed, and core has yet to drop its conversation: its number among those that did,
    /// else 0.
    closing: u64,
    /// It was asked for again meanwhile.
    pub(super) again: bool,
}

impl Native {
    pub(super) fn is_open(&self) -> bool {
        !self.is_closing() && (self.hosted || self.handle.is_some())
    }

    pub(super) fn is_closing(&self) -> bool {
        self.closing != 0
    }

    /// It closed by itself.
    fn closed(&mut self, nth: u64) {
        self.handle = None;
        self.closing = nth;
    }

    pub(super) fn handle(&self) -> Option<WindowHandle> {
        self.handle.clone()
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        if let Some(window) = self.handle.take() {
            window.close();
        }
    }
}

/// The hooks of a conversation window, whichever way it opens.
fn spec(key: String, title: String, size: (f32, f32)) -> SharedWindowSpec<State> {
    let spec = SharedWindowSpec::new(key, title, size, view);
    let spec = match theme::titlebar(std::env::consts::OS) {
        Some(bar) => spec.titlebar(bar),
        None => spec,
    };
    spec.poll(|s, clock, tx| {
        let (own, shared) = s.poll_window(clock, tx);
        redraws(own, shared, tx)
    })
    .on_key(on_key)
    .on_focus(|s, focused, _| s.window_focus(focused))
    .on_visibility(on_visibility)
    .on_placement(on_placement)
    .on_close_request(super::background::on_close_request)
    .on_close(on_close)
    .on_open_failed(|s, why, _| {
        eprintln!("rusty-slack: a conversation window did not open: {why}");
        s.command(Command::ShowToast {
            text: "Couldn't open the window".into(),
        });
        let_go(s);
        s.in_turn_of(WinId::MAIN, State::keep_a_window);
    })
}

/// The window closed: what is typed stays, what plays or records there stops, and core lets go of
/// its conversation. Its state goes with that ([`State::windows_taken`]).
fn on_close(s: &mut State, tx: &mut Tx) {
    s.flush_drafts();
    let closed = ScreenFlags {
        window_closed: true,
        ..ScreenFlags::default()
    };
    s.record_away(closed, tx);
    s.record_orphaned(closed, tx);
    s.stop_own_clip();
    s.close_document_viewer();
    s.window_focus(false);
    tx.set_animated_images_paused(true);
    let_go(s);
}

/// The window in turn shows no more: core drops its conversation.
fn let_go(s: &mut State) {
    // None when it closed because its conversation went.
    let Some(channel) = s.channel.clone() else {
        return;
    };
    s.windows_closed += 1;
    let nth = s.windows_closed;
    s.win.native.closed(nth);
    s.command(Command::Window(WindowCommand::Close(channel)));
}

/// The conversation with its thread, below a title bar with nothing but the workspace's name. No
/// sidebar and no rail.
fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (t, dark) = themed(s, cx);
    if s.channel.is_none() || s.shows_signin() {
        return el()
            .w_full()
            .h_full()
            .fill(t.pane_bg)
            .children(nav_bar::drag_band(s.os));
    }
    let size = s.viewer.is_some().then(|| cx.window_size());
    let ends = cx.chrome_insets();
    // As much on both sides, so the name stays centred.
    let side = (cx.titlebar_inset().max(ends.leading)).max(ends.trailing);
    cx.caption_color(t.frame_text);
    // A thread's window never mounts the channel or its box.
    let beside = match s.window_thread() {
        Some(_) => el(),
        None => conversation(s, &t),
    };
    let window = shell(&t)
        .child(
            row()
                .key("title-bar")
                .w_full()
                .h(TITLE_BAR_H)
                // Clear of the window's buttons, and centred in the window.
                .px(side.max(theme::CHROME_FRAME))
                .center()
                .fill(t.frame)
                .window_drag()
                .child(
                    text(s.view.workspace_name.clone())
                        .key("window-name")
                        .font(TextStyle::new(theme::SIDEBAR_FONT, 700.0))
                        .color(t.frame_text)
                        .truncate(),
                ),
        )
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .pl(theme::CHROME_FRAME)
                .fill(t.frame)
                .child(panes(s, &t, dark, beside, s.view.pane_label.clone())),
        )
        .children(mini_player::view(s, &t, cx.window_width()));
    measured(root(window, popups(s, &t, dark, size)))
}

/// The popups of a conversation window, in the order of the main window's. A list filled line by
/// line, as there.
fn popups(s: &State, t: &Theme, dark: bool, size: Option<(f32, f32)>) -> Vec<El> {
    let pane = s.pane(Slot::Channel);
    let mut over = Vec::new();
    over.extend(bounds::area(t));
    over.extend(schedule_modal::view(s, t));
    over.extend(forward::view(s, t));
    over.extend(size.and_then(|size| viewer::view(s, t, size)));
    over.extend(day_jump::calendar(s, t, pane, dark));
    over.extend(reaction_tip::view(s, t));
    over.extend(emoji_picker::popover(s, t, false));
    over.extend(autocomplete::popover(s, t));
    over.extend(pins::popover(s, t, pane));
    over.extend(modal::delete_confirm(s, t));
    over.extend(super::file_delete::confirm(s, t));
    over.extend(modal::delete_scheduled_confirm(s, t));
    over.extend(bookmarks::confirm(s, t));
    over.extend(broadcast_confirm::view(s, t));
    over.extend(absent_confirm::view(s, t));
    over.extend(alt_confirm::view(s, t));
    over.extend(form_modal::view(s, t));
    over.extend(snippet_modal::view(s, t));
    over.extend(link_dialog::view(s, t));
    over.extend(edit_tabs::view(s, t));
    over.extend(details::confirm(s, t));
    over.extend(emoji_add::view(s, t));
    over.extend(emoji_picker::popover(s, t, true));
    over.extend(menu::view(s, t));
    over.extend(controls::popover_view(s, t));
    over.extend(controls::picker_view(s, t, dark));
    over.extend(controls::confirm_view(s, t));
    over.push(toast::over_dialog(s, t));
    over
}

impl State {
    /// "Open thread in new window": the thread alone, filling its window.
    pub(super) fn open_thread_window(&mut self, channel: &str, root: &str, tx: &mut Tx) {
        self.open_in_window(&thread_window_key(channel, root), tx);
    }

    /// "Open in new window" and Cmd+click: opens `channel` beside the main window, or brings
    /// the window it has forward.
    pub(super) fn open_in_window(&mut self, channel: &str, tx: &mut Tx) {
        let own = self.channel_window(self.active, channel);
        match own {
            Some(id) if self.win_ui(id).native.is_open() => tx.focus_window(id.key()),
            // Core's answer to the close is still to come, and would close the new one:
            // `windows_taken` opens it after that.
            Some(id) if self.win_ui(id).native.is_closing() => {
                self.win_ui_mut(id).native.again = true;
            }
            _ => self.command(Command::Window(WindowCommand::Open(channel.into()))),
        }
    }

    /// The window "Reopen last closed window" speaks of when picked in a menu: the extra one in
    /// front, else the main one.
    fn menu_window(&self) -> WinId {
        let mut all = self.extras().map(|(_, w)| w.id);
        all.find(|id| Some(*id) == self.front)
            .unwrap_or(WinId::MAIN)
    }

    /// The conversation to reopen from window `id`: that of the window of its workspace closed
    /// last that core has yet to drop, else the one core names.
    fn to_reopen(&self, id: WinId) -> Option<String> {
        let own = self.extras().find(|(_, w)| w.id == id);
        let ws = own.map_or(self.main_active(), |(ws, _)| ws);
        let closing = |w: &WinUi| w.native.is_closing() && !w.native.again;
        let all = self.extras().filter(|(i, w)| *i == ws && closing(w));
        if let Some((_, w)) = all.max_by_key(|(_, w)| w.native.closing) {
            return w.channel.clone();
        }
        let win = self.win_ui(id);
        let view = win.next.as_ref().unwrap_or(&win.view);
        view.reopen_window.clone()
    }

    /// There is a closed window to reopen in the workspace of the window in front.
    pub fn can_reopen_window(&self) -> bool {
        self.to_reopen(self.menu_window()).is_some()
    }

    /// Reopens the conversation window closed last in the workspace of the window in turn.
    pub(super) fn reopen_window(&mut self, tx: &mut Tx) {
        if let Some(channel) = self.to_reopen(self.win_id()) {
            self.open_in_window(&channel, tx);
        }
    }

    /// The menu item's pick.
    pub(super) fn reopen_from_menu(&mut self, tx: &mut Tx) {
        let id = self.menu_window();
        // As the key: not over an open dialog. One of a closed window does not count.
        self.in_turn_of(id, |s| {
            if (s.in_main() && s.closed) || !s.modal_open() {
                s.reopen_window(tx);
            }
        });
    }

    /// The window of `channel` of workspace `i`.
    fn channel_window(&self, i: usize, channel: &str) -> Option<WinId> {
        let mut all = self.extras();
        let found = all.find(|(ws, w)| *ws == i && w.channel.as_deref() == Some(channel));
        Some(found?.1.id)
    }

    /// Runs in the main window's poll, and at a wake for when it is closed: core opened a
    /// conversation ([`State::windows_taken`]), so its native window follows.
    pub(super) fn open_windows(&mut self, tx: &mut Tx) {
        self.ask_demo_window();
        let wanted = |w: &WinUi| !w.native.is_closing() && !w.native.is_open();
        let wanted: Vec<WinId> = (self.extras().filter(|(_, w)| wanted(w)))
            .map(|(_, w)| w.id)
            .collect();
        for id in wanted {
            let spec = self.window_spec(id);
            // A closed window's `Tx` opens nothing.
            let window = match &self.app {
                Some(app) => app.open_shared_window(spec),
                None => tx.open_shared_window(spec),
            };
            self.win_ui_mut(id).native.handle = Some(window);
        }
    }

    /// A window for `id`, a step off the one before it.
    fn window_spec(&mut self, id: WinId) -> SharedWindowSpec<State> {
        let zoom = self.zoom_factor();
        let screen = window_screen(None);
        let open = self.extras().filter(|(_, w)| w.native.is_open()).count();
        let w = self.win_ui(id);
        let view = w.next.as_ref().unwrap_or(&w.view);
        let conv = w.channel.as_ref().and_then(|c| view.extra.get(c));
        let title = conv.map_or_else(String::new, |c| {
            view.for_window(ConvView::clone(c)).window_title(None)
        });
        let main = main_placement();
        let area = main.as_ref().and_then(|p| p.logical_work_area());
        let screen = area.map(|(_, size)| size).or(screen);
        let size = slack_core::conversation_window_size(zoom, screen);
        let spec =
            spec(id.key(), title, size).min_size(slack_core::min_conversation_window(zoom, screen));
        match main.zip(area) {
            Some((main, area)) => spec.logical_position(slack_core::conversation_window_corner(
                main.logical_position(),
                area,
                size,
                open,
            )),
            None => spec,
        }
    }

    /// Demo only (`RUSTY_SLACK_DEMO_WINDOW`): opens `channel` in a window with the app, which
    /// `--snap --window conversation-1` draws. Only while the state is made: Rune takes no window
    /// for a snap later.
    pub fn demo_window(&mut self, channel: &str) {
        let first = WinId::FIRST;
        rune::scene_window(spec(first.key(), String::new(), (800.0, 720.0)));
        self.hosted = Some((channel.to_string(), false));
    }

    /// Asks core for the conversation of [`State::demo_window`], and gives it that window.
    fn ask_demo_window(&mut self) {
        let Some((channel, asked)) = self.hosted.clone() else {
            return;
        };
        if !asked && self.view.has_conversation(window_parts(&channel).0) {
            self.hosted = Some((channel.clone(), true));
            self.command(Command::Window(WindowCommand::Open(channel)));
        }
        if self.has_window(WinId::FIRST) {
            self.win_ui_mut(WinId::FIRST).native.hosted = true;
            self.hosted = None;
        }
    }

    /// Runs `act` in the main window, with the workspace of the window in turn as the active
    /// one, and brings it forward, opening it when it is closed. For what an extra window has no
    /// place for. Preferences, which keep what was set, close: they would hide it or refuse it.
    pub(super) fn hand_to_main(&self, act: impl FnOnce(&mut State, &mut Tx) + Send + 'static) {
        let team = self.view.team_id.clone();
        self.raise_main(move |s, tx| {
            if s.enter_workspace(&team) {
                if s.prefs.is_some() {
                    s.close_prefs();
                }
                act(s, tx);
            }
        });
    }

    /// [`State::hand_to_main`] in whichever workspace the main window shows.
    pub(super) fn raise_main(&self, act: impl FnOnce(&mut State, &mut Tx) + Send + 'static) {
        let Some(app) = &self.app else { return };
        app.update(move |s, tx| {
            if s.closed {
                s.open_main();
            } else {
                tx.focus_window("main");
            }
            act(s, tx);
            s.dialog_focus(tx);
        });
    }

    /// Follows a link of the conversation in this window's own. False when it leads elsewhere.
    pub(super) fn follow_here(&mut self, to: &LinkRoute) -> bool {
        match to {
            LinkRoute::Open {
                team,
                channel,
                ts,
                thread_ts,
            } if team.as_ref().is_none_or(|t| *t == self.view.team_id)
                && self.shows_link(channel, thread_ts.as_deref()) =>
            {
                self.show_here(channel.clone(), ts.clone(), thread_ts.clone());
                true
            }
            _ => false,
        }
    }

    /// Whether a link into `channel`, and into thread `root` of it, is this window's to show.
    fn shows_link(&self, channel: &str, root: Option<&str>) -> bool {
        let own = self.channel.as_deref().map(window_parts);
        own.is_some_and(|(own, only)| own == channel && only.is_none_or(|t| root == Some(t)))
    }

    /// Shows message `ts` of this window's conversation, or its thread `thread_ts`.
    fn show_here(&mut self, channel: String, ts: Option<String>, thread_ts: Option<String>) {
        // A jump to it would close the thread that is all this window shows.
        let first = ts
            .as_deref()
            .is_some_and(|t| self.window_thread() == Some(t));
        match (ts, thread_ts) {
            (Some(ts), thread_ts) if !first => self.command(Command::JumpToMessage {
                channel,
                ts,
                thread_ts,
            }),
            (_, Some(ts)) => self.command(Command::OpenThread { channel, ts }),
            (_, None) => {}
        }
    }

    /// A click on a notification about a thread that has its own window, or about a
    /// conversation that has one and is not in the main one: that window comes forward and
    /// shows it. False for any other.
    pub fn notice_in_window(&mut self, team: &str, target: &NoticeTarget, tx: &mut Tx) -> bool {
        let (channel, root) = match target {
            NoticeTarget::Conversation { channel, thread_ts }
            | NoticeTarget::Message {
                channel, thread_ts, ..
            } => (channel, thread_ts),
            NoticeTarget::Later => return false,
        };
        let shown = !self.closed
            && self.view.team_id == team
            && self.view.selected.as_ref() == Some(channel)
            && self.conversation_drawn();
        let ws = (self.workspaces.iter()).position(|w| w.view.team_id == team);
        let own = |key: &str| {
            let id = ws.and_then(|i| self.channel_window(i, key));
            id.filter(|id| self.win_ui(*id).native.is_open())
        };
        let thread = root.as_deref().map(|t| thread_window_key(channel, t));
        let thread = thread.and_then(|key| own(&key));
        let Some(id) = thread.or_else(|| own(channel).filter(|_| !shown)) else {
            return false;
        };
        tx.focus_window(id.key());
        self.in_turn_of(id, |s| s.show_target_here(target.clone()));
        true
    }

    /// Shows `target`, of this window's conversation.
    pub(super) fn show_target_here(&mut self, target: NoticeTarget) {
        match target {
            NoticeTarget::Conversation { channel, thread_ts } => {
                self.show_here(channel, None, thread_ts);
            }
            NoticeTarget::Message {
                channel,
                ts,
                thread_ts,
            } => self.show_here(channel, Some(ts), thread_ts),
            NoticeTarget::Later => {}
        }
    }
}
