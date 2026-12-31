//! Workspace and rail management: adding, switching and removing workspaces, sign-out.

use super::theme::{RAIL_SELF_SIZE, RAIL_TILE_H, RAIL_TILE_W};
use super::workspace_menu::WhichMenu;
use super::{Signin, Slot, State, Workspace, WsUi, modal, rail};
use rune::Tx;
use slack_auth::SessionStore;
use slack_core::arrange::{Side, stepped};
use slack_core::{
    Command, Core, LeftOutCommand, RailKey, active_after_remove, ordered_workspaces, rail_target,
};
use std::path::PathBuf;

impl State {
    /// Adds `cores` and makes the one of `preferred` (a team id) active, else the first.
    /// `on_screen`: there is a window to show it in.
    pub(super) fn add_cores(&mut self, cores: Vec<Core>, preferred: Option<&str>, on_screen: bool) {
        let first = self.workspaces.len();
        self.placing_cores = true;
        for core in cores {
            self.add_core(core);
        }
        self.placing_cores = false;
        let pick = self
            .team_ids()
            .iter()
            .position(|t| Some(t.as_str()) == preferred);
        self.active = pick.unwrap_or(first);
        self.sync_focus();
        if on_screen {
            self.workspace_shown();
        }
    }

    pub(super) fn team_ids(&self) -> Vec<String> {
        let teams = self.workspaces.iter().map(|w| w.view.team_id.clone());
        teams.collect()
    }

    /// Puts the workspaces in the saved order: the one place their indices change, the active
    /// one staying active. Returns where the one at `at` went. `sessions.json` keeps its order.
    fn arrange_workspaces(&mut self, at: usize) -> usize {
        let order = ordered_workspaces(&self.team_ids(), &self.settings);
        let mut held: Vec<Option<Workspace>> = std::mem::take(&mut self.workspaces)
            .into_iter()
            .map(Some)
            .collect();
        self.workspaces = order.iter().filter_map(|&i| held[i].take()).collect();
        let to = |old| order.iter().position(|&i| i == old).unwrap_or(old);
        self.active = to(self.active);
        to(at)
    }

    /// Puts workspace `team` next to `anchor` on the rail, for good.
    pub(super) fn move_workspace(&mut self, team: &str, anchor: &str, side: Side) {
        let teams = self.team_ids();
        self.change_settings(|s| slack_core::move_workspace(s, &teams, team, anchor, side));
        self.arrange_workspaces(self.active);
    }

    /// Where a one step move takes the active workspace; `None` at that end.
    pub(super) fn workspace_step(&self, up: bool) -> Option<(String, String, Side)> {
        let teams = self.team_ids();
        let team = teams.get(self.active)?;
        let (anchor, side) = stepped(&teams, team, up)?;
        Some((team.clone(), anchor, side))
    }

    /// How many workspaces the rail has.
    pub(super) fn workspace_count(&self) -> usize {
        self.workspaces.len()
    }

    /// Appends `core` as a workspace; returns its index.
    pub(super) fn add_core(&mut self, core: Core) -> usize {
        self.put_core(core, None)
    }

    /// Takes `core` in place of the workspace of `team` (same rail position), else appends it;
    /// returns its index.
    pub(super) fn add_or_replace_core(&mut self, core: Core, team: &str) -> usize {
        let at = (!team.is_empty())
            .then(|| self.workspaces.iter().position(|w| w.view.team_id == team))
            .flatten();
        if at.is_some() {
            self.rail_menu = None;
            self.confirm_sign_out = None;
        }
        self.put_core(core, at)
    }

    pub(super) fn put_core(&mut self, core: Core, at: Option<usize>) -> usize {
        self.prefs = None;
        let view = core.view();
        self.drafts.forget(&view.team_id);
        // Before a search can run.
        let left_out = self.settings.search_excluded(&view.team_id);
        if !left_out.is_empty() {
            core.send(Command::LeftOut(LeftOutCommand::Channels(
                left_out.to_vec(),
            )));
        }
        let ws = Workspace {
            core,
            ui: WsUi::new(self.image_cache.clone()),
        };
        let i = match at {
            Some(i) => {
                let team = self.workspaces[i].view.team_id.clone();
                self.drop_clips(&team, None);
                self.release_sends(&team);
                let mut old = std::mem::replace(&mut self.workspaces[i], ws);
                self.workspaces[i].ui.take_typed(&mut old.ui);
                i
            }
            None => {
                self.workspaces.push(ws);
                self.workspaces.len() - 1
            }
        };
        self.take_view_at(i, view);
        let i = self.arrange_workspaces(i);
        self.update_badge();
        i
    }

    /// Makes workspace `i` the active one. The old one reports its list scrolled away, so it
    /// marks nothing read while hidden; the new one reports its list again. Returns whether a
    /// search menu was open: its input holds Rune's focus by a key the new workspace's input
    /// shares, so the caller with a transaction blurs it.
    pub(super) fn set_active(&mut self, i: usize) -> bool {
        if i >= self.workspaces.len() || i == self.active {
            return false;
        }
        if let Some(channel) = self.view.selected.clone() {
            let state = (channel.clone(), None);
            if self.open.reported.as_ref() != Some(&state) {
                self.open.reported = Some(state);
                self.command(Command::ScrolledAway { channel });
            }
        }
        self.tell_seen(self.pane(Slot::Channel), None);
        self.release_toast();
        self.set_held(false);
        self.clear_pref_searches();
        self.drop_emoji_add();
        self.stop_add_people_lookup();
        let cleanup_stopped = self.drop_cleanup();
        self.close_clip_viewer();
        self.leave_clip();
        // A save still out says how it went in the workspace switched to.
        self.leave_sent_profile_edit();
        if self.view.group.is_some() {
            self.command(Command::CloseGroup);
        }
        // As on leaving the channel: nothing waits to be sent on the way back.
        self.confirm_absent = None;
        self.confirm_alt = None;
        self.tabs_dialog = None;
        self.drafts.switched();
        self.close_document_viewer();
        // Menus and pickers are the old workspace's: they do not wait for the way back.
        self.drop_app_popups();
        self.menu = None;
        self.picker = None;
        self.search.controls.close();
        self.files_ui.close_picker();
        let menu_was_open = self.menu_closed();
        // Its pill goes with the panes, and would clear the new workspace's.
        self.reaction_tip = None;
        self.reaction_due = None;
        let list = self.side_list_name();
        self.places.opened();
        self.active = i;
        self.folding.clear();
        self.hold.rows.clear();
        self.arrange.clear();
        self.leave_side_list(list == self.side_list_name());
        self.rail_menu = None;
        self.recent_open = false;
        self.confirm_sign_out = None;
        self.sync_focus();
        #[cfg(target_os = "macos")]
        self.update_app_menu();
        self.tell_held();
        // Its panes mount as the window is now: nothing to swap.
        self.fit_panes();
        self.open.layout_full = self.pane_full();
        self.report_read(self.pane(Slot::Channel));
        self.workspace_shown();
        if let Some(run) = cleanup_stopped {
            self.command(Command::Cleanup(slack_core::CleanupCommand::Stopped(run)));
        }
        self.save_active_team();
        self.prefs_theme_moved();
        menu_was_open
    }

    /// [`State::set_active`] with a transaction at hand: the old search menu's focus goes,
    /// and a dialog of the new workspace gets the focus it asked for.
    pub(super) fn switch_to(&mut self, i: usize, tx: &mut Tx) {
        // What is dragged belongs to the old one.
        if i != self.active && tx.is_app_dragging() {
            tx.cancel_pointer();
        }
        if self.set_active(i) {
            tx.blur();
        }
        self.dialog_focus(tx);
    }

    /// Remembers the active workspace for the next start (a real account only).
    pub(super) fn save_active_team(&mut self) {
        if let Some(team) = self.ws().map(|w| w.view.team_id.clone()) {
            self.change_settings(|s| s.active_team = Some(team));
        }
    }

    /// A press on the tile of `team`: another workspace becomes active, the active one opens
    /// its menu.
    pub(super) fn tile_pressed(&mut self, team: &str, tx: &mut Tx) {
        let Some(i) = self.team_ids().iter().position(|t| t == team) else {
            return;
        };
        if i == self.active {
            self.open.msg_focus = None;
            self.rail_menu = Some(WhichMenu::Workspace);
        } else {
            self.switch_to(i, tx);
        }
    }

    /// A rail key (Cmd+1..9, Ctrl+Tab, Ctrl+Shift+Tab) switches workspace.
    pub(super) fn rail_key(&mut self, key: RailKey, tx: &mut Tx) -> bool {
        match rail_target(self.active, self.workspaces.len(), key) {
            Some(i) => {
                self.switch_to(i, tx);
                true
            }
            None => false,
        }
    }

    /// Takes workspace `i` off the rail. The active one passing on makes the next (the one now at
    /// its index, else the last) active and gives it the focus and read report.
    pub(super) fn remove_workspace(&mut self, i: usize) {
        self.drop_clips(&self.workspaces[i].view.team_id.clone(), None);
        let gone = self.workspaces.remove(i);
        self.withdraw_notifications(&gone.core);
        self.release_sends(&gone.view.team_id);
        self.rail_menu = None;
        self.recent_open = false;
        self.confirm_sign_out = None;
        let was_active = i == self.active;
        self.active = active_after_remove(self.active, i, self.workspaces.len());
        if was_active {
            self.folding.clear();
            self.hold.rows.clear();
            self.arrange.clear();
            self.leave_side_list(false);
            self.blur_on_mount(gone.ui.search.lost_menu);
            self.sync_focus();
            self.report_read(self.pane(Slot::Channel));
            self.workspace_shown();
            self.prefs_theme_moved();
        }
        self.save_active_team();
        self.update_badge();
    }

    /// Takes the workspaces off the rail that the policy drops (no saved session while another
    /// exists, or the user signed out), last first so the indices stay valid.
    pub(super) fn apply_rail_policy(&mut self) {
        for i in self.rail_policy().remove.into_iter().rev() {
            self.remove_workspace(i);
        }
    }

    /// The sign-in screen shows: no workspace, or the only one has no session.
    pub(super) fn shows_signin(&self) -> bool {
        self.rail_policy().show_signin
    }

    /// A workspace with a session: what the tray and the app menu offer depends on it.
    pub fn signed_in(&self) -> bool {
        self.has_workspace() && !self.shows_signin()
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
        // It may be replaced or left behind, and there is no transaction to blur with.
        let menu_was_open = self.search_menu_open();
        // The new core reads what was typed from the same cache.
        if let Some(old) = self.workspaces.iter().find(|w| w.view.team_id == team) {
            old.core.flush_drafts();
        }
        let core = Core::launch_team(
            data_dir,
            team.to_string(),
            sessions,
            tz,
            self.downloads.clone(),
            self.settings.prefs(),
            self.core_wake(),
        );
        let i = self.add_or_replace_core(core, team);
        // A session Slack ended took its core's record of what is delivered with it.
        self.notifier.adopt_delivered();
        if i == self.active {
            self.sync_focus();
            self.report_read(self.pane(Slot::Channel));
            self.save_active_team();
        } else {
            self.set_active(i);
        }
        self.blur_on_mount(menu_was_open);
    }

    /// Asks to sign out of the active workspace: the menu gives way to the confirm.
    pub(super) fn ask_sign_out(&mut self, tx: &mut Tx) {
        self.rail_menu = None;
        self.confirm_sign_out = self.ws().map(|w| w.view.team_id.clone());
        if let Some(team) = self.confirm_sign_out.clone() {
            self.sign_out_asked(&team);
        }
        tx.focus(modal::SIGN_OUT_KEY, true);
    }

    /// The name of the workspace the sign-out confirm asks about.
    pub(super) fn sign_out_name(&self) -> Option<String> {
        let team = self.confirm_sign_out.as_ref()?;
        let w = self.workspaces.iter().find(|w| &w.view.team_id == team)?;
        Some(w.view.workspace_name.clone())
    }

    pub(super) fn cancel_sign_out(&mut self) {
        self.confirm_sign_out = None;
    }

    /// Signs out for good, the only way there is: the workspace's recordings go first, then the
    /// core forgets the session and reports `SignedOut { by_user }`, which takes the tile off.
    pub(super) fn sign_out_confirmed(&mut self, tx: &mut Tx) {
        // Only the active workspace is ever asked about (`set_active` closes the confirm).
        let Some(team) = self.confirm_sign_out.clone() else {
            return;
        };
        if self.forget_recordings(&team) {
            self.confirm_sign_out = None;
            self.drop_clips(&team, None);
            self.forget_clip_speeds(&team);
            self.command(Command::SignOut);
            // The last one: its window becomes the sign-in screen.
            if self.workspaces.len() == 1 {
                tx.focus_when_shown("sign-in", tx.focus_visible());
            }
        }
    }

    /// Your avatar and presence at the bottom of the rail.
    pub(super) fn self_tile(&self) -> rail::SelfTile {
        rail::SelfTile {
            avatar: self
                .view
                .self_avatar
                .as_ref()
                .and_then(|k| self.image_sized(k, RAIL_SELF_SIZE)),
            initial: self.view.self_initial.clone(),
            presence: self.view.self_presence,
            paused: self.view.dnd_badge,
            name: self.view.self_name.clone(),
        }
    }

    /// What every tile draws, in rail order.
    pub(super) fn tiles(&self) -> Vec<rail::TileData> {
        (0..self.workspaces.len())
            .map(|i| {
                let v = &self.workspaces[i].view;
                let icon = v
                    .workspace_icon
                    .as_ref()
                    .and_then(|k| self.image_in(i, k, RAIL_TILE_W.max(RAIL_TILE_H)));
                rail::TileData::new(v, icon, i == self.active)
            })
            .collect()
    }

    /// Whether the "+" works: not in the demo, under Claude Code or while the helper runs.
    pub(super) fn can_add_workspace(&self) -> bool {
        // A unit test has no app handle, so its click starts no helper.
        let agent = !cfg!(test) && std::env::var_os("CLAUDECODE").is_some();
        !self.demo && !agent && self.signin != Signin::Running
    }
}
