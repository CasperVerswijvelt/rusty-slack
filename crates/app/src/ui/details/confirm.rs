//! The details modal's confirms with Slack's copy: leaving a private channel, archiving and
//! unarchiving a channel, making it private and removing a member. Over the modal, Esc and a
//! press outside cancel, the action button has the focus. The posting permissions dialog
//! (`posting.rs`) is one more of them. The channel browser's Leave and the archived bar's
//! Unarchive ask the same without the modal.

use super::{TEXT_FONT, TEXT_LINE, posting};
use crate::ui::{
    State,
    edit_flow::Return,
    modal::{self, Kind},
    theme::*,
};
use rune::{El, TextStyle, Tx, col, row, text};
use slack_core::{ChannelAdminCommand, Command, Posting};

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
    /// Before `/msg` sends a mention of everyone to another channel.
    Send {
        title: String,
        body: String,
    },
}

/// What a confirm asked without the details needs of them.
pub(crate) struct Alone {
    /// The channel as `#name`.
    title: String,
    back: Return,
}

const ARCHIVE_INTRO: &str =
    "When you archive a channel, it’s archived for everyone. That means\u{2026}";
const ARCHIVE_BULLETS: [&str; 3] = [
    "No one will be able to send messages to the channel",
    "Any apps installed in the channel will be disabled",
    "If there are external people in this channel, they will be removed. They’ll still have access to the chat history.",
];
const ARCHIVE_OUTRO: &str = "You’ll still be able to find the channel’s contents via search. And you can always unarchive the channel in the future, if you’d like.";
pub(crate) const LEAVE_BODY: &str = "When you leave a private channel, you’ll no longer be able to see any of its messages. To rejoin this channel later, you’ll need to be invited.";

impl State {
    pub(super) fn ask_details_confirm(&mut self, what: Confirm, tx: &mut Tx) {
        self.answer_slash(false);
        self.menu = None;
        self.details_confirm_for = self.view.details.as_ref().map(|d| d.conversation.clone());
        self.details_confirm_alone = None;
        let key = match &what {
            Confirm::Posting { draft, .. } => posting::focus_key(draft),
            _ => OK_KEY,
        };
        self.details_confirm = Some(what);
        tx.focus(key, true);
    }

    /// Asks `what` of channel `id`, called `name`, without its details: "Leave" in the channel
    /// browser, "Unarchive" in the bar.
    pub(crate) fn ask_alone(&mut self, what: Confirm, id: &str, name: &str, tx: &mut Tx) {
        let back = match &self.browser {
            Some(b) => b.from(),
            None => match self.begin_modal() {
                Some(back) => back,
                None => return,
            },
        };
        self.details_confirm = Some(what);
        self.details_confirm_for = Some(id.to_string());
        self.details_confirm_alone = Some(Alone {
            title: format!("#{name}"),
            back,
        });
        tx.focus(OK_KEY, true);
    }

    /// The confirm goes. Asked alone, the browser below it or the field from before gets the
    /// focus back.
    fn cancel_details_confirm(&mut self) {
        self.answer_slash(false);
        self.details_confirm = None;
        let Some(alone) = self.details_confirm_alone.take() else {
            return;
        };
        match &mut self.browser {
            Some(b) => b.focus(),
            None => self.restore_focus(alone.back),
        }
    }

    /// A confirm asked alone ends when what it asks about is gone: the browser with that channel
    /// of yours, or the archived bar.
    pub(super) fn track_alone(&mut self) {
        let channel = self.details_confirm_for.as_deref().unwrap_or_default();
        let holds = match &self.details_confirm {
            Some(Confirm::Unarchive) => self.view.is_archived(channel),
            Some(Confirm::Leave) => {
                let list = self
                    .view
                    .browser
                    .as_ref()
                    .filter(|_| self.browser.is_some());
                let mut rows = list.iter().flat_map(|b| &b.rows);
                rows.any(|r| r.id == channel && r.joined)
            }
            // Asked by a command: over once you are elsewhere.
            Some(Confirm::Archive | Confirm::Remove { .. } | Confirm::Send { .. }) => {
                let held = self.slash_confirm.as_ref();
                held.is_some_and(|(_, at)| *at == self.view.selected)
                    && !self.view.is_archived(channel)
            }
            _ => false,
        };
        if !holds {
            self.cancel_details_confirm();
        }
    }

    fn details_confirmed(&mut self) {
        let what = self.details_confirm.clone();
        // A command's confirm: core does it.
        let command = self.answer_slash(true);
        self.cancel_details_confirm();
        if command {
            return;
        }
        let (Some(what), Some(conversation)) = (what, self.details_confirm_for.take()) else {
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
            // It has its own Save; a command's question is core's.
            Confirm::Posting { .. } | Confirm::Send { .. } => return,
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
    /// A line that is not fixed copy.
    said: Option<String>,
    bullets: Vec<&'static str>,
}

fn copy(what: &Confirm, channel: &str) -> Copy {
    match what {
        Confirm::Unarchive => Copy {
            title: "Unarchive this channel?".into(),
            ok: "Unarchive channel",
            kind: Kind::Primary,
            paragraphs: vec![UNARCHIVE_BODY],
            said: None,
            bullets: vec![],
        },
        Confirm::MakePrivate => Copy {
            title: format!("Change {channel} to a private channel?"),
            ok: "Change to private",
            kind: Kind::Danger,
            paragraphs: vec![],
            said: None,
            bullets: PRIVATE_BULLETS.to_vec(),
        },
        Confirm::Leave => Copy {
            title: format!("Leave {channel}"),
            ok: "Leave Channel",
            kind: Kind::Danger,
            paragraphs: vec![LEAVE_BODY],
            said: None,
            bullets: vec![],
        },
        Confirm::Archive => Copy {
            title: "Archive this channel?".into(),
            ok: "Archive Channel",
            kind: Kind::Danger,
            paragraphs: vec![ARCHIVE_INTRO, ARCHIVE_OUTRO],
            said: None,
            bullets: ARCHIVE_BULLETS.to_vec(),
        },
        Confirm::Remove { name, .. } => Copy {
            title: format!("Remove {name} from {channel}?"),
            ok: "Remove",
            kind: Kind::Danger,
            paragraphs: vec![],
            said: None,
            bullets: vec![],
        },
        Confirm::Send { title, body } => Copy {
            title: title.clone(),
            ok: "Send",
            kind: Kind::Primary,
            paragraphs: vec![],
            said: Some(body.clone()),
            bullets: vec![],
        },
        // Drawn by `posting::dialog`, not from words.
        Confirm::Posting { .. } => Copy {
            title: String::new(),
            ok: "",
            kind: Kind::Primary,
            paragraphs: vec![],
            said: None,
            bullets: vec![],
        },
    }
}

/// The confirm and its scrim, while one is asked.
pub(crate) fn confirm(s: &State, t: &Theme) -> Option<El> {
    let what = s.details_confirm.as_ref()?;
    let title = match &s.details_confirm_alone {
        Some(alone) => &alone.title,
        None => &s.view.details.as_ref()?.title,
    };
    if let Confirm::Posting { was, draft } = what {
        return Some(posting::dialog(*was, *draft, t));
    }
    let c = copy(what, title);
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
        .children(c.said.as_deref().map(line))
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
