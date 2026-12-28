//! A quit while typed text cannot be written is held, and asked about. A session that ends
//! (logout, shutdown) is never held.

use super::{
    State,
    edit_flow::Return,
    modal::{self, Kind, MEDIUM, body_line},
    theme::*,
};
use rune::{El, QuitReason, QuitResponse, Tx, col};
use slack_core::{Core, quit_question};

/// Key of "Try again": focused on open, so Enter tries again.
const RETRY_KEY: &str = "quit-confirm-retry";

/// The question while it is open.
pub(super) struct QuitAsk {
    count: usize,
    /// "Try again" found the disk still refusing.
    again: bool,
    back: Option<Return>,
}

/// Rune asks before a quit: Cmd+Q, the menus, the tray, the last window closing.
pub fn on_quit_request(s: &mut State, reason: QuitReason, tx: &mut Tx) -> QuitResponse {
    if !reason.is_session_end() && s.hold_quit(tx) {
        QuitResponse::Defer
    } else {
        QuitResponse::Quit
    }
}

impl State {
    /// Whether a quit has to wait for the user: then the question is open, in a window that
    /// shows. Nothing is flushed unless some text is at risk.
    pub(super) fn hold_quit(&mut self, tx: &mut Tx) -> bool {
        if self.quit_ask.is_none() {
            let count = self.unwritten_texts();
            if count == 0 {
                return false;
            }
            // Over whatever is open.
            let back = self.begin_modal_unless(false);
            self.quit_ask = Some(QuitAsk {
                count,
                again: false,
                back,
            });
            tx.animated();
        }
        self.window_reopened();
        if let Some(app) = &self.app {
            app.open();
        }
        true
    }

    fn unwritten_texts(&self) -> usize {
        let cores = self.workspaces.iter().map(|w| &w.core);
        let at_risk = cores.filter(|c| c.text_at_risk());
        at_risk.map(Core::flush_for_quit).sum()
    }

    fn quit_tried_again(&mut self, tx: &mut Tx) {
        let count = self.unwritten_texts();
        if count == 0 {
            self.quit_now(tx);
        } else if let Some(ask) = &mut self.quit_ask {
            ask.count = count;
            ask.again = true;
        }
    }

    /// Esc: the app stays open.
    fn quit_dropped(&mut self) {
        if let Some(back) = self.quit_ask.take().and_then(|ask| ask.back) {
            self.restore_focus(back);
        }
    }

    /// Quits without asking.
    fn quit_now(&mut self, tx: &mut Tx) {
        self.quit_ask = None;
        #[cfg(feature = "test-support")]
        self.quits.set(self.quits.get() + 1);
        tx.quit();
    }

    /// How often the question was answered with a quit.
    #[cfg(feature = "test-support")]
    pub fn quit_count(&self) -> u32 {
        self.quits.get()
    }

    /// Every demo cache takes no write from its next command on.
    #[cfg(feature = "test-support")]
    pub fn refuse_writes(&self, on: bool) {
        for w in &self.workspaces {
            w.core.refuse_writes(on);
        }
    }
}

pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let ask = s.quit_ask.as_ref()?;
    let (title, body, again) = quit_question(ask.count, ask.again);
    let body = col()
        .w_full()
        .gap(z(8.0))
        .child(body_line(body, t.text_strong))
        .children(again.map(|line| body_line(line, t.text_strong).role("alert")));
    let anyway = modal::button(
        "quit-confirm-anyway",
        "Quit anyway",
        Kind::Outline,
        MEDIUM,
        t,
        State::quit_now,
    );
    let dialog = modal::dialog_cancel_third(
        modal::Dialog {
            prefix: "quit",
            title: title.into(),
            body,
            ok_key: RETRY_KEY,
            ok_label: "Try again".into(),
            // No button: "Quit anyway" stands there, and Esc keeps the app open.
            cancel_label: String::new(),
            ok_kind: Kind::Primary,
        },
        t,
        State::quit_dropped,
        State::quit_tried_again,
        anyway,
    );
    Some(dialog.on_mount(|_: &mut State, tx: &mut Tx| tx.focus(RETRY_KEY, true)))
}
