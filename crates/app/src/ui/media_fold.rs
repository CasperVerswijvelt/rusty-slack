//! Folding pictures and previews away: the caret, `/collapse` and `/expand`, and the setting.
//! Core decides what is folded ([`slack_core::Folds`]); this eases the rows and stops clips.

use super::{Pane, Slot, State};
use rune::Tx;
use slack_core::ViewState;
use std::collections::HashSet;

impl State {
    /// Whether the picture `key` (`ts|id`) of `pane` is folded away.
    pub(super) fn is_folded(&self, key: &str, pane: Pane) -> bool {
        let show = self.settings.show_media;
        self.folds.is_folded(self.fold_channel(pane), key, show)
    }

    /// The conversation `pane` shows; a thread pane that is closing still shows its own.
    fn fold_channel(&self, pane: Pane) -> &str {
        match pane.slot {
            Slot::Channel | Slot::Card(_) => self.pane_channel(pane),
            Slot::Thread => self.thread_shown(pane).map(|t| t.channel.as_str()),
        }
        .unwrap_or_default()
    }

    /// Folds the picture `key` away, or brings it back ([`State::glide_row`]).
    pub(super) fn toggle_fold(&mut self, key: &str, pane: Pane, tx: &mut Tx) {
        let channel = self.fold_channel(pane).to_string();
        self.folds.toggle(&channel, key);
        if self.is_folded(key, pane) {
            self.pause_folded_clip(key);
        }
        self.glide_row(key.split('|').next().unwrap_or_default(), pane, tx);
    }

    /// `/collapse` and `/expand`: folds or opens every picture of a conversation, once per
    /// command.
    pub(super) fn take_fold_all(&mut self, view: &ViewState) {
        let Some(all) = view.fold_all.as_ref() else {
            return;
        };
        if self.folds.take(all) && all.folded {
            self.pause_collapsed_clip();
        }
    }

    /// Preferences: whether pictures show where no command said otherwise, in every workspace.
    pub(super) fn set_show_media(&mut self, on: bool, tx: &mut Tx) {
        self.change_settings(|s| s.show_media = on);
        for i in 0..self.workspaces.len() {
            self.at(i, |s| {
                s.folds.setting_changed();
                s.pause_collapsed_clip();
            });
        }
        self.ease_folds(None, tx);
    }

    /// Pictures that just folded or opened on screen, those of the conversation a command named
    /// or else of the ones the setting decides: the rows in sight ease as after a single fold
    /// ([`State::toggle_fold`]), and a list scrolled up keeps its place. False when no list
    /// shows one.
    pub(super) fn ease_folds(&mut self, command: Option<&str>, tx: &mut Tx) -> bool {
        let mut glide = HashSet::new();
        for (pane, pinned, rows) in [
            (
                self.pane(Slot::Channel),
                self.open.at_bottom != Some(false),
                &self.open.shown_rows,
            ),
            (
                self.pane(Slot::Thread),
                self.thread_at_bottom(self.pane(Slot::Thread)) != Some(false),
                &self.open.shown_replies,
            ),
        ] {
            let changed = self.pane_channel(pane).is_some_and(|c| match command {
                Some(named) => c == named,
                None => self.folds.follows_setting(c),
            });
            if !changed {
                continue;
            }
            glide.extend(rows.iter().cloned());
            // The second row: the first may start above the list, and its picture going would
            // take what is being read with it.
            let drawn = self.pane_info(pane).into_iter().flat_map(|p| p.rows);
            let mut drawn = drawn.filter(|m| rows.contains(&m.ts));
            let first = drawn.next();
            if let Some(row) = drawn.next().or(first).filter(|_| !pinned) {
                tx.keep_on_screen(format!("{}{}", pane.prefix(), row.key()));
            }
        }
        let shown = !glide.is_empty();
        if shown {
            self.open.saved_glide = glide;
        }
        shown
    }
}
