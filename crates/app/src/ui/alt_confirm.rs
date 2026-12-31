//! "Add a description?" before pictures without one go out, when the reminder is on. Which
//! sends ask is `slack-core`'s. Nothing is touched while it asks: the text and files stay.

use super::{
    Pane, State,
    absent_confirm::Answered,
    form_modal,
    modal::{self, Kind, MEDIUM},
    theme::*,
};
use rune::{El, Tx};
use slack_core::{Doc, NEW_MESSAGE_KEY, picture_to_describe};

/// Focused on open: a second Enter does not send.
const ADD_KEY: &str = "alt-confirm-add";

pub(super) struct PendingAlt {
    pub(super) pane: Pane,
    /// The id of the composer that waits.
    pub(super) composer: String,
    doc: Doc,
    /// The first picture without a description.
    picture: u64,
}

impl State {
    /// Whether the send of `composer`'s files waits for this question, which then opens.
    pub(super) fn ask_alt(
        &mut self,
        pane: Pane,
        composer: &str,
        files_go: bool,
        doc: &Doc,
    ) -> bool {
        let strip = self.view.pending_files.get(composer);
        let remind = self.settings.alt_reminder;
        let Some(picture) = picture_to_describe(remind, files_go, strip) else {
            return false;
        };
        self.confirm_alt = Some(PendingAlt {
            pane,
            composer: composer.into(),
            doc: doc.clone(),
            picture,
        });
        true
    }

    /// The description dialog of the first picture that lacks one. Sending is the person's again.
    fn alt_add(&mut self, tx: &mut Tx) {
        let Some(p) = self.confirm_alt.take() else {
            return;
        };
        let back = format!("{}pending-edit-{}", p.pane.prefix(), p.picture);
        self.open_pending_edit(p.picture, back, tx);
        if self.form_file() == Some(p.picture) {
            tx.focus(form_modal::SECOND_KEY, true);
        } else {
            self.focus_composer(p.pane);
        }
    }

    /// Sends once: the pending send is taken, and a box that is no longer the one asked about
    /// sends nothing.
    fn alt_send(&mut self, tx: &mut Tx) {
        let Some(p) = self.confirm_alt.take() else {
            return;
        };
        let new_message = p.composer == NEW_MESSAGE_KEY;
        let there = match new_message {
            true => self.new_msg.is_some(),
            false => self.pane_info(p.pane).is_some_and(|i| i.id == p.composer),
        };
        if there {
            // The questions about people were answered on the way here.
            self.answered = Some(Answered {
                composer: p.composer,
                doc: p.doc,
                absent: true,
                alt: true,
            });
            match new_message {
                true => self.new_message_send(tx),
                false => self.submit(p.pane, tx),
            }
            self.answered = None;
            self.focus_composer(p.pane);
        }
    }

    /// Esc: the focus goes back to the box, as it was.
    fn alt_cancelled(&mut self) {
        if let Some(p) = self.confirm_alt.take() {
            self.focus_composer(p.pane);
        }
    }
}

pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    s.confirm_alt.as_ref()?;
    let body = modal::body_line(
        "A description tells people who can\u{2019}t see a picture what is in it.",
        t.text_strong,
    );
    let send = modal::button_opt(
        "alt-confirm-send",
        "Send anyway",
        Kind::Outline,
        MEDIUM,
        t,
        Some(|s: &mut State, tx: &mut Tx| s.alt_send(tx)),
    );
    let dialog = modal::dialog_full(
        modal::Dialog {
            prefix: "alt",
            title: "Add a description?".into(),
            body,
            ok_key: ADD_KEY,
            ok_label: "Add descriptions".into(),
            // Only Esc goes back.
            cancel_label: String::new(),
            ok_kind: Kind::Primary,
        },
        t,
        State::alt_cancelled,
        Some(|s: &mut State, tx: &mut Tx| s.alt_add(tx)),
        Some(send),
    );
    Some(dialog.on_mount(|_: &mut State, tx: &mut Tx| tx.focus(ADD_KEY, true)))
}
