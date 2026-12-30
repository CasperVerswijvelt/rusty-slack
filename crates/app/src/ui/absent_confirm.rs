//! "@Ann is not in #launch" before a mention of someone outside the channel goes out: "Invite
//! and send", "Send anyway" or Cancel. Who is asked about, and the words, are `slack-core`'s.
//! Nothing is touched while it asks.

use super::{
    Pane, State,
    modal::{self, Kind, MEDIUM},
    richtext_edit::doc_from_edit,
    theme::*,
    views::info_in,
};
use rune::{El, Tx, col};
use slack_core::{Absent, Command, Doc, InviteState, ViewState};

/// Focused on open: a second Enter neither invites nor sends.
const CANCEL_KEY: &str = "absent-confirm-cancel";

pub(super) struct PendingAbsent {
    pub(super) pane: Pane,
    /// The id of the composer that waits.
    pub(super) composer: String,
    channel: String,
    doc: Doc,
    asked: Absent,
    /// The number of the invite in flight or refused.
    request: Option<u64>,
}

/// The questions answered for the send being made: the one about everyone, and with `absent`
/// this one too. Each is asked once.
pub(super) struct Answered {
    pub(super) composer: String,
    pub(super) doc: Doc,
    pub(super) absent: bool,
    /// Sent anyway, without descriptions.
    pub(super) alt: bool,
}

impl State {
    /// Whether `doc` waits for this question, which then opens.
    pub(super) fn ask_absent(
        &mut self,
        pane: Pane,
        composer: &str,
        channel: &str,
        doc: &Doc,
    ) -> bool {
        let Some(asked) = self.view.absent_ask(channel, doc) else {
            return false;
        };
        self.confirm_absent = Some(PendingAbsent {
            pane,
            composer: composer.into(),
            channel: channel.into(),
            doc: doc.clone(),
            asked,
            request: None,
        });
        true
    }

    /// Composer `id` holds a mention of a person: core reads the member list if it should.
    pub(super) fn check_members(&mut self, id: &str) {
        let channel = self.box_panes().into_iter().find_map(|pane| {
            let p = self.pane_info(pane)?;
            (p.id == id).then(|| p.channel.to_string())
        });
        let Some((conversation, edit)) = channel.zip(self.composers.get(id)) else {
            return;
        };
        let people = slack_core::mentioned_people(&doc_from_edit(edit));
        if !people.is_empty() {
            self.command(Command::CheckMembers {
                conversation,
                people,
            });
        }
    }

    /// A box came on screen, or its channel's size became known: a kept draft is checked.
    pub(super) fn check_shown_boxes(&mut self, before: &ViewState) {
        let shown = |s: &State, view: &ViewState, pane: Pane| {
            s.slot_info(view, pane.slot).map(|p| {
                let sized = view.audiences.get(p.channel).is_some_and(|a| a.members > 0);
                (p.id.to_string(), sized)
            })
        };
        for pane in self.box_panes() {
            let now = shown(self, &self.view, pane);
            if let Some((id, _)) = now.as_ref().filter(|_| now != shown(self, before, pane)) {
                self.composer_mut(id);
                self.check_members(id);
            }
        }
    }

    /// The box that waits is gone: the question goes with it.
    pub(super) fn drop_stale_absent(&mut self, next: &ViewState) {
        let cards = self.cards.borrow().clone();
        let gone = |p: &mut PendingAbsent| {
            info_in(&cards, next, p.pane.slot).is_none_or(|i| i.id != p.composer)
        };
        self.confirm_absent.take_if(gone);
    }

    /// Slack took the invite: the message follows. True when it did.
    pub(super) fn absent_poll(&mut self, tx: &mut Tx) -> bool {
        let invite = &self.view.absent_invite;
        let done = invite.state == InviteState::Done;
        let request = invite.request;
        let waits = |p: &mut PendingAbsent| done && p.request == Some(request);
        let Some(p) = self.confirm_absent.take_if(waits) else {
            return false;
        };
        self.send_asked(p, tx);
        true
    }

    /// Sends what was asked about, if the same box still holds it.
    fn send_asked(&mut self, p: PendingAbsent, tx: &mut Tx) {
        let held = self.pane_info(p.pane).is_some_and(|i| i.id == p.composer);
        let emoticons = self.settings.emoticons;
        let same = held
            && self
                .composers
                .get(&p.composer)
                .is_some_and(|e| super::emoticons::sent(emoticons, doc_from_edit(e)) == p.doc);
        if same {
            self.answered = Some(Answered {
                composer: p.composer,
                doc: p.doc,
                absent: true,
                alt: false,
            });
            self.submit(p.pane, tx);
            self.answered = None;
            // The next question may be open now: it keeps the focus.
            if self.confirm_alt.is_none() {
                self.focus_composer(p.pane);
            }
        }
    }

    fn absent_invite(&mut self) {
        let Some(p) = &self.confirm_absent else {
            return;
        };
        let now = self.view.absent_ask(&p.channel, &p.doc);
        let users = (now.as_ref().unwrap_or(&p.asked).people.iter())
            .map(|a| a.user.clone())
            .collect();
        let conversation = p.channel.clone();
        self.absent_requests += 1;
        let request = self.absent_requests;
        if let Some(p) = &mut self.confirm_absent {
            p.request = Some(request);
        }
        self.command(Command::InviteAbsent {
            conversation,
            users,
            request,
        });
    }

    fn absent_send(&mut self, tx: &mut Tx) {
        if let Some(p) = self.confirm_absent.take() {
            self.send_asked(p, tx);
        }
    }

    /// Cancel and Esc: the focus goes back to the box, as it was. An invite on its way may still
    /// land; the message is not sent.
    fn absent_cancelled(&mut self) {
        if let Some(p) = self.confirm_absent.take() {
            self.focus_composer(p.pane);
        }
    }
}

pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let p = s.confirm_absent.as_ref()?;
    // Asked again each draw: someone may join while the dialog is open.
    let now = s.view.absent_ask(&p.channel, &p.doc);
    let absent = now.as_ref().unwrap_or(&p.asked);
    let words = s.view.absent_words(&p.channel, absent);
    let invite = &s.view.absent_invite;
    let answer = (p.request == Some(invite.request)).then_some(&invite.state);
    let failed = match answer {
        Some(InviteState::Failed(why)) => Some(why.clone()),
        _ => None,
    };
    let inviting = p.request.is_some() && failed.is_none();
    let mut body = col()
        .w_full()
        .gap(z(8.0))
        .child(modal::body_line(words.body, t.text_strong));
    if let Some(reason) = words.reason {
        body = body.child(modal::body_line(reason, t.text_secondary));
    }
    if let Some(why) = failed {
        body = body.child(modal::body_line(why, t.text_secondary).role("alert"));
    }
    let send = (!inviting).then_some(|s: &mut State, tx: &mut Tx| s.absent_send(tx));
    let send = modal::button_opt("absent-send", "Send anyway", Kind::Outline, MEDIUM, t, send);
    let can = absent.can_invite && !inviting;
    let dialog = modal::dialog_waiting(
        inviting,
        modal::Dialog {
            prefix: "absent",
            title: words.title,
            body,
            ok_key: "absent-invite",
            ok_label: if inviting {
                "Inviting\u{2026}"
            } else {
                "Invite and send"
            }
            .into(),
            cancel_label: "Cancel".into(),
            ok_kind: Kind::Primary,
        },
        t,
        State::absent_cancelled,
        can.then_some(|s: &mut State, _: &mut Tx| s.absent_invite()),
        Some(send),
    );
    Some(dialog.on_mount(|_: &mut State, tx: &mut Tx| tx.focus(CANCEL_KEY, true)))
}
