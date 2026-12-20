//! The details modal's confirms with Slack's copy: leaving a private channel, archiving a
//! channel and removing a member. Over the modal, Esc and a press outside cancel, the action button has the focus.

use super::{TEXT_FONT, TEXT_LINE};
use crate::ui::{
    State,
    modal::{self, Kind},
    switcher::appear_now,
    theme::*,
};
use rune::{El, TextStyle, Tx, col, row, spacer, text};
use slack_core::{Command, DetailsView};

/// Key of the action button of either confirm: focused on open, so Enter confirms.
pub(super) const OK_KEY: &str = "details-confirm-ok";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Confirm {
    Leave,
    Archive,
    /// Removing a member of the open channel.
    Remove {
        user: String,
        name: String,
    },
}

const ARCHIVE_INTRO: &str =
    "When you archive a channel, it’s archived for everyone. That means\u{2026}";
const ARCHIVE_BULLETS: [&str; 3] = [
    "No one will be able to send messages to the channel",
    "Any apps installed in the channel will be disabled",
    "If there are external people in this channel, they will be removed. They’ll still have access to the chat history.",
];
const ARCHIVE_OUTRO: &str = "You’ll still be able to find the channel’s contents via search. And you can always unarchive the channel in the future, if you’d like.";
const LEAVE_BODY: &str = "When you leave a private channel, you’ll no longer be able to see any of its messages. To rejoin this channel later, you’ll need to be invited.";

impl State {
    pub(super) fn ask_details_confirm(&mut self, what: Confirm, tx: &mut Tx) {
        self.menu = None;
        self.details_confirm = Some(what);
        tx.focus(OK_KEY, true);
    }

    fn cancel_details_confirm(&mut self) {
        self.details_confirm = None;
    }

    fn details_confirmed(&mut self) {
        let (Some(what), Some(conversation)) = (
            self.details_confirm.take(),
            self.view.details.as_ref().map(|d| d.conversation.clone()),
        ) else {
            return;
        };
        self.command(match what {
            Confirm::Leave => Command::Leave {
                channel: conversation,
            },
            Confirm::Archive => Command::Archive { conversation },
            Confirm::Remove { user, .. } => Command::Remove { conversation, user },
        });
    }
}

/// What a confirm says: title, action label, paragraphs (the bullets follow the first), bullets.
struct Copy {
    title: String,
    ok: &'static str,
    paragraphs: Vec<&'static str>,
    bullets: Vec<&'static str>,
}

fn copy(what: &Confirm, d: &DetailsView) -> Copy {
    match what {
        Confirm::Leave => Copy {
            title: format!("Leave {}", d.title),
            ok: "Leave Channel",
            paragraphs: vec![LEAVE_BODY],
            bullets: vec![],
        },
        Confirm::Archive => Copy {
            title: "Archive this channel?".into(),
            ok: "Archive Channel",
            paragraphs: vec![ARCHIVE_INTRO, ARCHIVE_OUTRO],
            bullets: ARCHIVE_BULLETS.to_vec(),
        },
        Confirm::Remove { name, .. } => Copy {
            title: format!("Remove {name} from {}?", d.title),
            ok: "Remove",
            paragraphs: vec![],
            bullets: vec![],
        },
    }
}

/// The confirm and its scrim, while one is asked over the open details.
pub(crate) fn confirm(s: &State, t: &Theme) -> Option<El> {
    let what = s.details_confirm.as_ref()?;
    let d = s.view.details.as_ref()?;
    let c = copy(what, d);
    let line = |line: &str| {
        text(line.to_string())
            .font(TextStyle::new(TEXT_FONT, 400.0).lh(TEXT_LINE))
            .color(t.text_strong)
            .wrap()
    };
    let mut body = col().w_full().gap(10.0);
    for (i, p) in c.paragraphs.iter().enumerate() {
        body = body.child(line(p));
        if i == 0 {
            body = body.children(c.bullets.iter().map(|b| {
                row()
                    .w_full()
                    .gap(8.0)
                    .pl(8.0)
                    .child(line("\u{2022}"))
                    .child(line(b).grow(1.0))
            }));
        }
    }
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .child(spacer())
        .child(modal::button(
            "details-confirm-cancel",
            "Cancel",
            Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.cancel_details_confirm(),
        ))
        .child(modal::button(
            OK_KEY,
            c.ok,
            Kind::Danger,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.details_confirmed(),
        ));
    let surface = col()
        .key("details-confirm")
        .role("alertdialog")
        .label(c.title.clone())
        .w(MODAL_W)
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .px(MODAL_PAD_X)
        .pt(MODAL_TITLE_TOP)
        .pb(MODAL_FOOTER_PAD_Y)
        .gap(z(8.0))
        .child(
            text(c.title)
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(body)
        .child(col().h(z(11.2)))
        .child(footer)
        .modal(true, |s: &mut State| s.cancel_details_confirm());
    Some(appear_now(
        col()
            .key("details-confirm-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(t.scrim)
            .child(surface),
    ))
}
