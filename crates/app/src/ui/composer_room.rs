//! The room a message box has in its pane, from what layout reported: where the pane's content
//! starts, and the heights of the composer block or the edit box and of what scrolls in them.
//! `slack_core::composer_fit` shares it between the text and the files.

use super::{Pane, State, fit::measured_by, theme::*};
use rune::El;
use slack_core::{ComposerFit, composer_fit};

/// One row of file tiles with the strip's padding.
const FILES_ROW: f32 = super::pending_files::TILE + super::pending_files::STRIP_PAD;

fn key(pane: Pane, what: &str) -> String {
    format!("{}room-{what}", pane.prefix())
}

/// `el` is what starts under the pane's header: the list, or the New message body.
pub(super) fn top(el: El, pane: Pane) -> El {
    measured_by(el, key(pane, "top"), |r| r[1])
}

/// `el` is the whole composer block of `pane`, the lines above the box included.
pub(super) fn block(el: El, pane: Pane) -> El {
    measured_by(el, key(pane, "block"), |r| r[3])
}

/// `el` holds the composer's text.
pub(super) fn input(el: El, pane: Pane) -> El {
    measured_by(el, key(pane, "input"), |r| r[3])
}

/// `el` is the file tiles at their natural height.
pub(super) fn files(el: El, pane: Pane) -> El {
    measured_by(el, key(pane, "files"), |r| r[3])
}

/// `el` is the viewport the file tiles scroll in.
pub(super) fn files_view(el: El, pane: Pane) -> El {
    measured_by(el, key(pane, "files-view"), |r| r[3])
}

/// `el` is an inline edit box, and its text.
pub(super) fn edit_box(el: El, prefix: &str) -> El {
    measured_by(el, format!("{prefix}-room-box"), |r| r[3])
}

pub(super) fn edit_input(el: El, prefix: &str) -> El {
    measured_by(el, format!("{prefix}-room-input"), |r| r[3])
}

impl State {
    /// From where `pane`'s content starts to its bottom edge, `None` before both are known.
    fn pane_room(&self, pane: Pane) -> Option<f32> {
        let top = self.fit.get(&key(pane, "top"));
        (top > 0.0 && self.frame.window_h > 0.0).then_some(self.frame.window_h - CHROME_FRAME - top)
    }

    /// Where `pane`'s composer block starts, which is where its list ends in sight.
    pub(super) fn list_floor(&self, pane: Pane) -> Option<f32> {
        let block = self.fit.get(&key(pane, "block"));
        (block > 0.0 && self.frame.window_h > 0.0)
            .then_some(self.frame.window_h - CHROME_FRAME - block)
    }

    /// What `pane`'s composer gets, with its files if `files` are pending.
    pub(super) fn composer_fit(&self, pane: Pane, files: bool) -> ComposerFit {
        let of = |what| self.fit.get(&key(pane, what));
        let (natural, shown) = match files {
            true => (of("files"), of("files-view")),
            false => (0.0, 0.0),
        };
        let block = of("block");
        let free = self
            .pane_room(pane)
            .filter(|_| block > 0.0)
            .map(|room| room - (block - of("input") - shown) - 2.0 * COMPOSER_INPUT_PAD_Y);
        composer_fit(free, BODY_LINE_H, natural, FILES_ROW)
    }

    /// The most lines the edit box `prefix` grows to. In a message list it has the list's room,
    /// elsewhere the window's.
    pub(super) fn edit_lines(&self, pane: Pane, prefix: &str, in_list: bool) -> usize {
        let of = |key: String| self.fit.get(&key);
        let block = of(format!("{prefix}-room-box"));
        let around = block - of(format!("{prefix}-room-input"));
        let room = if in_list {
            self.pane_room(pane).map(|r| r - of(key(pane, "block")))
        } else {
            (self.frame.window_h > 0.0).then_some(self.frame.window_h - TITLE_BAR_H - CHROME_FRAME)
        };
        let free = room
            .filter(|_| block > 0.0)
            .map(|room| room - around - COMPOSER_INPUT_PAD_Y - EDIT_INPUT_PAD_B);
        composer_fit(free, EDIT_LINE_H, 0.0, 0.0).lines
    }
}
