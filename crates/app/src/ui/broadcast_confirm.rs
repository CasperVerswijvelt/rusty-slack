//! "Send to N people?" before a mention of everyone goes out, in the shared confirm dialog.
//! Whether to ask, and the words, are `slack-core`'s. Nothing is touched while it asks, so
//! "Edit message" and Esc leave the text and the caret as they were.

use super::{
    Pane, State,
    modal::{self, Kind},
    pane_info,
    theme::*,
};
use rune::{El, TextStyle, Tx, text};
use slack_core::{BroadcastAsk, Doc, Sending};

/// Key of the Send button: focused on open, so Enter confirms.
const OK_KEY: &str = "broadcast-confirm-send";

/// What waits for the answer.
#[derive(Clone, PartialEq)]
pub(super) enum Waiting {
    /// The composer with this id.
    Composer(String),
    /// The edit of the message with this ts.
    Edit(String),
}

pub(super) struct PendingSend {
    pane: Pane,
    waiting: Waiting,
    doc: Doc,
    ask: BroadcastAsk,
}

impl State {
    /// Whether `doc` waits for the confirm, which then opens. False for the send that the
    /// confirm itself starts.
    pub(super) fn ask_broadcast(
        &mut self,
        pane: Pane,
        waiting: Waiting,
        channel: &str,
        doc: &Doc,
        how: Sending,
    ) -> bool {
        if self.broadcast_ok.take().as_ref() == Some(doc) {
            return false;
        }
        let Some(ask) = self.view.broadcast_ask(channel, doc, how) else {
            return false;
        };
        self.confirm_broadcast = Some(PendingSend {
            pane,
            waiting,
            doc: doc.clone(),
            ask,
        });
        true
    }

    /// Send, once: the pending send is taken, so a second press finds nothing. A composer or
    /// edit box that is no longer the one asked about sends nothing.
    fn broadcast_confirmed(&mut self, tx: &mut Tx) {
        let Some(p) = self.confirm_broadcast.take() else {
            return;
        };
        self.broadcast_ok = Some(p.doc);
        match p.waiting {
            Waiting::Composer(id) => {
                if pane_info(&self.view, p.pane).is_some_and(|i| i.id == id) {
                    self.submit(p.pane, tx);
                    self.focus_composer(p.pane);
                }
            }
            Waiting::Edit(ts) => {
                if self.editing.as_ref().is_some_and(|e| e.ts == ts) {
                    self.save_edit(tx);
                }
            }
        }
        self.broadcast_ok = None;
    }

    /// "Edit message" and Esc: the focus goes back to the box, as it was.
    fn broadcast_cancelled(&mut self) {
        let Some(p) = self.confirm_broadcast.take() else {
            return;
        };
        match (p.waiting, &mut self.editing) {
            (Waiting::Edit(_), Some(e)) => e.edit.focused = true,
            _ => self.focus_composer(p.pane),
        }
    }
}

pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let p = s.confirm_broadcast.as_ref()?;
    let body = text(p.ask.body.clone())
        .font(TextStyle::new(MODAL_BODY_FONT, 400.0).lh(MODAL_BODY_LINE_H))
        .color(t.text_strong)
        .wrap()
        .w_full()
        .min_w(0.0);
    let ok_label = match p.waiting {
        Waiting::Composer(_) => "Send",
        Waiting::Edit(_) => "Save",
    };
    let dialog = modal::dialog_with(
        modal::Dialog {
            prefix: "broadcast",
            title: p.ask.title.clone(),
            body,
            ok_key: OK_KEY,
            ok_label: ok_label.into(),
            cancel_label: "Edit message".into(),
            ok_kind: Kind::Primary,
        },
        t,
        State::broadcast_cancelled,
        State::broadcast_confirmed,
    );
    Some(dialog.on_mount(|_: &mut State, tx: &mut Tx| tx.focus(OK_KEY, true)))
}
