//! The sidebar's and the thread pane's widths: saved when a resize ends, and drawn as
//! `slack_core::pane_widths` limits them to the window. One of each for every workspace.

use super::side_pane::right_pane_open;
use super::{State, theme};
use slack_core::{Settings, SidePane};
use std::path::Path;

const SIDEBAR: usize = 0;
const THREAD: usize = 1;

impl State {
    /// Reads the settings saved in `dir`, where changes go from now on, and takes their widths.
    pub fn load_settings(&mut self, dir: &Path) {
        self.settings = Settings::load(dir);
        self.settings_dir = Some(dir.to_path_buf());
        self.fit_panes();
        self.apply_spell_languages();
    }

    /// The sidebar's saved width and its limits.
    pub(super) fn sidebar_pane(&self) -> SidePane {
        SidePane {
            saved: self.settings.sidebar_width,
            default: theme::SIDEBAR_W,
            min: theme::SIDEBAR_MIN_W,
            max: theme::SIDEBAR_MAX_W,
            // The split's own minimum, so a dragged sidebar does not jump back.
            main_min: theme::MAIN_MIN_W,
        }
    }

    /// The widths `[sidebar, thread]` are drawn at in this window.
    fn pane_targets(&self) -> [f32; 2] {
        let sidebar = self.sidebar_pane();
        let thread = SidePane {
            saved: self.settings.thread_width,
            default: theme::THREAD_W,
            min: theme::THREAD_MIN_W,
            max: theme::THREAD_MAX_W,
            main_min: theme::CHANNEL_MIN_W,
        };
        slack_core::pane_widths(
            self.frame.card_w,
            sidebar,
            self.frame.sidebar.is_open(),
            thread,
        )
    }

    /// What the split view keeps for its message column (`SplitView::main_min_width`). A list the
    /// rail selected (DMs, Activity, Later) is the sidebar: it gives up room to the message area
    /// last, so choosing it always shows it.
    pub(super) fn split_main_min(&self) -> f32 {
        if self.side_kind().is_some() {
            theme::MAIN_MIN_W * 0.75
        } else {
            theme::MAIN_MIN_W
        }
    }

    /// Gives each pane the width it has in this window, unless the user is moving it. True when
    /// one changed.
    pub(super) fn fit_panes(&mut self) -> bool {
        let before = [self.frame.sidebar.width(), self.open.thread_pane.width()];
        // The sidebar first: the thread's room follows from its width.
        if !self.frame.pane_moved[SIDEBAR] && !self.frame.sidebar.is_resizing() {
            let w = self.pane_targets()[SIDEBAR];
            self.frame.sidebar.set_width(w);
        }
        if !self.frame.pane_moved[THREAD] && !self.open.thread_pane.is_resizing() {
            let w = self.pane_targets()[THREAD];
            self.open.thread_pane.set_width(w);
        }
        before != [self.frame.sidebar.width(), self.open.thread_pane.width()]
    }

    /// The sidebar's edge moved by a user resize.
    pub(super) fn sidebar_width_changed(&mut self) {
        self.frame.pane_moved[SIDEBAR] = true;
        // A step that leaves the split no room beside the thread closes its pane, and the thread
        // then takes the area here. The pane follows the view again, or the thread would be
        // missing once there is room.
        let open = right_pane_open(&self.view);
        self.open.thread_pane.set_open(open);
        self.save_widths(false);
    }

    /// The edge of the thread pane moved by a user resize. A drag within `THREAD_SNAP` of the
    /// default width snaps to it (Slack's `BaseResizer`); arrow keys and double click do not.
    pub(super) fn thread_width_changed(&mut self, width: f32) {
        let default = self.open.thread_pane.default_width();
        if self.open.thread_pane.is_resizing() && (width - default).abs() <= theme::THREAD_SNAP {
            self.open.thread_pane.set_width(default);
        }
        self.frame.pane_moved[THREAD] = true;
        // A key or a double click, which the split may have cut short.
        self.save_widths(!self.open.thread_pane.is_resizing());
    }

    /// Saves what the user resized and has let go of: at once for a key or a double click, at the
    /// release for a drag. A width back where it was is not a change; the default saves none.
    /// `at_once` for a change no drag made. True when a resize ended.
    pub(super) fn save_widths(&mut self, at_once: bool) -> bool {
        let split = at_once.then_some((self.frame.card_w, self.split_main_min()));
        let targets = self.pane_targets();
        let mut picks = [None; 2];
        let mut ended = false;
        // Copies: the flags are cleared along the way.
        let panes = [self.frame.sidebar, self.open.thread_pane];
        for (i, pane) in panes.into_iter().enumerate() {
            if !self.frame.pane_moved[i] || pane.is_resizing() {
                continue;
            }
            self.frame.pane_moved[i] = false;
            ended = true;
            let w = pane.width();
            if w != targets[i].round() {
                picks[i] = Some(slack_core::saved_width(w, pane.default_width(), split));
            }
        }
        if picks != [None; 2] {
            self.change_settings(|s| {
                if let Some(w) = picks[SIDEBAR] {
                    s.sidebar_width = w;
                }
                if let Some(w) = picks[THREAD] {
                    s.thread_width = w;
                }
            });
        }
        ended
    }
}
