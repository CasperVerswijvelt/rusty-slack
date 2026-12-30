//! The clip whose message is away: whether it is, what leaving does, and what its bar shows
//! and does. Nothing here draws.

use super::{At, ClipSource, ClipView, fold_key, gone};
use crate::ui::side_pane::profile_shown;
use crate::ui::{Pane, Slot, State, WinId};
use slack_core::clip::{clip_gone, clip_info};
use slack_core::{ClipKey, ClipKind, ClipLoadState, ImagePreview, NoticeTarget, Status};

/// What the bar of an away clip shows.
pub struct ClipBar {
    /// The workspace of the clip, whose pictures `poster` is among.
    pub team: String,
    pub poster: Option<ImagePreview>,
    pub sender: String,
    pub title: String,
    pub kind: ClipKind,
    /// Loading, playing or paused.
    pub clip: ClipView,
}

impl State {
    /// A video's card goes with file previews, and folds.
    fn card_gone(&self, kind: ClipKind, pane: Pane, key: &ClipKey) -> bool {
        kind == ClipKind::Video
            && (!self.settings.file_previews
                || self.is_folded(&fold_key(&key.ts, &key.file_id), pane))
    }

    /// Whether the message of the clip under way is off screen. `None` while its list has not
    /// yet said which rows it shows. A recording's preview is never away. Ask in the turn of the
    /// clip's window.
    pub(super) fn clip_away(&self) -> Option<bool> {
        let p = self.clips.playing.as_ref()?;
        let ClipSource::Message(key) = &p.at.source else {
            return Some(false);
        };
        let pane = p.at.pane;
        if p.at.team != self.view.team_id {
            return Some(true);
        }
        let large = self.viewer.as_ref().is_some_and(|v| {
            v.is_video() && self.viewer_pane == pane && v.file_id == key.file_id && v.ts == key.ts
        });
        if large {
            return Some(false);
        }
        if pane.is_card() {
            let gone = self.card_gone(p.kind, pane, key);
            return match p.thread.as_deref() {
                Some(root) if !gone => self.card_clip_away(pane, root, key),
                _ => Some(true),
            };
        }
        let drawn = match &p.thread {
            None => {
                self.conv(pane).selected.as_deref() == Some(key.channel.as_str())
                    && self.conversation_drawn()
            }
            Some(root) => {
                let thread = self.conv(pane).thread.as_ref();
                thread.is_some_and(|t| t.channel == key.channel && t.root_ts == *root)
                    && !self.conv_ui(pane).thread_dismissed
                    && profile_shown(self).is_none()
            }
        };
        if !drawn || self.card_gone(p.kind, pane, key) {
            return Some(true);
        }
        // Emptied as its list unmounts (`list_unmounted`), so these are the drawn list's.
        let shown = self.conv_ui(pane).shown(pane.slot);
        (!shown.is_empty()).then(|| !shown.contains(&key.ts))
    }

    /// Opens the bar for a clip that plays or loads away, and ends it once the message is back.
    /// True when it flips.
    pub(in crate::ui) fn check_clip_away(&mut self) -> bool {
        // By the clip's window, whichever one has the turn.
        let win = self.clip_window();
        win.is_some_and(|win| self.in_turn_of(win, State::check_clip_away_here))
    }

    fn check_clip_away_here(&mut self) -> bool {
        let Some(away) = self.clip_away() else {
            return false;
        };
        let Some(p) = self.clips.playing.as_mut() else {
            return false;
        };
        let bar = away && (p.bar || !p.paused);
        std::mem::replace(&mut p.bar, bar) != bar
    }

    /// A list of `pane` in the workspace of `team` unmounted: the rows it showed say nothing
    /// about the next one.
    pub(in crate::ui) fn list_unmounted(&mut self, team: &str, pane: Pane) {
        let Some(i) = self.workspaces.iter().position(|w| w.view.team_id == team) else {
            return;
        };
        self.at(i, |s| {
            s.flash_list_unmounted(pane);
            let ui = s.conv_ui_mut(pane);
            match pane.slot {
                Slot::Channel => ui.shown_rows.clear(),
                Slot::Thread => ui.shown_replies.clear(),
                Slot::Card(_) => ui.shown_cards.clear(),
            }
        });
    }

    /// Stops the clip for good: its own large view closes, one of another video stays.
    pub(super) fn end_clip(&mut self) {
        let Some(win) = self.clip_window() else {
            return;
        };
        self.in_turn_of(win, |s| {
            let playing = s.clips.playing.as_ref();
            if let Some(p) = playing
                && let Some(key) = p.at.source.message()
                && s.viewer_on(p.at.pane, &key.file_id)
            {
                s.close_clip_viewer();
            }
            s.free_clip();
        });
    }

    /// Called after a window took its view, with its workspace the active one: stops a clip
    /// whose message is gone, frees one left behind, and follows core's load of it. Only the
    /// view of the clip's window says where its message is; the load is the workspace's, so any
    /// of its views may answer it.
    pub(in crate::ui) fn clip_view_taken(&mut self) {
        let view = self.view.clone();
        self.clip_viewer_view_taken(&view);
        let here = self.win.id;
        let Some(p) = self
            .clips
            .playing
            .as_mut()
            .filter(|p| p.at.team == view.team_id)
        else {
            return;
        };
        // A recording is not in the view: `State::check_playback` stops it.
        let Some(key) = p.at.source.message() else {
            return;
        };
        let win = p.at.pane.win;
        let own = win == here;
        let thread = p.thread.as_deref();
        let load = view.clip_load.as_ref().filter(|l| l.key == *key);
        // `Gone` counts also once the player is there.
        if matches!(view.status, Status::SignedOut { .. } | Status::NoSession)
            || load.is_some_and(|l| matches!(l.state, ClipLoadState::Gone))
            || (own && clip_gone(&view, thread, key))
        {
            self.end_clip();
            return;
        }
        // The row's words, while it is loaded: a name may arrive late.
        let rows = match thread {
            _ if !own => None,
            None => (view.selected.as_deref() == Some(key.channel.as_str()))
                .then_some(&view.open.messages),
            Some(root) => view
                .thread
                .as_ref()
                .filter(|t| t.channel == key.channel && t.root_ts == root)
                .map(|t| &t.rows),
        };
        if let Some(info) = rows.and_then(|r| clip_info(r, &key.ts, &key.file_id)) {
            p.info = Some(info);
        }
        let left = own && gone(&view, p.at.pane, p.thread.as_deref(), key);
        if left && !p.stays() {
            self.free_clip();
            return;
        }
        let answer = load.filter(|l| Some(l.seq) != p.seen && p.player.is_none());
        match answer.map(|l| &l.state) {
            Some(ClipLoadState::Ready(path)) => self.start_player(path),
            Some(ClipLoadState::Failed) => {
                self.free_clip();
                let text = "Couldn't load the clip".to_string();
                self.in_turn_of(win, |s| s.toast_on_screen(text));
            }
            Some(ClipLoadState::TooLarge) => self.cant_play(),
            Some(ClipLoadState::Gone | ClipLoadState::Loading) | None => {}
        }
    }

    /// The user leaves where the clip of the window in turn is: one paused with no bar, and a
    /// recording, is freed.
    pub(in crate::ui) fn leave_clip(&mut self) {
        let here = self.win.id;
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(|p| p.at.pane.win == here && !p.stays()) {
            self.free_clip();
        }
    }

    /// The window in turn closes: its clip stops, one in another window goes on.
    pub(in crate::ui) fn stop_own_clip(&mut self) {
        self.close_clip_viewer();
        if self.clip_window() == Some(self.win.id) {
            self.free_clip();
        }
    }

    /// Leaves a clip of the channel's list: something else takes the list's place.
    pub(in crate::ui) fn stop_channel_clip(&mut self) {
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(|p| p.at.pane == self.pane(Slot::Channel)) {
            self.close_clip_viewer();
            self.leave_clip();
        }
    }

    /// Window `win` of `team` changed its channel: its clip is left, and no other of it is
    /// remembered.
    pub(in crate::ui) fn forget_clips(&mut self, team: &str, win: WinId) {
        // The large view may show a clip that ended.
        if self.view.team_id == team && self.win.id == win {
            self.close_clip_viewer();
        }
        let playing = self.clips.playing.as_ref();
        if playing.is_some_and(|p| p.at.team == team && p.at.pane.win == win) {
            self.leave_clip();
        }
        let kept = &mut self.clips.kept;
        kept.retain(|at, _| at.team != team || at.pane.win != win);
    }

    /// Window `win` of `team` goes, or (`None`) the whole workspace or its core: its clip stops
    /// and none is remembered.
    pub(in crate::ui) fn drop_clips(&mut self, team: &str, win: Option<WinId>) {
        let of = |at: &At| at.team == team && win.is_none_or(|w| at.pane.win == w);
        if self.view.team_id == team && win.is_none_or(|w| self.win.id == w) {
            self.close_clip_viewer();
        }
        if self.clips.playing.as_ref().is_some_and(|p| of(&p.at)) {
            self.free_clip();
        }
        self.clips.kept.retain(|at, _| !of(at));
    }

    /// What the bar of the window in turn shows, `Some` only while it is to be open.
    pub fn clip_bar(&self) -> Option<ClipBar> {
        let own = |p: &&super::Playing| p.bar && p.at.pane.win == self.win.id;
        let p = self.clips.playing.as_ref().filter(own)?;
        let info = p.info.as_ref()?;
        Some(ClipBar {
            team: p.at.team.clone(),
            poster: info.poster.clone(),
            sender: info.sender.clone(),
            title: info.title.clone(),
            kind: p.kind,
            clip: p.view(self.shown_speed(&p.at)),
        })
    }

    // The bar's actions act on the clip under way, whatever workspace is active.

    /// Play or pause; a press while it loads stops the load.
    pub fn press_bar_clip(&mut self) {
        let Some(at) = self.clips.playing.as_ref().map(|p| p.at.clone()) else {
            return;
        };
        if !self.stop_load(&at) && !self.mic_busy() {
            self.toggle_playing(&at);
        }
    }

    pub fn seek_bar_clip(&mut self, seconds: f64) {
        if let Some(p) = &self.clips.playing {
            self.seek_at_place(p.at.clone(), None, seconds);
        }
    }

    /// As a drag of the message's own position bar; [`State::end_bar_drag`] lets go.
    pub fn drag_bar_clip(&mut self, seconds: f64) {
        if let Some(at) = self.clips.playing.as_ref().map(|p| p.at.clone()) {
            self.hold_for_drag(&at, seconds);
            self.seek_at_place(at, None, seconds);
        }
    }

    pub fn end_bar_drag(&mut self) {
        self.end_clip_drag();
    }

    pub fn step_bar_clip(&mut self, forward: bool) {
        if let Some(p) = &self.clips.playing {
            let step = if forward {
                super::SEEK_STEP
            } else {
                -super::SEEK_STEP
            };
            let to = p.position() + step;
            self.seek_bar_clip(to);
        }
    }

    pub fn next_bar_speed(&mut self) {
        if let Some(p) = &self.clips.playing {
            self.next_speed_at(p.at.clone());
        }
    }

    pub fn toggle_bar_sound(&mut self) {
        if let Some(p) = &self.clips.playing {
            self.toggle_sound_at(p.at.clone());
        }
    }

    /// Stops the clip; its position stays while its conversation is open.
    pub fn close_clip_bar(&mut self) {
        self.free_clip();
    }

    /// Opens the clip's message, as a click on a notification about it would.
    pub fn go_to_clip_message(&mut self) {
        let Some(p) = &self.clips.playing else {
            return;
        };
        let ClipSource::Message(key) = &p.at.source else {
            return;
        };
        let (team, channel) = (p.at.team.clone(), key.channel.clone());
        let target = match &p.thread {
            // A root in its thread: opening the thread shows it.
            Some(root) if *root == key.ts => NoticeTarget::Conversation {
                channel,
                thread_ts: Some(root.clone()),
            },
            thread => NoticeTarget::Message {
                channel,
                ts: key.ts.clone(),
                thread_ts: thread.clone(),
            },
        };
        let (key, kind, mut pane) = (key.clone(), p.kind, p.at.pane);
        let root_clip = p.thread.as_ref() == Some(&key.ts);
        // A card's clip shows in the thread pane from here on: the bar closes there.
        if pane.is_card() {
            pane = self.pane(Slot::Thread);
            if let Some(p) = self.clips.playing.as_mut() {
                p.at.pane = pane;
            }
        }
        if root_clip {
            self.ask_reveal(key.clone());
        }
        // A folded card leaves the bar where it is.
        if !self.card_gone(kind, pane, &key) {
            self.keep_bar_focus(key);
        }
        if self.in_main() {
            self.notice_clicked(&team, target);
        } else {
            self.show_target_here(target);
        }
    }
}
