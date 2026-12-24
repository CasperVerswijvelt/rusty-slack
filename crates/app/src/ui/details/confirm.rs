//! The details modal's confirms with Slack's copy: leaving a private channel, archiving and
//! unarchiving a channel, making it private and removing a member. Over the modal, Esc and a
//! press outside cancel, the action button has the focus. The posting permissions dialog
//! (`posting.rs`) is one more of them.

use super::{TEXT_FONT, TEXT_LINE, posting};
use crate::ui::{
    State,
    modal::{self, Kind},
    theme::*,
};
use rune::{El, TextStyle, Tx, col, row, text};
use slack_core::{ChannelAdminCommand, Command, DetailsView, Posting};

/// Key of the action button of either confirm: focused on open, so Enter confirms.
pub(super) const OK_KEY: &str = "details-confirm-ok";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Confirm {
    Leave,
    Archive,
    Unarchive,
    MakePrivate,
    /// The posting permissions dialog: what it opened with and what it shows now.
    Posting {
        was: Posting,
        draft: Posting,
    },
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
        self.details_confirm_for = self.view.details.as_ref().map(|d| d.conversation.clone());
        self.details_confirm = Some(what);
        let key = match self.details_confirm {
            Some(Confirm::Posting { .. }) => posting::FIRST_KEY,
            _ => OK_KEY,
        };
        tx.focus(key, true);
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
            Confirm::Unarchive => Command::ChannelAdmin(ChannelAdminCommand::Unarchive {
                channel: conversation,
            }),
            Confirm::MakePrivate => Command::ChannelAdmin(ChannelAdminCommand::MakePrivate {
                channel: conversation,
            }),
            // It has its own Save.
            Confirm::Posting { .. } => return,
            Confirm::Remove { user, .. } => Command::Remove { conversation, user },
        });
    }
}

const UNARCHIVE_BODY: &str =
    "The channel opens again for everyone, with its members and history. You are added to it.";
const PRIVATE_BULLETS: [&str; 3] = [
    "Only people in the channel can find it or read it",
    "A message in the channel tells members about the change",
    "Only an owner or org admin can make it public again",
];

/// What a confirm says: title, action label, paragraphs (the bullets follow the first), bullets.
struct Copy {
    title: String,
    ok: &'static str,
    kind: Kind,
    paragraphs: Vec<&'static str>,
    bullets: Vec<&'static str>,
}

fn copy(what: &Confirm, d: &DetailsView) -> Copy {
    match what {
        Confirm::Unarchive => Copy {
            title: "Unarchive this channel?".into(),
            ok: "Unarchive Channel",
            kind: Kind::Primary,
            paragraphs: vec![UNARCHIVE_BODY],
            bullets: vec![],
        },
        Confirm::MakePrivate => Copy {
            title: format!("Change {} to a private channel?", d.title),
            ok: "Change to Private",
            kind: Kind::Danger,
            paragraphs: vec![],
            bullets: PRIVATE_BULLETS.to_vec(),
        },
        Confirm::Leave => Copy {
            title: format!("Leave {}", d.title),
            ok: "Leave Channel",
            kind: Kind::Danger,
            paragraphs: vec![LEAVE_BODY],
            bullets: vec![],
        },
        Confirm::Archive => Copy {
            title: "Archive this channel?".into(),
            ok: "Archive Channel",
            kind: Kind::Danger,
            paragraphs: vec![ARCHIVE_INTRO, ARCHIVE_OUTRO],
            bullets: ARCHIVE_BULLETS.to_vec(),
        },
        Confirm::Remove { name, .. } => Copy {
            title: format!("Remove {name} from {}?", d.title),
            ok: "Remove",
            kind: Kind::Danger,
            paragraphs: vec![],
            bullets: vec![],
        },
        // Drawn by `posting::dialog`, not from words.
        Confirm::Posting { .. } => Copy {
            title: String::new(),
            ok: "",
            kind: Kind::Primary,
            paragraphs: vec![],
            bullets: vec![],
        },
    }
}

/// The confirm and its scrim, while one is asked over the open details.
pub(crate) fn confirm(s: &State, t: &Theme) -> Option<El> {
    let what = s.details_confirm.as_ref()?;
    let d = s.view.details.as_ref()?;
    if let Confirm::Posting { was, draft } = what {
        return Some(posting::dialog(*was, *draft, t));
    }
    let c = copy(what, d);
    let line = |line: &str| {
        text(line.to_string())
            .font(TextStyle::new(TEXT_FONT, 400.0).lh(TEXT_LINE))
            .color(t.text_strong)
            .wrap()
    };
    let bullet = |b: &&str| {
        row()
            .w_full()
            .gap(8.0)
            .pl(8.0)
            .child(line("\u{2022}"))
            .child(line(b).grow(1.0))
    };
    let mut paragraphs = c.paragraphs.iter();
    let body = col()
        .w_full()
        .gap(10.0)
        .children(paragraphs.next().map(|p| line(p)))
        .children(c.bullets.iter().map(bullet))
        .children(paragraphs.map(|p| line(p)));
    Some(
        modal::dialog(
            modal::Dialog {
                prefix: "details",
                title: c.title,
                body,
                ok_key: OK_KEY,
                ok_label: c.ok.into(),
                cancel_label: "Cancel".into(),
                ok_kind: c.kind,
            },
            t,
            State::cancel_details_confirm,
            State::details_confirmed,
        )
        .on_mount(|_: &mut State, tx: &mut Tx| tx.focus(OK_KEY, true)),
    )
}
