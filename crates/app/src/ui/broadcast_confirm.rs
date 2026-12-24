//! "Send to N people?" before a mention of everyone goes out, in the shared confirm dialog.
//! Whether to ask, and the words, are `slack-core`'s. Nothing is touched while it asks, so
//! "Edit message" and Esc leave the text and the caret as they were.

use super::{
    Pane, State,
    absent_confirm::Answered,
    modal::{self, Kind},
    pane_info,
    theme::*,
};
use rune::{El, TextStyle, Tx, text};
use slack_core::{Broadcast, Doc, Sending};

/// Key of the Send button: focused on open, so Enter confirms.
const OK_KEY: &str = "broadcast-confirm-send";

pub(super) struct PendingSend {
    pub(super) pane: Pane,
    /// The id of the composer that waits.
    pub(super) composer: String,
    channel: String,
    doc: Doc,
    mention: Broadcast,
}

impl State {
    /// Whether `doc` waits for the confirm, which then opens.
    pub(super) fn ask_broadcast(
        &mut self,
        pane: Pane,
        composer: &str,
        channel: &str,
        doc: &Doc,
        how: Sending,
    ) -> bool {
        let Some(mention) = self.view.broadcast_ask(channel, doc, how) else {
            return false;
        };
        self.confirm_broadcast = Some(PendingSend {
            pane,
            composer: composer.into(),
            channel: channel.into(),
            doc: doc.clone(),
            mention,
        });
        true
    }

    /// Send, once: the pending send is taken, so a second press finds nothing. A composer that
    /// is no longer the one asked about sends nothing.
    fn broadcast_confirmed(&mut self, tx: &mut Tx) {
        let Some(p) = self.confirm_broadcast.take() else {
            return;
        };
        if pane_info(&self.view, p.pane).is_some_and(|i| i.id == p.composer) {
            self.answered = Some(Answered {
                composer: p.composer,
                doc: p.doc,
                absent: false,
            });
            self.submit(p.pane, tx);
            self.answered = None;
            // The next question may be open now: it keeps the focus.
            if self.confirm_absent.is_none() {
                self.focus_composer(p.pane);
            }
        }
    }

    /// "Edit message" and Esc: the focus goes back to the box, as it was.
    fn broadcast_cancelled(&mut self) {
        if let Some(p) = self.confirm_broadcast.take() {
            self.focus_composer(p.pane);
        }
    }
}

pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let p = s.confirm_broadcast.as_ref()?;
    // Asked again each draw: the member count may arrive while the dialog is open.
    let ask = s.view.broadcast_words(&p.channel, p.mention);
    let body = text(ask.body)
        .font(TextStyle::new(MODAL_BODY_FONT, 400.0).lh(MODAL_BODY_LINE_H))
        .color(t.text_strong)
        .wrap()
        .w_full()
        .min_w(0.0);
    let dialog = modal::dialog_with(
        modal::Dialog {
            prefix: "broadcast",
            title: ask.title,
            body,
            ok_key: OK_KEY,
            ok_label: "Send".into(),
            cancel_label: "Edit message".into(),
            ok_kind: Kind::Primary,
        },
        t,
        State::broadcast_cancelled,
        State::broadcast_confirmed,
    );
    Some(dialog.on_mount(|_: &mut State, tx: &mut Tx| tx.focus(OK_KEY, true)))
}
