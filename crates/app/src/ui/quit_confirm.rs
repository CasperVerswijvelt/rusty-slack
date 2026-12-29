//! A quit while typed text cannot be written is held, and asked about. A session that ends
//! (logout, shutdown) is never held.

use super::{
    State, WinId,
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
    /// How often "Try again" could not save.
    tries: u32,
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
    /// Whether a quit has to wait for the user: then the question is open in the main window,
    /// which shows. Nothing is flushed unless some text is at risk.
    pub(super) fn hold_quit(&mut self, tx: &mut Tx) -> bool {
        self.in_turn_of(WinId::MAIN, |s| s.hold_quit_in_main(tx))
    }

    fn hold_quit_in_main(&mut self, tx: &mut Tx) -> bool {
        if self.quit_ask.is_none() {
            let count = self.unwritten_texts();
            if count == 0 {
                return false;
            }
            // Over whatever is open.
            let back = self.begin_modal_unless(false);
            self.quit_ask = Some(QuitAsk {
                count,
                tries: 0,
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

    /// Quits only when every core says its text is written.
    fn quit_tried_again(&mut self, tx: &mut Tx) {
        let cores = self.workspaces.iter().map(|w| &w.core);
        let at_risk = cores.filter(|c| c.text_at_risk());
        // Each is tried, also after one that did not answer.
        let tried: Vec<_> = at_risk.map(Core::flush_for_retry).collect();
        let left: Option<usize> = tried.into_iter().sum();
        if left == Some(0) {
            self.quit_now(tx);
        } else if let Some(ask) = &mut self.quit_ask {
            ask.count = left.unwrap_or(ask.count);
            ask.tries += 1;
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

    /// Quits wait `wait` for each core.
    #[cfg(feature = "test-support")]
    pub fn set_quit_wait(&self, wait: std::time::Duration) {
        for w in &self.workspaces {
            w.core.set_quit_wait(wait);
        }
    }
}

pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let ask = s.quit_ask.as_ref()?;
    let (title, body, tried) = quit_question(ask.count, ask.tries);
    let body = col()
        .w_full()
        .gap(z(8.0))
        .child(body_line(body, t.text_strong))
        // A new element for each try, so it is spoken again.
        .children(tried.map(|line| {
            body_line(line, t.text_strong)
                .key(format!("quit-tried-{}", ask.tries))
                .role("alert")
        }));
    let anyway = modal::button(
        "quit-confirm-anyway",
        "Quit anyway",
        Kind::Outline,
        MEDIUM,
        t,
        State::quit_now,
    );
    let dialog = modal::dialog_full(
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
        Some(State::quit_tried_again),
        Some(anyway),
    );
    Some(dialog.on_mount(|_: &mut State, tx: &mut Tx| tx.focus(RETRY_KEY, true)))
}
